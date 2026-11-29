//! 对象 → JSON 字典。
//!
//! 集中在一处是因为 HTTP 和 WebSocket 必须给出同一种形状，否则客户端要为
//! 两种通道写两套解析。
//!
//! 这里只做「对象 → 字典」，不做业务判断。

use chat_capability::read_store::ReadPosition;
use chat_capability::StoredFile;
use chat_domain::conversation::{Conversation, MemberRole, Membership};
use chat_domain::friendship::{FriendRequest, RequestStatus};
use chat_domain::identity::User;
use chat_domain::interaction::MessageState;
use chat_domain::messaging::{Message, MessageKind, StateScope};
use chat_domain::shared::{RichContent, Timestamp};
use serde_json::{json, Value};

pub fn user_to_json(user: &User) -> Value {
    json!({
        "id": user.id.as_str(),
        "handle": user.handle,
        "display_name": user.display_name,
        "kind": user.kind.as_str(),
        "owner_type": user.owner_type.as_str(),
        "owner_id": user.owner_id.as_ref().map(|id| id.as_str()),
        "avatar_url": user.avatar_url,
        "is_admin": user.is_admin,
        "created_at": user.created_at.as_millis(),
    })
}

pub fn membership_to_json(membership: &Membership) -> Value {
    json!({
        "conversation_id": membership.conversation_id.as_str(),
        "user_id": membership.user_id.as_str(),
        "role": match membership.role {
            MemberRole::Owner => "owner",
            MemberRole::Admin => "admin",
            MemberRole::Member => "member",
        },
        "joined_at": membership.joined_at.as_millis(),
        "left_at": membership.left_at.map(|t| t.as_millis()),
    })
}

pub fn conversation_to_json(conversation: &Conversation) -> Value {
    json!({
        "id": conversation.id.as_str(),
        "kind": match conversation.kind {
            chat_domain::conversation::ConversationKind::Direct => "direct",
            chat_domain::conversation::ConversationKind::Group => "group",
        },
        "title": conversation.title,
        "created_by": conversation.created_by.as_str(),
        "direct_key": conversation.direct_key,
        "visibility": match conversation.visibility {
            chat_domain::conversation::Visibility::Private => "private",
            chat_domain::conversation::Visibility::Public => "public",
        },
        "history_visibility": match conversation.history_visibility {
            chat_domain::conversation::HistoryVisibility::Open => "open",
            chat_domain::conversation::HistoryVisibility::AfterJoin => "after_join",
        },
        "rich_freeze_after_seconds": conversation.rich_freeze_after_seconds,
        "dissolved_at": conversation.dissolved_at.map(|t| t.as_millis()),
        "created_at": conversation.created_at.as_millis(),
    })
}

fn rich_to_json(rich: &RichContent) -> Value {
    json!({
        "html": rich.html,
        "css": rich.css,
        "actions": rich.actions.iter().map(|a| json!({
            "type": a.action_type.as_str(),
            "selector": a.selector,
            "id_attr": a.id_attr,
            "extra": a.extra,
        })).collect::<Vec<_>>(),
    })
}

/// 这条消息的纯文本表示。
///
/// 给「只想读内容」的调用方用（尤其是 AI）。富消息在这里被剥成文本，图片
/// 变成 `[图片]` 占位。要渲染的仍然用 `rich` 字段。
pub fn message_text(message: &Message) -> String {
    match message.kind {
        MessageKind::Text => message.body.clone().unwrap_or_default(),
        MessageKind::Rich => message
            .rich
            .as_ref()
            .map(|r| chat_domain::plain_text_of(&r.html))
            .unwrap_or_default(),
        MessageKind::Image => "[图片]".to_string(),
    }
}

pub fn message_to_json(
    message: &Message,
    state: Option<&Value>,
    image_inline: Option<String>,
) -> Value {
    json!({
        "id": message.id.as_str(),
        "conversation_id": message.conversation_id.as_str(),
        "seq": message.seq,
        "sender_id": message.sender_id.as_str(),
        "kind": match message.kind {
            MessageKind::Text => "text",
            MessageKind::Rich => "rich",
            MessageKind::Image => "image",
        },
        "text": message_text(message),
        "body": message.body,
        "segments": message.segments.iter().map(|s| json!({
            "text": s.text,
            "delay_ms": s.delay_ms,
        })).collect::<Vec<_>>(),
        "rich": message.rich.as_ref().map(rich_to_json),
        "state_scope": match message.state_scope {
            StateScope::Shared => "shared",
            StateScope::PerUser => "per_user",
        },
        "requested_by": message.requested_by.as_ref().map(|id| id.as_str()),
        "file_id": message.file_id,
        "image_url": message.file_id.as_ref().map(|id| format!("/files/{id}")),
        "image_inline": image_inline,
        "origin": message.origin,
        "reply_to": message.reply_to.as_ref().map(|id| id.as_str()),
        "created_at": message.created_at.as_millis(),
        "state": state,
    })
}

