//! 消息存取的 SQLite 实现。

use async_trait::async_trait;
use chat_capability::MessageStore;
use chat_common::error_codes::msg;
use chat_common::errors::{AppError, Result};
use chat_domain::messaging::{Message, MessageKind, MessageSegment, StateScope};
use chat_domain::shared::{ConversationId, MessageId, RichContent, Timestamp, UserId};
use sqlx::{Row, SqlitePool};

use crate::database::storage_error;

pub struct SqliteMessageStore {
    pool: SqlitePool,
}

impl SqliteMessageStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

fn parse_kind(raw: &str) -> MessageKind {
    match raw {
        "rich" => MessageKind::Rich,
        "image" => MessageKind::Image,
        _ => MessageKind::Text,
    }
}

fn parse_scope(raw: &str) -> StateScope {
    match raw {
        "shared" => StateScope::Shared,
        _ => StateScope::PerUser,
    }
}

fn row_to_message(row: &sqlx::sqlite::SqliteRow) -> Result<Message> {
    let segments: Vec<MessageSegment> = match row.get::<Option<String>, _>("segments_json") {
        Some(raw) if !raw.is_empty() => serde_json::from_str(&raw).unwrap_or_default(),
        _ => Vec::new(),
    };

    let html: Option<String> = row.get("rich_html");
    let css: Option<String> = row.get("rich_css");
    let actions: Vec<chat_domain::shared::ActionSpec> =
        match row.get::<Option<String>, _>("actions_json") {
            Some(raw) if !raw.is_empty() => serde_json::from_str(&raw).unwrap_or_default(),
            _ => Vec::new(),
        };

    let rich = html.map(|html| RichContent {
        html,
        css: css.unwrap_or_default(),
        actions,
    });

    Ok(Message {
        id: MessageId::new(row.get::<String, _>("id")),
        conversation_id: ConversationId::new(row.get::<String, _>("conversation_id")),
        seq: row.get("seq"),
        sender_id: UserId::new(row.get::<String, _>("sender_id")),
        kind: parse_kind(&row.get::<String, _>("kind")),
        body: row.get("body"),
        segments,
        rich,
        file_id: row.get("file_id"),
        state_scope: parse_scope(&row.get::<String, _>("state_scope")),
        requested_by: row
            .get::<Option<String>, _>("requested_by")
            .map(UserId::new),
        origin: row.get("origin"),
        reply_to: row.get::<Option<String>, _>("reply_to").map(MessageId::new),
        created_at: Timestamp(row.get::<i64, _>("created_at")),
    })
}

/// 在事务里分配下一个序号（不提交）。
///
/// 为什么先插一行再读：`BEGIN DEFERRED` 要等到第一次写才拿锁，两个并发请求
/// 可能都读到同一个 `next_seq`，第二个写入就会撞唯一约束。这条
/// `INSERT OR IGNORE` 的作用就是把事务立刻升级成 IMMEDIATE
/// （sqlx 的 `begin()` 只有 DEFERRED，没有 `begin_immediate`）。
async fn allocate_seq_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    conversation_id: &ConversationId,
) -> Result<i64> {
    sqlx::query(
        "INSERT OR IGNORE INTO conversation_seq (conversation_id, next_seq) VALUES (?, 1)",
    )
    .bind(conversation_id.as_str())
    .execute(&mut **tx)
    .await
    .map_err(|e| storage_error("初始化序号", e))?;

    let row: (i64,) =
        sqlx::query_as("SELECT next_seq FROM conversation_seq WHERE conversation_id = ?")
            .bind(conversation_id.as_str())
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| storage_error("读序号", e))?;

    let current = row.0;

    sqlx::query("UPDATE conversation_seq SET next_seq = ? WHERE conversation_id = ?")
        .bind(current + 1)
        .bind(conversation_id.as_str())
        .execute(&mut **tx)
        .await
        .map_err(|e| storage_error("推进序号", e))?;

    Ok(current)
}

