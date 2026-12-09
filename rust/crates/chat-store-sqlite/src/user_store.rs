//! 用户存取的 SQLite 实现。

use async_trait::async_trait;
use chat_capability::UserStore;
use chat_common::error_codes::auth;
use chat_common::errors::{AppError, Result};
use chat_domain::identity::{OwnerType, User, UserKind};
use chat_domain::shared::{Timestamp, UserId};
use sqlx::{Row, SqlitePool};

use crate::database::storage_error;

/// `users` 表要读的列，**显式列出**。
///
/// ## 为什么不用 `SELECT *`
///
/// sqlx 会缓存 prepared statement 的元数据。如果某个连接在
/// `ALTER TABLE users ADD COLUMN deleted_at` **之前**就 prepare 过
/// `SELECT * FROM users`，它会记住「10 列」。之后即使表变成了 11 列，
/// 这个缓存的 statement 仍按 10 列解码，`row.get("deleted_at")` 就会
/// 越界 panic（`index out of bounds: len is 10 but index is 10`）。
///
/// 这个现象当年在一次「Rust 读 Python 建的老库」的兼容测试里复现过：
/// fixture 是 10 列的老库，`Database::open` 补上第 11 列，但同一个池里的
/// 另一个连接用的是缓存下来的旧 statement。（那个测试依赖 Python 生成的
/// fixture，Python 实现移除时一起删了。）
///
/// 显式列出列名之后，列的顺序和数量都由 SQL 文本决定，不依赖
/// 「表结构不会变」这个在实际部署中不成立的假设。
pub const USER_COLUMNS: &str = "id, handle, display_name, kind, owner_type, owner_id, \
                                password_hash, avatar_url, is_admin, created_at, deleted_at";

pub struct SqliteUserStore {
    pool: SqlitePool,
}

impl SqliteUserStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

/// 把一行映射成 `User`。
fn row_to_user(row: &sqlx::sqlite::SqliteRow) -> Result<User> {
    let kind_raw: String = row.get("kind");
    let owner_raw: String = row.get("owner_type");

    let kind = UserKind::parse(&kind_raw).ok_or_else(|| {
        AppError::new(
            chat_common::errors::ErrorKind::Validation,
            auth::INVALID_HANDLE,
            format!("数据库里的 kind 值不认识：{kind_raw}"),
        )
    })?;
    let owner_type = OwnerType::parse(&owner_raw).ok_or_else(|| {
        AppError::new(
            chat_common::errors::ErrorKind::Validation,
            auth::INVALID_HANDLE,
            format!("数据库里的 owner_type 值不认识：{owner_raw}"),
        )
    })?;

    Ok(User {
        id: UserId::new(row.get::<String, _>("id")),
        handle: row.get("handle"),
        display_name: row.get("display_name"),
        kind,
        owner_type,
        owner_id: row.get::<Option<String>, _>("owner_id").map(UserId::new),
        password_hash: row.get("password_hash"),
        avatar_url: row.get("avatar_url"),
        // SQLite 没有 bool，存的是 0/1
        is_admin: row.get::<i64, _>("is_admin") != 0,
        created_at: Timestamp(row.get::<i64, _>("created_at")),
        // 用 try_get 而不是 get：老数据库（比如 Python 版建的）可能还没有
        // 这一列。`get` 拿不到列会 panic，`try_get` 会返回 Err。
        //
        // 为什么不在 migrate() 里保证一定有这列：migrate 只在 `Database::open`
        // 里跑，而这个映射函数也会被直接连 pool 的测试用到。容错读取让两种
        // 情况都能工作，代价只是一行 unwrap_or。
        deleted_at: row
            .try_get::<Option<i64>, _>("deleted_at")
            .ok()
            .flatten()
            .map(Timestamp),
    })
}

#[async_trait]
impl UserStore for SqliteUserStore {
    async fn get_by_id(&self, user_id: &UserId) -> Result<Option<User>> {
        let row = sqlx::query(&format!("SELECT {USER_COLUMNS} FROM users WHERE id = ?"))
            .bind(user_id.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| storage_error("查用户", e))?;

        match row {
            Some(row) => Ok(Some(row_to_user(&row)?)),
            None => Ok(None),
        }
    }

