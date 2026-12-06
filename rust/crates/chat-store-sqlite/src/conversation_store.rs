//! 会话与成员关系存取的 SQLite 实现。

use async_trait::async_trait;
use chat_capability::ConversationStore;
use chat_common::errors::Result;
use chat_domain::conversation::{
    Conversation, ConversationKind, HistoryVisibility, MemberRole, Membership, Visibility,
};
use chat_domain::shared::{ConversationId, Timestamp, UserId};
use sqlx::{Row, SqlitePool};

use crate::database::storage_error;

pub struct SqliteConversationStore {
    pool: SqlitePool,
}

impl SqliteConversationStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

fn parse_kind(raw: &str) -> ConversationKind {
    match raw {
        "direct" => ConversationKind::Direct,
        _ => ConversationKind::Group,
    }
}

fn parse_visibility(raw: &str) -> Visibility {
    match raw {
        "public" => Visibility::Public,
        _ => Visibility::Private,
    }
}

fn parse_history(raw: &str) -> HistoryVisibility {
    match raw {
        "after_join" => HistoryVisibility::AfterJoin,
        _ => HistoryVisibility::Open,
    }
}

fn parse_role(raw: &str) -> MemberRole {
    match raw {
        "owner" => MemberRole::Owner,
        "admin" => MemberRole::Admin,
        _ => MemberRole::Member,
    }
}

fn row_to_conversation(row: &sqlx::sqlite::SqliteRow) -> Conversation {
    Conversation {
        id: ConversationId::new(row.get::<String, _>("id")),
        kind: parse_kind(&row.get::<String, _>("kind")),
        title: row.get("title"),
        created_by: UserId::new(row.get::<String, _>("created_by")),
        direct_key: row.get("direct_key"),
        visibility: parse_visibility(&row.get::<String, _>("visibility")),
        history_visibility: parse_history(&row.get::<String, _>("history_visibility")),
        rich_freeze_after_seconds: row.get::<i64, _>("rich_freeze_after_seconds") as u64,
        dissolved_at: row.get::<Option<i64>, _>("dissolved_at").map(Timestamp),
        created_at: Timestamp(row.get::<i64, _>("created_at")),
    }
}

fn row_to_membership(row: &sqlx::sqlite::SqliteRow) -> Membership {
    Membership {
        conversation_id: ConversationId::new(row.get::<String, _>("conversation_id")),
        user_id: UserId::new(row.get::<String, _>("user_id")),
        role: parse_role(&row.get::<String, _>("role")),
        joined_at: Timestamp(row.get::<i64, _>("joined_at")),
        left_at: row.get::<Option<i64>, _>("left_at").map(Timestamp),
    }
}

#[async_trait]
impl ConversationStore for SqliteConversationStore {
    async fn get(&self, conversation_id: &ConversationId) -> Result<Option<Conversation>> {
        let row = sqlx::query("SELECT * FROM conversations WHERE id = ?")
            .bind(conversation_id.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| storage_error("查会话", e))?;
        Ok(row.as_ref().map(row_to_conversation))
    }

