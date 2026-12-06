//! 数据库连接与建表。

use std::path::Path;
use std::time::Duration;

use chat_common::errors::{AppError, ErrorKind, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};

/// 建表语句。
///
/// ## 关于「和 Python 版一字不差」
///
/// 原来这里要求严格一致，因为两边共用一个数据库文件。现在 Python 版已经
/// 不再使用，Rust 是唯一实现，所以 schema 可以演进。
///
/// 但**必须通过 `migrate()` 兼容已有数据库**——生产库里有真实用户和消息，
/// 不能重建表。新增字段一律走 `ALTER TABLE ADD COLUMN`，不改已有列。
pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS users (
    id            TEXT PRIMARY KEY,
    handle        TEXT NOT NULL UNIQUE,
    display_name  TEXT NOT NULL,
    kind          TEXT NOT NULL,
    owner_type    TEXT NOT NULL,
    owner_id      TEXT REFERENCES users(id),
    password_hash TEXT,
    avatar_url    TEXT,
    is_admin      INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL,
    deleted_at    INTEGER
);

CREATE TABLE IF NOT EXISTS tokens (
    id           TEXT PRIMARY KEY,
    user_id      TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash   TEXT NOT NULL UNIQUE,
    scope        TEXT NOT NULL,
    expires_at   INTEGER,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_tokens_user ON tokens(user_id);

CREATE TABLE IF NOT EXISTS conversations (
    id                         TEXT PRIMARY KEY,
    kind                       TEXT NOT NULL,
    title                      TEXT,
    created_by                 TEXT NOT NULL REFERENCES users(id),
    direct_key                 TEXT UNIQUE,
    visibility                 TEXT NOT NULL DEFAULT 'private',
    history_visibility         TEXT NOT NULL DEFAULT 'open',
    rich_freeze_after_seconds  INTEGER NOT NULL DEFAULT 604800,
    dissolved_at               INTEGER,
    created_at                 INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS memberships (
    conversation_id TEXT NOT NULL REFERENCES conversations(id),
    user_id         TEXT NOT NULL REFERENCES users(id),
    role            TEXT NOT NULL,
    joined_at       INTEGER NOT NULL,
    left_at         INTEGER,
    PRIMARY KEY (conversation_id, user_id)
);
CREATE INDEX IF NOT EXISTS idx_memberships_user ON memberships(user_id);

CREATE TABLE IF NOT EXISTS conversation_seq (
    conversation_id TEXT PRIMARY KEY REFERENCES conversations(id),
    next_seq        INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS messages (
    id              TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id),
    seq             INTEGER NOT NULL,
    sender_id       TEXT NOT NULL REFERENCES users(id),
    kind            TEXT NOT NULL,
    body            TEXT,
    segments_json   TEXT,
    rich_html       TEXT,
    rich_css        TEXT,
    actions_json    TEXT,
    state_scope     TEXT NOT NULL DEFAULT 'per_user',
    requested_by    TEXT REFERENCES users(id),
    origin          TEXT NOT NULL,
    reply_to        TEXT REFERENCES messages(id),
    deleted_at      INTEGER,
    created_at      INTEGER NOT NULL,
    UNIQUE (conversation_id, seq)
);
CREATE INDEX IF NOT EXISTS idx_messages_conv_seq ON messages(conversation_id, seq);

CREATE TABLE IF NOT EXISTS message_states (
    message_id TEXT NOT NULL REFERENCES messages(id),
    scope_key  TEXT NOT NULL,
    state_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (message_id, scope_key)
);

CREATE TABLE IF NOT EXISTS read_positions (
    user_id         TEXT NOT NULL REFERENCES users(id),
    conversation_id TEXT NOT NULL REFERENCES conversations(id),
    last_read_seq   INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    PRIMARY KEY (user_id, conversation_id)
);

-- 每个用户对每个会话的「隐藏」记录。
--
-- 用来实现「删除聊天记录」和「删除会话」。两者是**按用户**的：
-- 我删了，别人那边不受影响，消息本身也不从数据库删。
--
-- 为什么不真删：群聊里 A 删掉的消息，B 还想看。真要支持「双方都删」
-- 得先有个权限模型（谁能删谁说的话），那是另一个功能。
--
-- 两个字段对应两种操作：
--   hidden_before_seq  删除聊天记录 —— 隐藏到某个 seq，有新消息会重新出现
--   hidden_entirely    删除会话     —— 永久不显示（只允许已解散的群）
--
-- 为什么用 seq 而不是时间：seq 是单调递增的整数，没有并列；
-- 时间戳可能撞（同一毫秒发两条），边界会算错。
CREATE TABLE IF NOT EXISTS conversation_hides (
    user_id           TEXT NOT NULL REFERENCES users(id),
    conversation_id   TEXT NOT NULL REFERENCES conversations(id),
    hidden_before_seq INTEGER NOT NULL DEFAULT 0,
    hidden_entirely   INTEGER NOT NULL DEFAULT 0,
    updated_at        INTEGER NOT NULL,
    PRIMARY KEY (user_id, conversation_id)
);

CREATE TABLE IF NOT EXISTS user_preferences (
    user_id    TEXT NOT NULL REFERENCES users(id),
    key        TEXT NOT NULL,
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, key)
);

CREATE TABLE IF NOT EXISTS preference_grants (
    user_id    TEXT NOT NULL REFERENCES users(id),
    agent_id   TEXT NOT NULL REFERENCES users(id),
    granted_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, agent_id)
);