pub fn message_state_to_json(state: &MessageState) -> Value {
    json!({
        "message_id": state.message_id.as_str(),
        "scope_key": state.scope_key,
        "data": state.data,
        "updated_at": state.updated_at.as_millis(),
    })
}

pub fn read_position_to_json(position: &ReadPosition) -> Value {
    json!({
        "user_id": position.user_id.as_str(),
        "conversation_id": position.conversation_id.as_str(),
        "last_read_seq": position.last_read_seq,
        "updated_at": position.updated_at.as_millis(),
    })
}

pub fn friend_request_to_json(request: &FriendRequest) -> Value {
    json!({
        "id": request.id,
        "from_user_id": request.from_user_id.as_str(),
        "to_user_id": request.to_user_id.as_str(),
        "message": request.message,
        "status": match request.status {
            RequestStatus::Pending => "pending",
            RequestStatus::Accepted => "accepted",
            RequestStatus::Rejected => "rejected",
            RequestStatus::Withdrawn => "withdrawn",
        },
        "created_at": request.created_at.as_millis(),
        "updated_at": request.updated_at.as_millis(),
    })
}

pub fn stored_file_to_json(file: &StoredFile) -> Value {
    json!({
        "id": file.id,
        "url": format!("/files/{}", file.id),
        "filename": file.filename,
        "content_type": file.content_type,
        "size": file.size,
        "created_at": file.created_at.as_millis(),
    })
}

/// 时间戳 → 毫秒数。给需要直接输出时间的地方用。
pub fn ts(ts: Timestamp) -> i64 {
    ts.as_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_domain::identity::{OwnerType, UserKind};
    use chat_domain::messaging::MessageSegment;
    use chat_domain::shared::{ConversationId, MessageId, UserId};

    fn user() -> User {
        User {
            id: UserId::new("u1"),
            handle: "alice".to_string(),
            display_name: "Alice".to_string(),
            kind: UserKind::Human,
            owner_type: OwnerType::User,
            owner_id: None,
            password_hash: Some("secret".to_string()),
            avatar_url: None,
            is_admin: true,
            created_at: Timestamp(1000),
            deleted_at: None,
        }
    }

    #[test]
    fn user_json_hides_password_hash() {
        let json = user_to_json(&user());
        assert_eq!(json["handle"], "alice");
        assert_eq!(json["is_admin"], true);
        // 密码哈希绝不能出现在响应里
        assert!(json.get("password_hash").is_none());
    }

    #[test]
    fn message_text_handles_three_kinds() {
        let mut message = Message {
            id: MessageId::new("m1"),
            conversation_id: ConversationId::new("c1"),
            seq: 1,
            sender_id: UserId::new("u1"),
            kind: MessageKind::Text,
            body: Some("你好".to_string()),
            segments: vec![MessageSegment {
                text: "你好".to_string(),
                delay_ms: 0,
            }],
            rich: None,
            file_id: None,
            state_scope: StateScope::PerUser,
            requested_by: None,
            origin: "human".to_string(),
            reply_to: None,
            created_at: Timestamp(0),
        };
        assert_eq!(message_text(&message), "你好");

        message.kind = MessageKind::Rich;
        message.body = None;
        message.rich = Some(RichContent {
            html: "<p>a</p><p>b</p>".to_string(),
            css: String::new(),
            actions: Vec::new(),
        });
        assert_eq!(message_text(&message), "a\nb");

        message.kind = MessageKind::Image;
        message.rich = None;
        assert_eq!(message_text(&message), "[图片]");
    }

    #[test]
    fn message_json_has_image_url() {
        let message = Message {
            id: MessageId::new("m1"),
            conversation_id: ConversationId::new("c1"),
            seq: 1,
            sender_id: UserId::new("u1"),
            kind: MessageKind::Image,
            body: None,
            segments: Vec::new(),
            rich: None,
            file_id: Some("f1".to_string()),
            state_scope: StateScope::PerUser,
            requested_by: None,
            origin: "human".to_string(),
            reply_to: None,
            created_at: Timestamp(0),
        };
        let json = message_to_json(&message, None, None);
        assert_eq!(json["image_url"], "/files/f1");
        assert_eq!(json["kind"], "image");
        assert_eq!(json["state_scope"], "per_user");
    }
}