    async fn get_by_direct_key(&self, direct_key: &str) -> Result<Option<Conversation>> {
        let row = sqlx::query("SELECT * FROM conversations WHERE direct_key = ?")
            .bind(direct_key)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| storage_error("按私聊键查会话", e))?;
        Ok(row.as_ref().map(row_to_conversation))
    }

    async fn create_with_members(
        &self,
        conversation: &Conversation,
        owner: &Membership,
        others: &[Membership],
    ) -> Result<()> {
        // 所有写入必须在同一个事务里：否则中途失败会留下「会话存在但没有
        // 任何成员」的孤儿记录，或者一个人数不足、谁也没通知过的半成品群。
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| storage_error("开启建群事务", e))?;

        sqlx::query(
            "INSERT INTO conversations (
                id, kind, title, created_by, direct_key, visibility,
                history_visibility, rich_freeze_after_seconds, dissolved_at, created_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(conversation.id.as_str())
        .bind(match conversation.kind {
            ConversationKind::Direct => "direct",
            ConversationKind::Group => "group",
        })
        .bind(&conversation.title)
        .bind(conversation.created_by.as_str())
        .bind(&conversation.direct_key)
        .bind(match conversation.visibility {
            Visibility::Private => "private",
            Visibility::Public => "public",
        })
        .bind(match conversation.history_visibility {
            HistoryVisibility::Open => "open",
            HistoryVisibility::AfterJoin => "after_join",
        })
        .bind(conversation.rich_freeze_after_seconds as i64)
        .bind(conversation.dissolved_at.map(|t| t.as_millis()))
        .bind(conversation.created_at.as_millis())
        .execute(&mut *tx)
        .await
        .map_err(|e| storage_error("创建会话", e))?;

        sqlx::query(
            "INSERT INTO memberships (conversation_id, user_id, role, joined_at, left_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(owner.conversation_id.as_str())
        .bind(owner.user_id.as_str())
        .bind(match owner.role {
            MemberRole::Owner => "owner",
            MemberRole::Admin => "admin",
            MemberRole::Member => "member",
        })
        .bind(owner.joined_at.as_millis())
        .bind(owner.left_at.map(|t| t.as_millis()))
        .execute(&mut *tx)
        .await
        .map_err(|e| storage_error("创建群主成员关系", e))?;

        for member in others {
            sqlx::query(
                "INSERT INTO memberships (conversation_id, user_id, role, joined_at, left_at)
                 VALUES (?, ?, ?, ?, ?)",
            )
            .bind(member.conversation_id.as_str())
            .bind(member.user_id.as_str())
            .bind(match member.role {
                MemberRole::Owner => "owner",
                MemberRole::Admin => "admin",
                MemberRole::Member => "member",
            })
            .bind(member.joined_at.as_millis())
            .bind(member.left_at.map(|t| t.as_millis()))
            .execute(&mut *tx)
            .await
            .map_err(|e| storage_error("添加建群成员", e))?;
        }

        tx.commit()
            .await
            .map_err(|e| storage_error("提交建群事务", e))?;
        Ok(())
    }

    async fn list_for_user(&self, user_id: &UserId) -> Result<Vec<Conversation>> {
        // 包括已退出的（left_at 非空）：退群后仍要能看到会话和只读历史
        let rows = sqlx::query(
            "SELECT c.* FROM conversations c
             JOIN memberships m ON m.conversation_id = c.id
             WHERE m.user_id = ?
             ORDER BY c.created_at DESC",
        )
        .bind(user_id.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| storage_error("查用户会话", e))?;

        Ok(rows.iter().map(row_to_conversation).collect())
    }

    async fn get_membership(
        &self,
        conversation_id: &ConversationId,
        user_id: &UserId,
    ) -> Result<Option<Membership>> {
        let row =
            sqlx::query("SELECT * FROM memberships WHERE conversation_id = ? AND user_id = ?")
                .bind(conversation_id.as_str())
                .bind(user_id.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| storage_error("查成员关系", e))?;
        Ok(row.as_ref().map(row_to_membership))
    }

    async fn list_members(
        &self,
        conversation_id: &ConversationId,
        active_only: bool,
    ) -> Result<Vec<Membership>> {
        let sql = if active_only {
            "SELECT * FROM memberships WHERE conversation_id = ? AND left_at IS NULL ORDER BY joined_at"
        } else {
            "SELECT * FROM memberships WHERE conversation_id = ? ORDER BY joined_at"
        };
        let rows = sqlx::query(sql)
            .bind(conversation_id.as_str())
            .fetch_all(&self.pool)
            .await
            .map_err(|e| storage_error("查会话成员", e))?;
        Ok(rows.iter().map(row_to_membership).collect())
    }

    async fn add_member(&self, membership: &Membership) -> Result<()> {
        // 主键是 (conversation_id, user_id)，所以「已在群里」时插入会冲突。
        // 用 UPSERT 处理两种情况：
        //   - 之前退出过（left_at 非空）→ 恢复为活跃，更新 role 和 joined_at
        //   - 本来就在（left_at 为空）→ 保持原样，不重置 joined_at
        sqlx::query(
            "INSERT INTO memberships (conversation_id, user_id, role, joined_at, left_at)
             VALUES (?, ?, ?, ?, NULL)
             ON CONFLICT(conversation_id, user_id) DO UPDATE SET
                role = CASE WHEN memberships.left_at IS NULL
                            THEN memberships.role ELSE excluded.role END,
                joined_at = CASE WHEN memberships.left_at IS NULL
                                 THEN memberships.joined_at ELSE excluded.joined_at END,
                left_at = NULL",
        )
        .bind(membership.conversation_id.as_str())
        .bind(membership.user_id.as_str())
        .bind(match membership.role {
            MemberRole::Owner => "owner",
            MemberRole::Admin => "admin",
            MemberRole::Member => "member",
        })
        .bind(membership.joined_at.as_millis())
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error("加成员", e))?;
        Ok(())
    }

    async fn mark_left(
        &self,
        conversation_id: &ConversationId,
        user_id: &UserId,
        at: Timestamp,
    ) -> Result<()> {
        sqlx::query("UPDATE memberships SET left_at = ? WHERE conversation_id = ? AND user_id = ?")
            .bind(at.as_millis())
            .bind(conversation_id.as_str())
            .bind(user_id.as_str())
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("标记离开", e))?;
        Ok(())
    }

    async fn update_role(
        &self,
        conversation_id: &ConversationId,
        user_id: &UserId,
        role: MemberRole,
    ) -> Result<()> {
        sqlx::query("UPDATE memberships SET role = ? WHERE conversation_id = ? AND user_id = ?")
            .bind(match role {
                MemberRole::Owner => "owner",
                MemberRole::Admin => "admin",
                MemberRole::Member => "member",
            })
            .bind(conversation_id.as_str())
            .bind(user_id.as_str())
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("更新角色", e))?;
        Ok(())
    }

    async fn update_roles(
        &self,
        conversation_id: &ConversationId,
        updates: &[(UserId, MemberRole)],
    ) -> Result<()> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| storage_error("开始角色事务", e))?;

        for (user_id, role) in updates {
            sqlx::query("UPDATE memberships SET role = ? WHERE conversation_id = ? AND user_id = ?")
                .bind(match role {
                    MemberRole::Owner => "owner",
                    MemberRole::Admin => "admin",
                    MemberRole::Member => "member",
                })
                .bind(conversation_id.as_str())
                .bind(user_id.as_str())
                .execute(&mut *tx)
                .await
                .map_err(|e| storage_error("更新角色", e))?;
        }

        tx.commit()
            .await
            .map_err(|e| storage_error("提交角色事务", e))?;
        Ok(())
    }

    async fn update_title(&self, conversation_id: &ConversationId, title: &str) -> Result<()> {
        sqlx::query("UPDATE conversations SET title = ? WHERE id = ?")
            .bind(title)
            .bind(conversation_id.as_str())
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("改群名", e))?;
        Ok(())
    }

    async fn dissolve(&self, conversation_id: &ConversationId, at: Timestamp) -> Result<()> {
        sqlx::query("UPDATE conversations SET dissolved_at = ? WHERE id = ?")
            .bind(at.as_millis())
            .bind(conversation_id.as_str())
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("解散会话", e))?;
        Ok(())
    }

    async fn update(&self, conversation: &Conversation) -> Result<()> {
        sqlx::query(
            "UPDATE conversations SET
                title = ?, visibility = ?, history_visibility = ?,
                rich_freeze_after_seconds = ?, dissolved_at = ?
             WHERE id = ?",
        )
        .bind(&conversation.title)
        .bind(match conversation.visibility {
            Visibility::Private => "private",
            Visibility::Public => "public",
        })
        .bind(match conversation.history_visibility {
            HistoryVisibility::Open => "open",
            HistoryVisibility::AfterJoin => "after_join",
        })
        .bind(conversation.rich_freeze_after_seconds as i64)
        .bind(conversation.dissolved_at.map(|t| t.as_millis()))
        .bind(conversation.id.as_str())
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error("更新会话", e))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use crate::user_store::SqliteUserStore;
    use chat_capability::UserStore;
    use chat_domain::identity::{OwnerType, User, UserKind};

    struct Ctx {
        _dir: tempfile::TempDir,
        store: SqliteConversationStore,
    }

    async fn setup() -> Ctx {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("chat.db")).await.unwrap();
        let users = SqliteUserStore::new(db.pool().clone());
        for handle in ["u1", "u2", "u3"] {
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
        Ctx {
            _dir: dir,
            store: SqliteConversationStore::new(db.pool().clone()),
        }
    }

    fn group(id: &str, owner: &str) -> (Conversation, Membership) {
        let conv = Conversation {
            id: ConversationId::new(id),
            kind: ConversationKind::Group,
            title: Some("测试群".to_string()),
            created_by: UserId::new(owner),
            direct_key: None,
            visibility: Visibility::Private,
            history_visibility: HistoryVisibility::AfterJoin,
            rich_freeze_after_seconds: 604_800,
            dissolved_at: None,
            created_at: Timestamp(1000),
        };
        let membership = Membership {
            conversation_id: ConversationId::new(id),
            user_id: UserId::new(owner),
            role: MemberRole::Owner,
            joined_at: Timestamp(1000),
            left_at: None,
        };
        (conv, membership)
    }

    #[tokio::test]
    async fn create_inserts_conversation_and_owner() {
        let ctx = setup().await;
        let (conv, owner) = group("c1", "u1");
        ctx.store.create(&conv, &owner).await.unwrap();

        let read = ctx.store.get(&conv.id).await.unwrap().unwrap();
        assert_eq!(read.title.as_deref(), Some("测试群"));
        assert_eq!(read.kind, ConversationKind::Group);

        let members = ctx.store.list_members(&conv.id, true).await.unwrap();
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].role, MemberRole::Owner);
    }

    #[tokio::test]
    async fn create_is_atomic() {
        let ctx = setup().await;
        // 群主是不存在的用户 → 成员关系那步会外键失败
        let (conv, mut owner) = group("c1", "u1");
        owner.user_id = UserId::new("ghost");

        assert!(ctx.store.create(&conv, &owner).await.is_err());

        // 会话也不该留下
        assert!(ctx.store.get(&conv.id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn create_with_members_is_atomic() {
        let ctx = setup().await;
        let (conv, owner) = group("c1", "u1");

        // 一个是好成员，一个是幽灵用户：整批应该回滚
        let good = Membership {
            conversation_id: conv.id.clone(),
            user_id: UserId::new("u2"),
            role: MemberRole::Member,
            joined_at: Timestamp(1000),
            left_at: None,
        };
        let ghost = Membership {
            conversation_id: conv.id.clone(),
            user_id: UserId::new("ghost"),
            role: MemberRole::Member,
            joined_at: Timestamp(1000),
            left_at: None,
        };

        let result = ctx
            .store
            .create_with_members(&conv, &owner, &[good, ghost])
            .await;
        assert!(result.is_err());

        // 会话、群主、好成员都不该留下
        assert!(ctx.store.get(&conv.id).await.unwrap().is_none());
        assert!(ctx
            .store
            .get_membership(&conv.id, &UserId::new("u2"))
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn direct_key_is_unique() {
        let ctx = setup().await;
        let (mut a, owner) = group("c1", "u1");
        a.direct_key = Some("u1|u2".to_string());
        a.kind = ConversationKind::Direct;
        ctx.store.create(&a, &owner).await.unwrap();

        let found = ctx.store.get_by_direct_key("u1|u2").await.unwrap().unwrap();
        assert_eq!(found.id, ConversationId::new("c1"));

        // 同一个 direct_key 不能再建一个会话
        let (mut b, owner2) = group("c2", "u1");
        b.direct_key = Some("u1|u2".to_string());
        b.kind = ConversationKind::Direct;
        assert!(ctx.store.create(&b, &owner2).await.is_err());
    }

    #[tokio::test]
    async fn add_member_restores_left_member() {
        let ctx = setup().await;
        let (conv, owner) = group("c1", "u1");
        ctx.store.create(&conv, &owner).await.unwrap();

        let member = Membership {
            conversation_id: conv.id.clone(),
            user_id: UserId::new("u2"),
            role: MemberRole::Member,
            joined_at: Timestamp(2000),
            left_at: None,
        };
        ctx.store.add_member(&member).await.unwrap();
        ctx.store
            .mark_left(&conv.id, &UserId::new("u2"), Timestamp(3000))
            .await
            .unwrap();

        let left = ctx
            .store
            .get_membership(&conv.id, &UserId::new("u2"))
            .await
            .unwrap()
            .unwrap();
        assert!(!left.is_active());

        // 再加一次：应该恢复为活跃，而不是报主键冲突
        ctx.store.add_member(&member).await.unwrap();
        let back = ctx
            .store
            .get_membership(&conv.id, &UserId::new("u2"))
            .await
            .unwrap()
            .unwrap();
        assert!(back.is_active());
    }

    #[tokio::test]
    async fn list_keeps_left_members() {
        let ctx = setup().await;
        let (conv, owner) = group("c1", "u1");
        ctx.store.create(&conv, &owner).await.unwrap();
        ctx.store
            .add_member(&Membership {
                conversation_id: conv.id.clone(),
                user_id: UserId::new("u2"),
                role: MemberRole::Member,
                joined_at: Timestamp(2000),
                left_at: None,
            })
            .await
            .unwrap();
        ctx.store
            .mark_left(&conv.id, &UserId::new("u2"), Timestamp(3000))
            .await
            .unwrap();

        let list = ctx.store.list_for_user(&UserId::new("u2")).await.unwrap();
        assert_eq!(list.len(), 1, "退群后仍应能看到会话和只读历史");
    }

    #[tokio::test]
    async fn dissolve_and_role_update() {
        let ctx = setup().await;
        let (conv, owner) = group("c1", "u1");
        ctx.store.create(&conv, &owner).await.unwrap();

        ctx.store
            .update_role(&conv.id, &UserId::new("u1"), MemberRole::Admin)
            .await
            .unwrap();
        let m = ctx
            .store
            .get_membership(&conv.id, &UserId::new("u1"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(m.role, MemberRole::Admin);

        ctx.store.dissolve(&conv.id, Timestamp(5000)).await.unwrap();
        let c = ctx.store.get(&conv.id).await.unwrap().unwrap();
        assert!(c.is_dissolved());
        assert_eq!(c.dissolved_at, Some(Timestamp(5000)));
    }

    #[tokio::test]
    async fn missing_conversation_returns_none() {
        let ctx = setup().await;
        assert!(ctx
            .store
            .get(&ConversationId::new("nope"))
            .await
            .unwrap()
            .is_none());
    }
}
