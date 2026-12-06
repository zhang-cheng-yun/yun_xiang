//! 应用层内部共享的查询函数。
//!
//! 为什么允许这一个「共享模块」
//! --------------------------
//! 应用层的业务模块之间不允许互相依赖。但有几个操作几乎所有模块都要做：
//! 按 ID 取会话、取会话成员 ID、校验成员资格。
//!
//! 如果每个模块各写一份，将来「取会话时要不要顺带校验解散」这类规则改动
//! 就会漏掉几处。所以提取到这里。
//!
//! 这里**只放纯查询和前置校验**，不放任何业务判断（谁能做什么）——那在
//! `chat-domain::conversation::permissions`。

use chat_capability::ConversationStore;
use chat_common::error_codes::conv;
use chat_common::errors::{AppError, Result};
use chat_domain::conversation::{Conversation, Membership};
use chat_domain::shared::{ConversationId, UserId};

/// 按 ID 取会话，不存在就报 `conv.not_found`。
pub async fn require_conversation(
    convs: &dyn ConversationStore,
    conversation_id: &ConversationId,
) -> Result<Conversation> {
    match convs.get(conversation_id).await? {
        Some(conversation) => Ok(conversation),
        None => Err(AppError::not_found(conv::NOT_FOUND, "会话不存在")
            .with_details("conversation_id", conversation_id.to_string())),
    }
}

/// 会话里**当前活跃**的成员 ID。事件推送用它决定发给谁。
///
/// 只包含没退出的人：已退出的成员不该再收到新消息的推送。他们仍然能**读**
/// 历史，但那要靠客户端主动拉，不是靠推送。
pub async fn active_member_ids(
    convs: &dyn ConversationStore,
    conversation_id: &ConversationId,
) -> Result<Vec<UserId>> {
    let members = convs.list_members(conversation_id, true).await?;
    Ok(members.into_iter().map(|m| m.user_id).collect())
}

/// 取成员关系，不存在就报 `conv.not_member`。
pub async fn require_membership(
    convs: &dyn ConversationStore,
    conversation_id: &ConversationId,
    user_id: &UserId,
) -> Result<Membership> {
    match convs.get_membership(conversation_id, user_id).await? {
        Some(m) => Ok(m),
        None => Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里")),
    }
}