    async fn get_by_handle(&self, handle: &str) -> Result<Option<User>> {
        // handle 在写入时已统一小写，这里也按小写查，保证大小写不敏感
        let row = sqlx::query(&format!(
            "SELECT {USER_COLUMNS} FROM users WHERE handle = ?"
        ))
        .bind(handle.to_lowercase())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| storage_error("查用户", e))?;

        match row {
            Some(row) => Ok(Some(row_to_user(&row)?)),
            None => Ok(None),
        }
    }

    async fn create(&self, user: &User) -> Result<()> {
        let result = sqlx::query(
            "INSERT INTO users (
                id, handle, display_name, kind, owner_type, owner_id,
                password_hash, avatar_url, is_admin, created_at, deleted_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(user.id.as_str())
        .bind(&user.handle)
        .bind(&user.display_name)
        .bind(user.kind.as_str())
        .bind(user.owner_type.as_str())
        .bind(user.owner_id.as_ref().map(|id| id.as_str()))
        .bind(&user.password_hash)
        .bind(&user.avatar_url)
        .bind(i64::from(user.is_admin))
        .bind(user.created_at.as_millis())
        .bind(user.deleted_at.map(|t| t.as_millis()))
        .execute(&self.pool)
        .await;

        match result {
            Ok(_) => Ok(()),
            Err(e) => {
                // handle 上有 UNIQUE 约束。撞上说明用户已存在——这是业务冲突，
                // 不是存储故障，要给客户端一个能理解的错误码。
                if is_unique_violation(&e) {
                    Err(AppError::conflict(auth::HANDLE_TAKEN, "用户名已被占用")
                        .with_details("handle", user.handle.clone()))
                } else {
                    Err(storage_error("创建用户", e))
                }
            }
        }
    }

    async fn update(&self, user: &User) -> Result<()> {
        sqlx::query(
            "UPDATE users SET
                handle = ?, display_name = ?, kind = ?, owner_type = ?, owner_id = ?,
                password_hash = ?, avatar_url = ?, is_admin = ?, deleted_at = ?
             WHERE id = ?",
        )
        .bind(&user.handle)
        .bind(&user.display_name)
        .bind(user.kind.as_str())
        .bind(user.owner_type.as_str())
        .bind(user.owner_id.as_ref().map(|id| id.as_str()))
        .bind(&user.password_hash)
        .bind(&user.avatar_url)
        .bind(i64::from(user.is_admin))
        .bind(user.deleted_at.map(|t| t.as_millis()))
        .bind(user.id.as_str())
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error("更新用户", e))?;
        Ok(())
    }

    async fn count_all(&self) -> Result<usize> {
        let row: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| storage_error("统计用户数", e))?;
        Ok(row.0 as usize)
    }

    async fn count_agents_owned_by(&self, owner_id: &UserId) -> Result<usize> {
        // 只算「活着」的 agent。删掉的应该把配额还回去，
        // 否则用户删了 10 个就再也建不了新的。
        let row: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM users
             WHERE owner_type = ? AND owner_id = ? AND deleted_at IS NULL",
        )
        .bind(OwnerType::User.as_str())
        .bind(owner_id.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| storage_error("统计 agent 数量", e))?;
        Ok(row.0 as usize)
    }

    async fn list_agents_owned_by(&self, owner_id: &UserId) -> Result<Vec<User>> {
        let rows = sqlx::query(&format!(
            "SELECT {USER_COLUMNS} FROM users
             WHERE owner_type = ? AND owner_id = ? AND kind = ? AND deleted_at IS NULL
             ORDER BY created_at ASC"
        ))
        .bind(OwnerType::User.as_str())
        .bind(owner_id.as_str())
        .bind(UserKind::Agent.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| storage_error("列出 agent", e))?;

        rows.iter().map(row_to_user).collect()
    }

    async fn soft_delete(&self, user_id: &UserId, at: Timestamp) -> Result<()> {
        sqlx::query("UPDATE users SET deleted_at = ? WHERE id = ? AND deleted_at IS NULL")
            .bind(at.as_millis())
            .bind(user_id.as_str())
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("软删除账号", e))?;
        Ok(())
    }
}