/// 在事务里插入一条消息。
///
/// `append`（调用方自己给 seq）和 `append_next`（事务里分配 seq）共用。
async fn insert_message_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    message: &Message,
) -> Result<()> {
    let segments_json = if message.segments.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&message.segments).unwrap_or_default())
    };
    let (rich_html, rich_css) = match &message.rich {
        Some(rich) => (Some(rich.html.clone()), Some(rich.css.clone())),
        None => (None, None),
    };
    let actions_json = message
        .rich
        .as_ref()
        .filter(|r| !r.actions.is_empty())
        .map(|r| serde_json::to_string(&r.actions).unwrap_or_default());

    let result = sqlx::query(
        "INSERT INTO messages (
            id, conversation_id, seq, sender_id, kind, body, segments_json,
            rich_html, rich_css, actions_json, state_scope, requested_by,
            origin, reply_to, deleted_at, created_at, file_id
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?, ?)",
    )
    .bind(message.id.as_str())
    .bind(message.conversation_id.as_str())
    .bind(message.seq)
    .bind(message.sender_id.as_str())
    .bind(match message.kind {
        MessageKind::Text => "text",
        MessageKind::Rich => "rich",
        MessageKind::Image => "image",
    })
    .bind(&message.body)
    .bind(&segments_json)
    .bind(&rich_html)
    .bind(&rich_css)
    .bind(&actions_json)
    .bind(match message.state_scope {
        StateScope::Shared => "shared",
        StateScope::PerUser => "per_user",
    })
    .bind(message.requested_by.as_ref().map(|id| id.as_str()))
    .bind(&message.origin)
    .bind(message.reply_to.as_ref().map(|id| id.as_str()))
    .bind(message.created_at.as_millis())
    .bind(&message.file_id)
    .execute(&mut **tx)
    .await;

    match result {
        Ok(_) => Ok(()),
        Err(e) if is_unique_violation(&e) => Err(AppError::conflict(
            msg::DUPLICATE_ID,
            "这条消息已经发过了（id 重复）",
        )
        .with_details("id", message.id.to_string())),
        Err(e) => Err(storage_error("写入消息", e)),
    }
}

