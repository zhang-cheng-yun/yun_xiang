//! 会话隐藏记录的 SQLite 实现。

use async_trait::async_trait;
use chat_capability::{ConversationHide, ConversationHideStore};
use chat_common::errors::Result;
use chat_domain::shared::{ConversationId, UserId};
use sqlx::{Row, SqlitePool};

use crate::database::storage_error;

pub struct SqliteConversationHideStore {
    pool: SqlitePool,
}

impl SqliteConversationHideStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

fn row_to_hide(row: &sqlx::sqlite::SqliteRow) -> ConversationHide {
    ConversationHide {
        user_id: UserId::new(row.get::<String, _>("user_id")),
        conversation_id: ConversationId::new(row.get::<String, _>("conversation_id")),
        hidden_before_seq: row.get::<i64, _>("hidden_before_seq"),
        hidden_entirely: row.get::<i64, _>("hidden_entirely") != 0,
    }
}

#[async_trait]
impl ConversationHideStore for SqliteConversationHideStore {
    async fn get(
        &self,
        user_id: &UserId,
        conversation_id: &ConversationId,
    ) -> Result<Option<ConversationHide>> {
        let row = sqlx::query(
            "SELECT * FROM conversation_hides
             WHERE user_id = ? AND conversation_id = ?",
        )
        .bind(user_id.as_str())
        .bind(conversation_id.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| storage_error("查会话隐藏记录", e))?;

        Ok(row.as_ref().map(row_to_hide))
    }

    async fn upsert(&self, hide: &ConversationHide) -> Result<()> {
        // 整行覆盖。`updated_at` 用数据库的时间——这个字段只用于排错，
        // 不需要和业务时间一致，避免调用方还要传一个 Timestamp 进来。
        sqlx::query(
            "INSERT INTO conversation_hides
                (user_id, conversation_id, hidden_before_seq, hidden_entirely, updated_at)
             VALUES (?, ?, ?, ?, CAST(strftime('%s','now') AS INTEGER) * 1000)
             ON CONFLICT(user_id, conversation_id) DO UPDATE SET
                hidden_before_seq = excluded.hidden_before_seq,
                hidden_entirely   = excluded.hidden_entirely,
                updated_at        = excluded.updated_at",
        )
        .bind(hide.user_id.as_str())
        .bind(hide.conversation_id.as_str())
        .bind(hide.hidden_before_seq)
        .bind(if hide.hidden_entirely { 1i64 } else { 0i64 })
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error("写会话隐藏记录", e))?;

        Ok(())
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
    use chat_domain::shared::Timestamp;

    struct Ctx {
        _dir: tempfile::TempDir,
        store: SqliteConversationHideStore,
        conv: ConversationId,
        user: UserId,
    }

    /// 建一个最小可用的环境。
    ///
    /// `conversation_hides` 表对 `users` 和 `conversations` 都有外键，
    /// 所以不能只插 hide 记录——必须先有真实的 user 和 conversation。
    /// 这一点在写测试时容易忘，报错是 `FOREIGN KEY constraint failed`。
    async fn setup() -> Ctx {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("chat.db")).await.unwrap();
        let pool = db.pool().clone();

        let users = SqliteUserStore::new(pool.clone());
        let user_id = UserId::new("u1");
        users
            .create(&User {
                id: user_id.clone(),
                handle: "u1".to_string(),
                display_name: "u1".to_string(),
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

        let convs = SqliteConversationStore::new(pool.clone());
        let conv_id = ConversationId::new("c1");
        convs
            .create(
                &Conversation {
                    id: conv_id.clone(),
                    kind: ConversationKind::Group,
                    title: Some("测试群".to_string()),
                    created_by: user_id.clone(),
                    direct_key: None,
                    visibility: Visibility::Private,
                    history_visibility: HistoryVisibility::AfterJoin,
                    rich_freeze_after_seconds: 604_800,
                    dissolved_at: None,
                    created_at: Timestamp(1000),
                },
                &Membership {
                    conversation_id: conv_id.clone(),
                    user_id: user_id.clone(),
                    role: MemberRole::Owner,
                    joined_at: Timestamp(1000),
                    left_at: None,
                },
            )
            .await
            .unwrap();

        Ctx {
            _dir: dir,
            store: SqliteConversationHideStore::new(pool),
            conv: conv_id,
            user: user_id,
        }
    }

    #[tokio::test]
    async fn missing_record_is_none() {
        let ctx = setup().await;
        let got = ctx.store.get(&ctx.user, &ctx.conv).await.unwrap();
        assert!(got.is_none());
    }

    #[tokio::test]
    async fn upsert_then_get() {
        let ctx = setup().await;
        let mut hide = ConversationHide::none(ctx.user.clone(), ctx.conv.clone());
        hide.hidden_before_seq = 42;
        ctx.store.upsert(&hide).await.unwrap();

        let got = ctx.store.get(&ctx.user, &ctx.conv).await.unwrap().unwrap();
        assert_eq!(got.hidden_before_seq, 42);
        assert!(!got.hidden_entirely);
    }

    #[tokio::test]
    async fn upsert_overwrites() {
        let ctx = setup().await;
        let mut hide = ConversationHide::none(ctx.user.clone(), ctx.conv.clone());
        hide.hidden_before_seq = 42;
        ctx.store.upsert(&hide).await.unwrap();

        hide.hidden_before_seq = 100;
        hide.hidden_entirely = true;
        ctx.store.upsert(&hide).await.unwrap();

        let got = ctx.store.get(&ctx.user, &ctx.conv).await.unwrap().unwrap();
        assert_eq!(got.hidden_before_seq, 100);
        assert!(got.hidden_entirely);
    }

    #[tokio::test]
    async fn hides_boundary() {
        let mut hide = ConversationHide::none(UserId::new("u1"), ConversationId::new("c1"));
        hide.hidden_before_seq = 10;
        // 含边界：seq 10 也隐藏
        assert!(hide.hides(10));
        assert!(hide.hides(9));
        assert!(!hide.hides(11));

        hide.hidden_entirely = true;
        assert!(hide.hides(999));
    }
}