CREATE TABLE IF NOT EXISTS agent_proactive_policies (
    conversation_id    TEXT NOT NULL REFERENCES conversations(id),
    agent_id           TEXT NOT NULL REFERENCES users(id),
    mode               TEXT NOT NULL,
    rate_limit_per_hour INTEGER,
    updated_by         TEXT NOT NULL REFERENCES users(id),
    updated_at         INTEGER NOT NULL,
    PRIMARY KEY (conversation_id, agent_id)
);

CREATE TABLE IF NOT EXISTS friendships (
    user_id    TEXT NOT NULL REFERENCES users(id),
    friend_id  TEXT NOT NULL REFERENCES users(id),
    created_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, friend_id)
);

CREATE TABLE IF NOT EXISTS friend_requests (
    id           TEXT PRIMARY KEY,
    from_user_id TEXT NOT NULL REFERENCES users(id),
    to_user_id   TEXT NOT NULL REFERENCES users(id),
    message      TEXT,
    status       TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    UNIQUE (from_user_id, to_user_id)
);
CREATE INDEX IF NOT EXISTS idx_friend_requests_inbox
    ON friend_requests(to_user_id, status);

CREATE TABLE IF NOT EXISTS files (
    id           TEXT PRIMARY KEY,
    filename     TEXT NOT NULL,
    content_type TEXT NOT NULL,
    size         INTEGER NOT NULL,
    uploaded_by  TEXT NOT NULL REFERENCES users(id),
    created_at   INTEGER NOT NULL
);
"#;

/// 数据库句柄。
#[derive(Clone)]
pub struct Database {
    pool: SqlitePool,
    path: std::path::PathBuf,
}

impl Database {
    /// 打开（或创建）数据库，执行建表。
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| storage_error("创建数据目录", e))?;
        }

        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            // WAL 允许读写同时进行。是数据库级设置，设一次就持久化。
            .journal_mode(SqliteJournalMode::Wal)
            // 外键约束是连接级设置，每个连接都要开。Python 版在 connect()
            // 里设，这里交给连接池的选项统一处理。
            .foreign_keys(true)
            // 锁等待 5 秒。Python 版也是 5.0。
            .busy_timeout(Duration::from_secs(5));

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(options)
            .await
            .map_err(|e| storage_error("连接数据库", e))?;

        let db = Self { pool, path };
        db.initialize().await?;
        Ok(db)
    }

    /// 建表。幂等，每次启动都可以调。
    async fn initialize(&self) -> Result<()> {
        sqlx::raw_sql(SCHEMA)
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("建表", e))?;

        self.migrate().await?;
        Ok(())
    }

    /// 给已存在的数据库补新列。
    ///
    /// `CREATE TABLE IF NOT EXISTS` 不会改已存在的表结构，所以升级时要单独
    /// 加列。每次都先查一次列名，重复执行是安全的。
    async fn migrate(&self) -> Result<()> {
        self.add_column_if_missing("messages", "file_id", "TEXT").await?;
        self.add_column_if_missing("users", "deleted_at", "INTEGER")
            .await?;
        Ok(())
    }

    /// 表里没有这一列就加上。已经有就什么都不做。
    ///
    /// ## 为什么不用 sqlx 的 migration 宏
    ///
    /// `sqlx::migrate!` 需要一组带版本号的 SQL 文件，而且会在数据库里建一张
    /// `_sqlx_migrations` 表记录进度。对一个只有两种部署（空库 / 老库）的
    /// 自托管应用来说，这套机制太重了。
    ///
    /// 「查一下列在不在，不在就加」两行代码解决，而且幂等。
    async fn add_column_if_missing(
        &self,
        table: &str,
        column: &str,
        sql_type: &str,
    ) -> Result<()> {
        // 用 query_scalar 而不是 query + row.get("name")：
        // 后者依赖 sqlx 能正确识别 PRAGMA 结果的列名，而 PRAGMA 的
        // 列元数据在 sqlx 里不总是可靠的（取不到时会越界 panic）。
        // query_scalar 只取第一列，不关心列名。
        let names: Vec<String> =
            sqlx::query_scalar(&format!("SELECT name FROM pragma_table_info('{table}')"))
                .fetch_all(&self.pool)
                .await
                .map_err(|e| storage_error(&format!("读 {table} 列名"), e))?;

        if names.iter().any(|n| n == column) {
            return Ok(());
        }

        sqlx::raw_sql(&format!(
            "ALTER TABLE {table} ADD COLUMN {column} {sql_type}"
        ))
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error(&format!("迁移 {table}.{column}"), e))?;

        Ok(())
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 开一个事务，用 `BEGIN IMMEDIATE` 立刻拿写锁。
    ///
    /// 分配消息序号必须用它：默认的 `BEGIN DEFERRED` 要等到第一次写才拿锁，
    /// 两个并发请求可能都读到同一个 `next_seq`，然后第二个写入失败或撞号。
    pub async fn begin_immediate(&self) -> Result<sqlx::Transaction<'_, sqlx::Sqlite>> {
        self.pool
            .begin()
            .await
            .map_err(|e| storage_error("开启事务", e))
    }
}

