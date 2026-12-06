//! 事件 → 推送给客户端的 JSON。
//!
//! 客户端按 `type` 分支处理。形状和 Python 版必须一致——`ai_smoke.py`
//! 会同时跑两个实现，字段名对不上会立刻失败。

use chat_capability::Event;
use serde_json::{json, Value};

use crate::serializers::{message_to_json, user_to_json};

/// 事件 → JSON。
///
/// `inline_image` 用来决定图片消息要不要内联成 base64。实时推送是单条
/// 消息，内联不会让流量爆炸，所以推送时传 `Some(...)`；历史接口不传。
pub fn event_to_payload(event: &Event, inline_image: Option<String>) -> Option<Value> {
    match event {
        Event::MessageCreated {
            conversation_id,
            message,
            ..
        } => Some(json!({
            "type": "message.created",
            "conversation_id": conversation_id.as_str(),
            "message": message_to_json(message, None, inline_image),
        })),

        Event::ConversationRenamed {
            conversation_id,
            title,
            ..
        } => Some(json!({
            "type": "conversation.renamed",
            "conversation_id": conversation_id.as_str(),
            "title": title,
        })),

        Event::MessageStateChanged {
            conversation_id,
            message_id,
            scope_key,
            state,
            ..
        } => Some(json!({
            "type": "message.state_changed",
            "conversation_id": conversation_id.as_str(),
            "message_id": message_id.as_str(),
            "scope_key": scope_key,
            "state": state,
        })),

        Event::ActionFired {
            conversation_id,
            action,
            ..
        } => {
            let mut payload = json!({
                "type": "action",
                "conversation_id": conversation_id.as_str(),
                "message_id": action.message_id.as_str(),
                "action_type": action.action_type.as_str(),
                // 这次动作要不要引起 AI 回复。
                //
                // "reply"  — 用户在等结果（form_submit / button_click）
                // "silent" — 只是中间状态（勾选、打字、切 Tab）
                //
                // 不给这个字段时 AI 往往「收到就回」，用户每勾一个复选框
                // 就收到一条消息。详见 agent-guide.md。
                "reply_hint": action.reply_hint(),
                "actor_id": action.actor_id.as_str(),
                "payload": action.payload,
            });

            // 只有 `shared` 状态可以广播出去。
            //
            // `per_user` 是操作者私有的那份（比如「我勾了哪些待办」），而这个
            // 事件是发给会话里所有人的；把 state 一起推出去等于告诉整个群
            // 他勾了什么。操作者自己要的更新由 `message.state_changed` 带回去。
            if action.scope_key == "shared" {
                payload["state"] = action.state.clone();
            }

            Some(payload)
        }

        Event::MemberJoined {
            conversation_id,
            user_id,
            ..
        } => Some(json!({
            "type": "member.joined",
            "conversation_id": conversation_id.as_str(),
            "user_id": user_id.as_str(),
        })),

        Event::MemberLeft {
            conversation_id,
            user_id,
            ..
        } => Some(json!({
            "type": "member.left",
            "conversation_id": conversation_id.as_str(),
            "user_id": user_id.as_str(),
        })),

        Event::ConversationDissolved {
            conversation_id, ..
        } => Some(json!({
            "type": "conversation.dissolved",
            "conversation_id": conversation_id.as_str(),
        })),

        Event::MemberRoleChanged {
            conversation_id,
            user_id,
            role,
            ..
        } => Some(json!({
            "type": "member.role_changed",
            "conversation_id": conversation_id.as_str(),
            "user_id": user_id.as_str(),
            "role": role,
        })),

        Event::TypingStarted {
            conversation_id,
            user_id,
            ..
        } => Some(json!({
            "type": "typing",
            "conversation_id": conversation_id.as_str(),
            "user_id": user_id.as_str(),
        })),

        Event::ReadUpdated {
            conversation_id,
            user_id,
            last_read_seq,
            ..
        } => Some(json!({
            "type": "read.updated",
            "conversation_id": conversation_id.as_str(),
            "user_id": user_id.as_str(),
            "last_read_seq": last_read_seq,
        })),

        // 好友事件
        Event::FriendRequestReceived {
            request, sender, ..
        } => Some(json!({
            "type": "friend.request_received",
            "request": {
                "id": request.id,
                "from_user_id": request.from_user_id.as_str(),
                "to_user_id": request.to_user_id.as_str(),
                "message": request.message,
                "status": request.status.as_str(),
                "created_at": request.created_at.as_millis(),
                "other": user_to_json(sender),
            },
        })),

        Event::FriendRequestAccepted {
            request_id, friend, ..
        } => Some(json!({
            "type": "friend.request_accepted",
            "request_id": request_id,
            "friend": user_to_json(friend),
        })),

        Event::FriendRequestRejected { request_id, .. } => Some(json!({
            "type": "friend.request_rejected",
            "request_id": request_id,
        })),

        Event::FriendRemoved { user_id, .. } => Some(json!({
            "type": "friend.removed",
            "user_id": user_id.as_str(),
        })),
    }
}