/// 取成员关系并要求它是活跃的（没退出）。
///
/// 用于「标记已读」「发送 typing」这类操作：已退出的成员不该产生新状态。
pub async fn require_active(
    convs: &dyn ConversationStore,
    conversation_id: &ConversationId,
    user_id: &UserId,
) -> Result<Membership> {
    let membership = require_membership(convs, conversation_id, user_id).await?;
    if !membership.is_active() {
        return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
    }
    Ok(membership)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_domain::conversation::{ConversationKind, HistoryVisibility, Visibility};
    use chat_domain::shared::Timestamp;
    use std::collections::HashMap;
    use std::sync::Mutex;

    // 一个极简的内存实现，只为了让这个模块的测试能跑。
    // 真正的内存实现见 `chat-store-memory`（如果以后需要）。
    struct FakeStore {
        conversations: Mutex<HashMap<String, Conversation>>,
        members: Mutex<HashMap<String, Vec<Membership>>>,
    }

    impl FakeStore {
        fn new() -> Self {
            Self {
                conversations: Mutex::new(HashMap::new()),
                members: Mutex::new(HashMap::new()),
            }
        }

        fn add(&self, conv: Conversation, members: Vec<Membership>) {
            self.conversations
                .lock()
                .unwrap()
                .insert(conv.id.to_string(), conv.clone());
            self.members
                .lock()
                .unwrap()
                .insert(conv.id.to_string(), members);
        }
    }

    #[async_trait::async_trait]
    impl ConversationStore for FakeStore {
        async fn get(&self, id: &ConversationId) -> Result<Option<Conversation>> {
            Ok(self.conversations.lock().unwrap().get(id.as_str()).cloned())
        }
        async fn get_by_direct_key(&self, _: &str) -> Result<Option<Conversation>> {
            Ok(None)
        }
        async fn create_with_members(
            &self,
            _: &Conversation,
            _: &Membership,
            _: &[Membership],
        ) -> Result<()> {
            Ok(())
        }
        async fn list_for_user(&self, _: &UserId) -> Result<Vec<Conversation>> {
            Ok(Vec::new())
        }
        async fn get_membership(
            &self,
            conv: &ConversationId,
            user: &UserId,
        ) -> Result<Option<Membership>> {
            Ok(self
                .members
                .lock()
                .unwrap()
                .get(conv.as_str())
                .and_then(|list| list.iter().find(|m| m.user_id == *user).cloned()))
        }
        async fn list_members(
            &self,
            conv: &ConversationId,
            active_only: bool,
        ) -> Result<Vec<Membership>> {
            let all = self
                .members
                .lock()
                .unwrap()
                .get(conv.as_str())
                .cloned()
                .unwrap_or_default();
            Ok(if active_only {
                all.into_iter().filter(|m| m.is_active()).collect()
            } else {
                all
            })
        }
        async fn add_member(&self, _: &Membership) -> Result<()> {
            Ok(())
        }
        async fn mark_left(&self, _: &ConversationId, _: &UserId, _: Timestamp) -> Result<()> {
            Ok(())
        }
        async fn update_role(
            &self,
            _: &ConversationId,
            _: &UserId,
            _: chat_domain::conversation::MemberRole,
        ) -> Result<()> {
            Ok(())
        }
        async fn update_roles(
            &self,
            _: &ConversationId,
            _: &[(UserId, chat_domain::conversation::MemberRole)],
        ) -> Result<()> {
            Ok(())
        }
        async fn dissolve(&self, _: &ConversationId, _: Timestamp) -> Result<()> {
            Ok(())
        }
        async fn update(&self, _: &Conversation) -> Result<()> {
            Ok(())
        }
        async fn update_title(&self, _: &ConversationId, _: &str) -> Result<()> {
            Ok(())
        }
    }

    fn conv(id: &str) -> Conversation {
        Conversation {
            id: ConversationId::new(id),
            kind: ConversationKind::Group,
            title: None,
            created_by: UserId::new("u1"),
            direct_key: None,
            visibility: Visibility::Private,
            history_visibility: HistoryVisibility::Open,
            rich_freeze_after_seconds: 604_800,
            dissolved_at: None,
            created_at: Timestamp(0),
        }
    }

    fn member(uid: &str, left: bool) -> Membership {
        Membership {
            conversation_id: ConversationId::new("c1"),
            user_id: UserId::new(uid),
            role: chat_domain::conversation::MemberRole::Member,
            joined_at: Timestamp(0),
            left_at: if left { Some(Timestamp(1)) } else { None },
        }
    }

    #[tokio::test]
    async fn missing_conversation_is_not_found() {
        let store = FakeStore::new();
        let err = require_conversation(&store, &ConversationId::new("nope"))
            .await
            .unwrap_err();
        assert_eq!(err.code, conv::NOT_FOUND);
    }

    #[tokio::test]
    async fn active_member_ids_excludes_left_members() {
        // 已退出的成员不该再收到推送
        let store = FakeStore::new();
        store.add(conv("c1"), vec![member("u1", false), member("u2", true)]);
        let ids = active_member_ids(&store, &ConversationId::new("c1"))
            .await
            .unwrap();
        assert_eq!(ids, vec![UserId::new("u1")], "只返回活跃成员");
    }

    #[tokio::test]
    async fn require_membership_rejects_outsider() {
        let store = FakeStore::new();
        store.add(conv("c1"), vec![member("u1", false)]);

        assert!(
            require_membership(&store, &ConversationId::new("c1"), &UserId::new("u1"))
                .await
                .is_ok()
        );
        let err = require_membership(&store, &ConversationId::new("c1"), &UserId::new("u9"))
            .await
            .unwrap_err();
        assert_eq!(err.code, conv::NOT_MEMBER);
    }

    #[tokio::test]
    async fn require_active_rejects_left_member() {
        let store = FakeStore::new();
        store.add(conv("c1"), vec![member("u1", true)]);
        let err = require_active(&store, &ConversationId::new("c1"), &UserId::new("u1"))
            .await
            .unwrap_err();
        assert_eq!(err.code, conv::NOT_MEMBER);
    }
}