#[async_trait]
impl MessageStore for SqliteMessageStore {
    async fn next_seq(&self, conversation_id: &ConversationId) -> Result<i64> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| storage_error("开启序号事务", e))?;
        let current = allocate_seq_in_tx(&mut tx, conversation_id).await?;
        tx.commit()
            .await
            .map_err(|e| storage_error("提交序号事务", e))?;
        Ok(current)
    }

    async fn append_next(&self, message: &mut Message) -> Result<()> {
        // 分配序号和插入必须是同一个事务。
        //
        // 分成两步的话（先 next_seq 提交、再 append），append 失败时序号已经
        // 消耗掉了：那次失败在会话里留下一个永久空洞。空洞对 `seq > after_seq`
        // 的游标无害，但「有多少条消息」和「最大 seq」从此对不上，排查时很误导。
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| storage_error("开启发消息事务", e))?;

        let seq = allocate_seq_in_tx(&mut tx, &message.conversation_id).await?;
        message.seq = seq;

        insert_message_in_tx(&mut tx, message).await?;

        tx.commit()
            .await
            .map_err(|e| storage_error("提交发消息事务", e))?;
        Ok(())
    }

    async fn append(&self, message: &Message) -> Result<()> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| storage_error("开启写消息事务", e))?;
        insert_message_in_tx(&mut tx, message).await?;
        tx.commit()
            .await
            .map_err(|e| storage_error("提交写消息事务", e))?;
        Ok(())
    }

    async fn get(&self, message_id: &MessageId) -> Result<Option<Message>> {
        let row = sqlx::query("SELECT * FROM messages WHERE id = ?")
            .bind(message_id.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| storage_error("查消息", e))?;
        match row {
            Some(row) => Ok(Some(row_to_message(&row)?)),
            None => Ok(None),
        }
    }

    async fn list_history(
        &self,
        conversation_id: &ConversationId,
        after_seq: i64,
        before_seq: Option<i64>,
        min_seq: i64,
        limit: i64,
        since_ts: Option<chat_domain::shared::Timestamp>,
        until_ts: Option<chat_domain::shared::Timestamp>,
    ) -> Result<Vec<Message>> {
        // since_ts / until_ts 为 None 时用不可能达到的边界，避免写多条 SQL。
        let since = since_ts.map(|t| t.as_millis()).unwrap_or(i64::MIN);
        // 已退出的成员：只看到退群前的消息
        let until = until_ts.map(|t| t.as_millis()).unwrap_or(i64::MAX);

        // 下界取两个条件里更严的那个。
        //
        // 之前「往前翻」那条分支只绑了 min_seq，客户端的 after_seq 被静默丢弃
        // ——传 after_seq=100&before_seq=200 会拿到整个 1..200 区间，看起来
        // 像「重复返回旧消息」。
        let lower = after_seq.max(min_seq);

        let rows = match before_seq {
            // 往前翻：取 seq < before_seq 的最后 N 条。
            //
            // 为什么用 ORDER BY seq DESC：要的是「紧挨着 before_seq 的那 N 条」，
            // 不是「seq 最小的 N 条」。升序 + LIMIT 会拿到最早的那批，
            // 正好是要避免的行为。
            //
            // 取完再 reverse，保证对外永远是「老的在前」。
            Some(before) => {
                let mut rows = sqlx::query(
                    "SELECT * FROM messages
                     WHERE conversation_id = ? AND seq < ? AND seq > ? AND created_at >= ? AND created_at <= ?
                     ORDER BY seq DESC LIMIT ?",
                )
                .bind(conversation_id.as_str())
                .bind(before)
                // lower = max(after_seq, min_seq)：既尊重「删除聊天记录」的
                // 隐藏线，也尊重调用方要的窗口下界
                .bind(lower)
                .bind(since)
                .bind(until)
                .bind(limit)
                .fetch_all(&self.pool)
                .await
                .map_err(|e| storage_error("读历史（往前翻）", e))?;
                rows.reverse();
                rows
            }

            // 往后翻（默认）：原有的增量语义，不变。
            None => sqlx::query(
                "SELECT * FROM messages
                 WHERE conversation_id = ? AND seq > ? AND created_at >= ? AND created_at <= ?
                 ORDER BY seq ASC LIMIT ?",
            )
            .bind(conversation_id.as_str())
            .bind(lower)
            .bind(since)
            .bind(until)
            .bind(limit)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| storage_error("读历史", e))?,
        };

        rows.iter().map(row_to_message).collect()
    }

    async fn last_message(
        &self,
        conversation_id: &ConversationId,
        until_ts: Option<chat_domain::shared::Timestamp>,
    ) -> Result<Option<Message>> {
        let until = until_ts.map(|t| t.as_millis()).unwrap_or(i64::MAX);
        let row = sqlx::query(
            "SELECT * FROM messages
             WHERE conversation_id = ? AND created_at <= ?
             ORDER BY seq DESC LIMIT 1",
        )
        .bind(conversation_id.as_str())
        .bind(until)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| storage_error("读最后一条消息", e))?;
        match row {
            Some(row) => Ok(Some(row_to_message(&row)?)),
            None => Ok(None),
        }
    }

    async fn count_after(&self, conversation_id: &ConversationId, seq: i64) -> Result<usize> {
        let row: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM messages WHERE conversation_id = ? AND seq > ?")
                .bind(conversation_id.as_str())
                .bind(seq)
                .fetch_one(&self.pool)
                .await
                .map_err(|e| storage_error("统计未读", e))?;
        Ok(row.0 as usize)
    }
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::Database(db_err) => {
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
    use crate::conversation_store::SqliteConversationStore;
    use crate::database::Database;
    use crate::user_store::SqliteUserStore;
    use chat_capability::{ConversationStore, UserStore};
    use chat_domain::conversation::{
        Conversation, ConversationKind, HistoryVisibility, MemberRole, Membership, Visibility,
    };
    use chat_domain::identity::{OwnerType, User, UserKind};

    struct Ctx {
        _dir: tempfile::TempDir,
        store: SqliteMessageStore,
        pool: SqlitePool,
    }

    async fn setup() -> Ctx {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("chat.db")).await.unwrap();
        let users = SqliteUserStore::new(db.pool().clone());
        for handle in ["u1", "u2"] {
            users
                .create(&User {
                    id: UserId::new(handle),
                    handle: handle.to_string(),
                    display_name: handle.to_string(),
                    kind: UserKind::Human,
                    owner_type: OwnerType::User,
                    owner_id: None,
                    password_hash: Some("h".to_string()),
                    avatar_url: None,
                    is_admin: false,
                    created_at: Timestamp(1000),
                    deleted_at: None,
                })
                .await
                .unwrap();
        }
        let convs = SqliteConversationStore::new(db.pool().clone());
        convs
            .create(
                &Conversation {
                    id: ConversationId::new("c1"),
                    kind: ConversationKind::Group,
                    title: None,
                    created_by: UserId::new("u1"),
                    direct_key: None,
                    visibility: Visibility::Private,
                    history_visibility: HistoryVisibility::Open,
                    rich_freeze_after_seconds: 604_800,
                    dissolved_at: None,
                    created_at: Timestamp(1000),
                },
                &Membership {
                    conversation_id: ConversationId::new("c1"),
                    user_id: UserId::new("u1"),
                    role: MemberRole::Owner,
                    joined_at: Timestamp(1000),
                    left_at: None,
                },
            )
            .await
            .unwrap();

        Ctx {
            _dir: dir,
            store: SqliteMessageStore::new(db.pool().clone()),
            pool: db.pool().clone(),
        }
    }

    fn text_message(id: &str, seq: i64, body: &str) -> Message {
        Message {
            id: MessageId::new(id),
            conversation_id: ConversationId::new("c1"),
            seq,
            sender_id: UserId::new("u1"),
            kind: MessageKind::Text,
            body: Some(body.to_string()),
            segments: Vec::new(),
            rich: None,
            file_id: None,
            state_scope: StateScope::PerUser,
            requested_by: None,
            origin: "human".to_string(),
            reply_to: None,
            created_at: Timestamp(2000),
        }
    }

    #[tokio::test]
    async fn next_seq_starts_at_one_and_increments() {
        let ctx = setup().await;
        let c = ConversationId::new("c1");
        assert_eq!(ctx.store.next_seq(&c).await.unwrap(), 1);
        assert_eq!(ctx.store.next_seq(&c).await.unwrap(), 2);
        assert_eq!(ctx.store.next_seq(&c).await.unwrap(), 3);
    }

    #[tokio::test]
    async fn next_seq_is_per_conversation() {
        let ctx = setup().await;
        // 给另一个会话建行
        sqlx::raw_sql(
            "INSERT INTO conversations (id, kind, created_by, visibility, history_visibility, rich_freeze_after_seconds, created_at)
             VALUES ('c2', 'group', 'u1', 'private', 'open', 604800, 1000)",
        )
        .execute(&ctx.pool)
        .await
        .unwrap();

        let c1 = ConversationId::new("c1");
        let c2 = ConversationId::new("c2");
        assert_eq!(ctx.store.next_seq(&c1).await.unwrap(), 1);
        assert_eq!(ctx.store.next_seq(&c2).await.unwrap(), 1);
        assert_eq!(ctx.store.next_seq(&c1).await.unwrap(), 2);
    }

    #[tokio::test]
    async fn append_and_read_back() {
        let ctx = setup().await;
        let m = text_message("m1", 1, "你好");
        ctx.store.append(&m).await.unwrap();

        let read = ctx.store.get(&m.id).await.unwrap().unwrap();
        assert_eq!(read.body.as_deref(), Some("你好"));
        assert_eq!(read.kind, MessageKind::Text);
        assert_eq!(read.seq, 1);
        assert_eq!(read.origin, "human");
    }

    #[tokio::test]
    async fn duplicate_id_is_conflict() {
        let ctx = setup().await;
        ctx.store.append(&text_message("m1", 1, "a")).await.unwrap();

        // 同一个 id 再写一次（断网重发场景）
        let err = ctx
            .store
            .append(&text_message("m1", 2, "b"))
            .await
            .unwrap_err();
        assert_eq!(err.code, msg::DUPLICATE_ID);
    }

    #[tokio::test]
    async fn duplicate_seq_is_rejected() {
        let ctx = setup().await;
        ctx.store.append(&text_message("m1", 1, "a")).await.unwrap();
        // 同一个 seq 但不能重复
        let err = ctx
            .store
            .append(&text_message("m2", 1, "b"))
            .await
            .unwrap_err();
        assert_eq!(err.code, msg::DUPLICATE_ID);
    }

    /// 写库失败时不该消耗序号。
    #[tokio::test]
    async fn failed_append_does_not_consume_seq() {
        let ctx = setup().await;

        let mut first = text_message("m1", 0, "a");
        ctx.store.append_next(&mut first).await.unwrap();
        assert_eq!(first.seq, 1);

        // 重复 id → 写入失败，序号必须回滚
        let mut duplicate = text_message("m1", 0, "b");
        assert!(ctx.store.append_next(&mut duplicate).await.is_err());

        let mut third = text_message("m3", 0, "c");
        ctx.store.append_next(&mut third).await.unwrap();
        assert_eq!(third.seq, 2, "失败的那次不该消耗序号");
    }

    #[tokio::test]
    async fn history_is_ordered_by_seq() {
        let ctx = setup().await;
        for (id, seq) in [("m1", 1), ("m2", 2), ("m3", 3)] {
            ctx.store.append(&text_message(id, seq, id)).await.unwrap();
        }
        let history = ctx
            .store
            .list_history(&ConversationId::new("c1"), 0, None, 0, 100, None, None)
            .await
            .unwrap();
        let seqs: Vec<i64> = history.iter().map(|m| m.seq).collect();
        assert_eq!(seqs, vec![1, 2, 3]);
    }

    #[tokio::test]
    async fn last_message_and_count_after() {
        let ctx = setup().await;
        let c = ConversationId::new("c1");

        assert!(ctx.store.last_message(&c, None).await.unwrap().is_none());
        assert_eq!(ctx.store.count_after(&c, 0).await.unwrap(), 0);

        for (id, seq) in [("m1", 1), ("m2", 2), ("m3", 3)] {
            ctx.store.append(&text_message(id, seq, id)).await.unwrap();
        }

        let last = ctx.store.last_message(&c, None).await.unwrap().unwrap();
        assert_eq!(last.seq, 3);
        assert_eq!(ctx.store.count_after(&c, 0).await.unwrap(), 3);
        assert_eq!(ctx.store.count_after(&c, 1).await.unwrap(), 2);
        assert_eq!(ctx.store.count_after(&c, 3).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn history_respects_until_ts_for_left_members() {
        let ctx = setup().await;
        let c = ConversationId::new("c1");

        let mut before_leave = text_message("m1", 1, "退群前的");
        before_leave.created_at = Timestamp(1_000);
        let mut after_leave = text_message("m2", 2, "退群后的");
        after_leave.created_at = Timestamp(3_000);
        ctx.store.append(&before_leave).await.unwrap();
        ctx.store.append(&after_leave).await.unwrap();

        // 不设上限（还在群里）：两条都能看到
        let all = ctx
            .store
            .list_history(&c, 0, None, 0, 100, None, None)
            .await
            .unwrap();
        assert_eq!(all.len(), 2);

        // 退群时间是 2000：只能看到退群前的那条
        let left = ctx
            .store
            .list_history(&c, 0, None, 0, 100, None, Some(Timestamp(2_000)))
            .await
            .unwrap();
        assert_eq!(left.iter().map(|m| m.seq).collect::<Vec<_>>(), vec![1]);

        // 「最后一条消息」也要卡住，否则会话列表里能读到退群后的内容
        let last = ctx
            .store
            .last_message(&c, Some(Timestamp(2_000)))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(last.seq, 1);
        assert_eq!(
            ctx.store.last_message(&c, None).await.unwrap().unwrap().seq,
            2
        );
    }

    /// 同时给 before_seq 和 after_seq 时，两个边界都要生效。
    #[tokio::test]
    async fn history_respects_both_cursors() {
        let ctx = setup().await;
        let c = ConversationId::new("c1");
        for (id, seq) in [("m1", 1), ("m2", 2), ("m3", 3), ("m4", 4), ("m5", 5)] {
            ctx.store.append(&text_message(id, seq, id)).await.unwrap();
        }

        // 只要 (2, 5) 之间的：3 和 4
        let window = ctx
            .store
            .list_history(&c, 2, Some(5), 0, 100, None, None)
            .await
            .unwrap();
        let seqs: Vec<i64> = window.iter().map(|m| m.seq).collect();
        assert_eq!(seqs, vec![3, 4]);
    }

    #[tokio::test]
    async fn rich_message_round_trips() {
        let ctx = setup().await;
        let mut m = text_message("m1", 1, "");
        m.kind = MessageKind::Rich;
        m.body = None;
        m.rich = Some(RichContent {
            html: "<p>x</p>".to_string(),
            css: ".a{color:red}".to_string(),
            actions: Vec::new(),
        });
        ctx.store.append(&m).await.unwrap();

        let read = ctx.store.get(&m.id).await.unwrap().unwrap();
        assert_eq!(read.kind, MessageKind::Rich);
        let rich = read.rich.unwrap();
        assert_eq!(rich.html, "<p>x</p>");
        assert_eq!(rich.css, ".a{color:red}");
    }

    #[tokio::test]
    async fn segments_round_trip() {
        let ctx = setup().await;
        let mut m = text_message("m1", 1, "第一句。第二句。");
        m.segments = vec![
            MessageSegment {
                text: "第一句。".to_string(),
                delay_ms: 100,
            },
            MessageSegment {
                text: "第二句。".to_string(),
                delay_ms: 200,
            },
        ];
        ctx.store.append(&m).await.unwrap();

        let read = ctx.store.get(&m.id).await.unwrap().unwrap();
        assert_eq!(read.segments.len(), 2);
        assert_eq!(read.segments[0].text, "第一句。");
        assert_eq!(read.segments[1].delay_ms, 200);
    }

    #[tokio::test]
    async fn concurrent_next_seq_does_not_duplicate() {
        // 10 个并发请求各取一个序号，结果应该是 1..=10 的排列
        let ctx = setup().await;
        let store = std::sync::Arc::new(ctx.store);
        let c = ConversationId::new("c1");

        let mut handles = Vec::new();
        for _ in 0..10 {
            let store = store.clone();
            let c = c.clone();
            handles.push(tokio::spawn(
                async move { store.next_seq(&c).await.unwrap() },
            ));
        }

        let mut seqs = Vec::new();
        for h in handles {
            seqs.push(h.await.unwrap());
        }
        seqs.sort_unstable();
        assert_eq!(seqs, (1..=10).collect::<Vec<i64>>(), "序号必须唯一且连续");
    }
}
