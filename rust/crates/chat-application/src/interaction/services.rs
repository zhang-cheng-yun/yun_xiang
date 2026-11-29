//! 交互用例。
//!
//! 一个用例 `DispatchAction` 覆盖了「设置消息状态」和「分发动作」两件事：
//! 客户端提交的永远是「一个动作」，而不是「一份完整状态」。用完整状态覆盖
//! 会让并发点击互相覆盖，用动作则每次都是在旧状态上叠加。

use std::sync::Arc;

use chat_capability::{Clock, ConversationStore, Event, EventBus, MessageStore, StateStore};
use chat_common::error_codes::{conv, msg, rich};
use chat_common::errors::{AppError, Result};
use chat_domain::conversation::permissions::can_send;
use chat_domain::interaction::rules::{apply_action, scope_key_for};
use chat_domain::interaction::{ActionEvent, ActionRequest, ActionResult, MessageState};
use chat_domain::messaging::rules::is_frozen;
use chat_domain::messaging::MessageKind;
use chat_domain::shared::{MessageId, UserId};

use crate::shared::{active_member_ids, require_conversation};

pub struct DispatchAction {
    convs: Arc<dyn ConversationStore>,
    msgs: Arc<dyn MessageStore>,
    states: Arc<dyn StateStore>,
    events: Arc<dyn EventBus>,
    clock: Arc<dyn Clock>,
}

impl DispatchAction {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        msgs: Arc<dyn MessageStore>,
        states: Arc<dyn StateStore>,
        events: Arc<dyn EventBus>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            convs,
            msgs,
            states,
            events,
            clock,
        }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        message_id: &MessageId,
        action: ActionRequest,
    ) -> Result<ActionResult> {
        let message = match self.msgs.get(message_id).await? {
            Some(m) => m,
            None => return Err(AppError::not_found(msg::NOT_FOUND, "消息不存在")),
        };

        if message.kind != MessageKind::Rich {
            return Err(AppError::validation(
                rich::INVALID_ACTION,
                "这条消息不是富消息",
            ));
        }

        let conversation =
            require_conversation(self.convs.as_ref(), &message.conversation_id).await?;
        let membership = self
            .convs
            .get_membership(&message.conversation_id, actor_id)
            .await?;

        // 用 can_send 而不是 can_read：已退出的人能看历史，但不应该还能勾选
        // 别人消息里的清单。
        if !can_send(membership.as_ref(), &conversation) {
            return Err(AppError::forbidden(
                conv::CANNOT_SEND,
                "你不能操作这个富消息",
            ));
        }

        let now = self.clock.now();
        if is_frozen(
            message.created_at,
            conversation.rich_freeze_after_seconds,
            now,
        ) {
            return Err(
                AppError::conflict(rich::FROZEN, "这条富消息已过交互期限，只能查看")
                    .with_details("freeze_seconds", conversation.rich_freeze_after_seconds),
            );
        }

        let scope_key = scope_key_for(message.state_scope.as_str(), actor_id);
        let current = self.states.get(message_id, &scope_key).await?;

        let updated = apply_action(
            message_id,
            &scope_key,
            current.as_ref().map(|s| &s.data),
            &action,
            actor_id,
            now,
        )?;
        self.states.set(&updated).await?;

        let event = ActionEvent {
            message_id: message_id.clone(),
            conversation_id: message.conversation_id.clone(),
            action_type: action.action_type.clone(),
            actor_id: actor_id.clone(),
            payload: action.payload.clone(),
            state: updated.data.clone(),
            at: now,
        };
        self.events.publish(Event::ActionFired {
            conversation_id: message.conversation_id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), &message.conversation_id).await?,
            action: event.clone(),
        });

        Ok(ActionResult {
            state: updated,
            event,
        })
    }
}

pub struct GetMessageState {
    convs: Arc<dyn ConversationStore>,
    msgs: Arc<dyn MessageStore>,
    states: Arc<dyn StateStore>,
}

impl GetMessageState {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        msgs: Arc<dyn MessageStore>,
        states: Arc<dyn StateStore>,
    ) -> Self {
        Self {
            convs,
            msgs,
            states,
        }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        message_id: &MessageId,
    ) -> Result<Option<MessageState>> {
        let message = match self.msgs.get(message_id).await? {
            Some(m) => m,
            None => return Err(AppError::not_found(msg::NOT_FOUND, "消息不存在")),
        };

        let membership = self
            .convs
            .get_membership(&message.conversation_id, actor_id)
            .await?;
        if membership.is_none() {
            return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
        }

        let scope_key = scope_key_for(message.state_scope.as_str(), actor_id);
        self.states.get(message_id, &scope_key).await
    }
}