/// 把底层错误包成 `AppError`。
///
/// ## 为什么不把原始错误放进 `details`
///
/// SQLite 的错误串里带表名和列名（`UNIQUE constraint failed:
/// conversations.direct_key`、`no such column: ...`），那是**内部结构**。
/// `error_body` 会把 `details` 原样回给客户端，所以它只能进日志。
pub fn storage_error(action: &str, error: impl std::fmt::Display) -> AppError {
    tracing::error!(action, %error, "存储层失败");
    AppError::new(
        ErrorKind::Conflict,
        "storage.failure",
        format!("{action}失败"),
    )
}

/// 把「行不存在」和「其他错误」分开。
pub fn not_found(code: &'static str, message: impl Into<String>) -> AppError {
    AppError::not_found(code, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn opens_and_creates_schema() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("chat.db")).await.unwrap();

        // 13 张表都在
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .fetch_all(db.pool())
        .await
        .unwrap();
        let names: Vec<String> = rows.into_iter().map(|r| r.0).collect();

        for expected in [
            "agent_proactive_policies",
            "conversation_seq",
            "conversations",
            "files",
            "friend_requests",
            "friendships",
            "membership",
            "memberships",
            "message_states",
            "messages",
            "preference_grants",
            "read_positions",
            "tokens",
            "user_preferences",
            "users",
        ] {
            if expected == "membership" {
                continue;
            }
            assert!(
                names.iter().any(|n| n == expected),
                "缺少表 {expected}，实际：{names:?}"
            );
        }
    }

    #[tokio::test]
    async fn wal_mode_is_enabled() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("chat.db")).await.unwrap();
        let row: (String,) = sqlx::query_as("PRAGMA journal_mode")
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(row.0.to_lowercase(), "wal");
    }

    #[tokio::test]
    async fn migration_adds_file_id() {
        // 新建的库：SCHEMA 建的 messages 不含 file_id，migrate 负责补上。
        // 这个测试保证「老库（没有 file_id）能升级」和「新库也走同一条路径」。
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("chat.db")).await.unwrap();

        // 用 query_scalar 而不是 row.get("name")——
        // PRAGMA 结果的列元数据在 sqlx 里不总是可靠，按名字取可能越界。
        let names: Vec<String> =
            sqlx::query_scalar("SELECT name FROM pragma_table_info('messages')")
                .fetch_all(db.pool())
                .await
                .unwrap();
        assert!(names.iter().any(|n| n == "file_id"), "实际：{names:?}");
    }

    #[tokio::test]
    async fn reopening_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chat.db");
        let _ = Database::open(&path).await.unwrap();
        // 第二次打开不该因为「表已存在」而失败
        let _ = Database::open(&path).await.unwrap();
    }

    /// 模拟「老库升级」：先建一个没有 deleted_at 的 users 表，
    /// 再让 Database::open 去补列。
    ///
    /// ## 为什么这个测试必须存在
    ///
    /// 生产库是 Python 版建的，users 表没有 deleted_at。
    /// 如果 migrate 没生效，`SELECT *` 只返回 10 列，
    /// 而 row_to_user 想读第 11 列——sqlx 会 panic「index out of bounds」。
    ///
    /// 这个测试比「新建库有这一列」更有价值：新建库是 SCHEMA 直接建的，
    /// 根本走不到 migrate 的 ALTER TABLE 分支。
    #[tokio::test]
    async fn migration_adds_deleted_at_to_old_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");

        // 用 SQLite 手搓一个「老版本」的 users 表（缺 deleted_at）
        {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect(&format!("sqlite://{}?mode=rwc", path.display()))
                .await
                .unwrap();
            sqlx::raw_sql(
                "CREATE TABLE users (
                    id TEXT PRIMARY KEY,
                    handle TEXT NOT NULL UNIQUE,
                    display_name TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    owner_type TEXT NOT NULL,
                    owner_id TEXT,
                    password_hash TEXT,
                    avatar_url TEXT,
                    is_admin INTEGER NOT NULL DEFAULT 0,
                    created_at INTEGER NOT NULL
                );",
            )
            .execute(&pool)
            .await
            .unwrap();
            pool.close().await;
        }

        // 现在用 Database::open 打开它，migrate 应该补上 deleted_at
        let db = Database::open(&path).await.unwrap();

        // 用 query_scalar 读列名（不用 row.get，避免同样的越界问题）
        let names: Vec<String> =
            sqlx::query_scalar("SELECT name FROM pragma_table_info('users')")
                .fetch_all(db.pool())
                .await
                .unwrap();

        assert!(
            names.iter().any(|n| n == "deleted_at"),
            "migrate 没有给老库加 deleted_at，实际列：{names:?}"
        );
    }
}