/// 判断是不是 UNIQUE 约束冲突。
fn is_unique_violation(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::Database(db_err) => {
            // SQLite 的错误码 2067 = SQLITE_CONSTRAINT_UNIQUE
            db_err
                .code()
                .map(|c| c == "2067" || c == "1555")
                .unwrap_or(false)
                || db_err.message().contains("UNIQUE constraint failed")
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;

    async fn setup() -> (tempfile::TempDir, SqliteUserStore) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("chat.db")).await.unwrap();
        let store = SqliteUserStore::new(db.pool().clone());
        (dir, store)
    }

    fn sample(handle: &str) -> User {
        User {
            id: UserId::new(format!("u-{handle}")),
            handle: handle.to_string(),
            display_name: handle.to_string(),
            kind: UserKind::Human,
            owner_type: OwnerType::User,
            owner_id: None,
            password_hash: Some("hash".to_string()),
            avatar_url: None,
            is_admin: false,
            created_at: Timestamp(1000),
            deleted_at: None,
        }
    }

    #[tokio::test]
    async fn create_and_read_back() {
        let (_dir, store) = setup().await;
        let user = sample("alice");
        store.create(&user).await.unwrap();

        let by_id = store.get_by_id(&user.id).await.unwrap().unwrap();
        assert_eq!(by_id.handle, "alice");
        assert_eq!(by_id.created_at, Timestamp(1000));
        assert!(!by_id.is_admin);

        let by_handle = store.get_by_handle("alice").await.unwrap().unwrap();
        assert_eq!(by_handle.id, user.id);
    }

    #[tokio::test]
    async fn handle_lookup_is_case_insensitive() {
        let (_dir, store) = setup().await;
        store.create(&sample("alice")).await.unwrap();
        assert!(store.get_by_handle("ALICE").await.unwrap().is_some());
        assert!(store.get_by_handle("Alice").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn duplicate_handle_is_conflict() {
        let (_dir, store) = setup().await;
        store.create(&sample("alice")).await.unwrap();

        let mut second = sample("alice");
        second.id = UserId::new("other-id");
        let err = store.create(&second).await.unwrap_err();
        assert_eq!(err.code, auth::HANDLE_TAKEN);
    }

    #[tokio::test]
    async fn count_all_and_agents() {
        let (_dir, store) = setup().await;
        assert_eq!(store.count_all().await.unwrap(), 0);

        store.create(&sample("human1")).await.unwrap();
        assert_eq!(store.count_all().await.unwrap(), 1);

        // sample() 生成的 id 是 "u-{handle}"，不是 handle 本身
        let owner = UserId::new("u-human1");
        // 两个该拥有者名下的 agent
        for i in 0..2 {
            let mut agent = sample(&format!("bot{i}"));
            agent.kind = UserKind::Agent;
            agent.owner_id = Some(owner.clone());
            store.create(&agent).await.unwrap();
        }
        // 一个平台 agent（owner_type=platform，不算某个用户的配额）
        let mut platform = sample("shared");
        platform.kind = UserKind::Agent;
        platform.owner_type = OwnerType::Platform;
        store.create(&platform).await.unwrap();

        assert_eq!(store.count_agents_owned_by(&owner).await.unwrap(), 2);
        assert_eq!(store.count_all().await.unwrap(), 4);
    }

    #[tokio::test]
    async fn admin_flag_round_trips() {
        let (_dir, store) = setup().await;
        let mut user = sample("boss");
        user.is_admin = true;
        store.create(&user).await.unwrap();

        let read = store.get_by_id(&user.id).await.unwrap().unwrap();
        assert!(read.is_admin);
    }

    #[tokio::test]
    async fn missing_user_returns_none() {
        let (_dir, store) = setup().await;
        assert!(store
            .get_by_id(&UserId::new("nope"))
            .await
            .unwrap()
            .is_none());
        assert!(store.get_by_handle("nope").await.unwrap().is_none());
    }
}