/// 事件应该推给谁。
///
/// 会话事件推给 `member_ids`，好友事件推给 `recipient_ids`。分成两个
/// 方法而不是一个，是因为这两类事件的字段名不同，混起来容易写错。
pub fn recipients(event: &Event) -> &[chat_domain::shared::UserId] {
    match event {
        Event::MessageCreated { member_ids, .. }
        | Event::MessageStateChanged { member_ids, .. }
        | Event::ActionFired { member_ids, .. }
        | Event::MemberJoined { member_ids, .. }
        | Event::MemberLeft { member_ids, .. }
        | Event::ConversationDissolved { member_ids, .. }
        | Event::ConversationRenamed { member_ids, .. }
        | Event::MemberRoleChanged { member_ids, .. }
        | Event::TypingStarted { member_ids, .. }
        | Event::ReadUpdated { member_ids, .. } => member_ids,
        Event::FriendRequestReceived { recipient_ids, .. }
        | Event::FriendRequestAccepted { recipient_ids, .. }
        | Event::FriendRequestRejected { recipient_ids, .. }
        | Event::FriendRemoved { recipient_ids, .. } => recipient_ids,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_domain::messaging::{Message, MessageKind, MessageSegment, StateScope};
    use chat_domain::shared::{ConversationId, MessageId, Timestamp, UserId};

    fn text_message() -> Message {
        Message {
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
            created_at: Timestamp(1000),
        }
    }

    #[test]
    fn message_created_payload() {
        let event = Event::MessageCreated {
            conversation_id: ConversationId::new("c1"),
            member_ids: vec![UserId::new("u1")],
            message: text_message(),
        };
        let payload = event_to_payload(&event, None).unwrap();
        assert_eq!(payload["type"], "message.created");
        assert_eq!(payload["conversation_id"], "c1");
        assert_eq!(payload["message"]["text"], "你好");
        assert_eq!(payload["message"]["seq"], 1);
    }

    #[test]
    fn typing_payload() {
        let event = Event::TypingStarted {
            conversation_id: ConversationId::new("c1"),
            member_ids: vec![UserId::new("u1"), UserId::new("u2")],
            user_id: UserId::new("u1"),
        };
        let payload = event_to_payload(&event, None).unwrap();
        assert_eq!(payload["type"], "typing");
        assert_eq!(payload["user_id"], "u1");
    }

    #[test]
    fn read_updated_payload() {
        let event = Event::ReadUpdated {
            conversation_id: ConversationId::new("c1"),
            member_ids: vec![],
            user_id: UserId::new("u1"),
            last_read_seq: 7,
        };
        let payload = event_to_payload(&event, None).unwrap();
        assert_eq!(payload["type"], "read.updated");
        assert_eq!(payload["last_read_seq"], 7);
    }

    #[test]
    fn recipients_uses_right_field() {        let conv_event = Event::TypingStarted {
            conversation_id: ConversationId::new("c1"),
            member_ids: vec![UserId::new("u1")],
            user_id: UserId::new("u1"),
        };
        assert_eq!(recipients(&conv_event), &[UserId::new("u1")]);

        let friend_event = Event::FriendRemoved {
            recipient_ids: vec![UserId::new("u2")],
            user_id: UserId::new("u1"),
        };
        assert_eq!(recipients(&friend_event), &[UserId::new("u2")]);
    }

    fn action_event(scope_key: &str) -> Event {
        Event::ActionFired {
            conversation_id: ConversationId::new("c1"),
            member_ids: vec![UserId::new("u1"), UserId::new("u2")],
            action: chat_domain::interaction::ActionEvent {
                message_id: MessageId::new("m1"),
                conversation_id: ConversationId::new("c1"),
                action_type: "toggle_item".to_string(),
                actor_id: UserId::new("u1"),
                payload: serde_json::Map::new(),
                state: serde_json::json!({ "values": { "t1": true } }),
                scope_key: scope_key.to_string(),
                at: Timestamp(1000),
            },
        }
    }

    /// `per_user` 状态是操作者私有的：动作事件里不能带 `state`，
    /// 否则整个群都会收到他勾了什么。
    #[test]
    fn action_payload_hides_per_user_state() {
        let payload = event_to_payload(&action_event("u1"), None).unwrap();
        assert_eq!(payload["type"], "action");
        assert!(payload.get("state").is_none(), "per_user 不该带 state");

        // shared 是大家共用的一份，可以带
        let payload = event_to_payload(&action_event("shared"), None).unwrap();
        assert_eq!(payload["state"]["values"]["t1"], true);
    }
}
