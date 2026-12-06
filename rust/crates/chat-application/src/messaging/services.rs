//! 消息相关的用例。
//!
//! `SendMessage` 是整条链路里最讲究顺序的一个：先查权限，再校验内容，
//! 再分配序号，再落库，最后发事件。顺序不能乱：
//!
//! - 权限在分配序号之前：否则没权限的人也能消耗序号。
//! - 落库在发事件之前：订阅者收到事件时应该能立刻读到这条消息。

use std::sync::Arc;

use chat_capability::{
    Clock, ConversationHideStore, ConversationStore, Event, EventBus, FileStore, IdGenerator,
    MessageStore, StateStore,
};
use chat_common::error_codes::{conv, msg};
use chat_common::errors::{AppError, Result};
use chat_common::Limits;
use chat_domain::conversation::permissions::{can_read, can_send};
use chat_domain::conversation::HistoryVisibility;
use chat_domain::interaction::rules::scope_key_for;
use chat_domain::messaging::rules::{history_window, normalize_draft};
use chat_domain::messaging::{Message, MessageDraft, MessageKind};
use chat_domain::shared::{ConversationId, MessageId, UserId};
use serde_json::Value;

use crate::shared::{active_member_ids, require_conversation};

/// 消息 + 当前用户视角下的交互状态。
///
/// 为什么带状态一起返回：富消息渲染时需要知道「我勾了哪些」。如果让前端
/// 逐条查状态，一页 200 条就是 200 次请求。
#[derive(Debug, Clone)]
pub struct MessageView {
    pub message: Message,
    pub state: Option<Value>,
}

pub struct SendMessage {
    convs: Arc<dyn ConversationStore>,
    msgs: Arc<dyn MessageStore>,
    files: Arc<dyn FileStore>,
    ids: Arc<dyn IdGenerator>,
    clock: Arc<dyn Clock>,
    events: Arc<dyn EventBus>,
    limits: Limits,
}

impl SendMessage {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        msgs: Arc<dyn MessageStore>,
        files: Arc<dyn FileStore>,
        ids: Arc<dyn IdGenerator>,
        clock: Arc<dyn Clock>,
        events: Arc<dyn EventBus>,
        limits: Limits,
    ) -> Self {
        Self {
            convs,
            msgs,
            files,
            ids,
            clock,
            events,
            limits,
        }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        conversation_id: &ConversationId,
        draft: MessageDraft,
        message_id: Option<MessageId>,
    ) -> Result<Message> {
        let conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;
        let membership = self.convs.get_membership(conversation_id, actor_id).await?;
        if !can_send(membership.as_ref(), &conversation) {
            return Err(AppError::forbidden(
                conv::CANNOT_SEND,
                "你不能在这个会话里发消息",
            ));
        }

        let checked = normalize_draft(draft, &self.limits)?;

        if checked.kind == MessageKind::Image {
            // 文件必须先存在，否则会存下一条永远打不开的图片消息。
            // 这里查的是元数据，不读文件内容。
            let file_id = checked.file_id.clone().unwrap_or_default();
            if self.files.metadata(&file_id).await?.is_none() {
                return Err(AppError::not_found(
                    msg::IMAGE_NOT_FOUND,
                    "图片不存在，请重新上传",
                ));
            }
        }

        let mut message = Message {
            id: message_id.unwrap_or_else(|| MessageId::new(self.ids.generate())),
            conversation_id: conversation_id.clone(),
            // 真实 seq 由存储层在写库的同一个事务里分配（见 append_next）。
            // 先分配再写库的话，写库失败会留下一个永久空洞。
            seq: 0,
            sender_id: actor_id.clone(),
            kind: checked.kind,
            body: checked.body,
            segments: checked.segments,
            rich: checked.rich,
            file_id: checked.file_id,
            state_scope: checked.state_scope,
            requested_by: checked.requested_by,
            origin: "local".to_string(),
            reply_to: checked.reply_to,
            created_at: self.clock.now(),
        };
        self.msgs.append_next(&mut message).await?;

        self.events.publish(Event::MessageCreated {
            conversation_id: conversation_id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), conversation_id).await?,
            message: message.clone(),
        });

        Ok(message)
    }
}

pub struct ListHistory {
    convs: Arc<dyn ConversationStore>,
    msgs: Arc<dyn MessageStore>,
    states: Arc<dyn StateStore>,
    hides: Arc<dyn ConversationHideStore>,
    limits: Limits,
}

impl ListHistory {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        msgs: Arc<dyn MessageStore>,
        states: Arc<dyn StateStore>,
        hides: Arc<dyn ConversationHideStore>,
        limits: Limits,
    ) -> Self {
        Self {
            convs,
            msgs,
            states,
            hides,
            limits,
        }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        conversation_id: &ConversationId,
        after_seq: i64,
        before_seq: Option<i64>,
        limit: i64,
    ) -> Result<Vec<MessageView>> {
        let conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;
        let membership = self.convs.get_membership(conversation_id, actor_id).await?;
        if !can_read(membership.as_ref()) {
            return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
        }

        // before_seq 也要挡负数——否则 seq < -1 什么都查不到，
        // 用户看到的是「消息全没了」而不是一个参数错误。
        if let Some(before) = before_seq {
            if before < 0 {
                return Err(AppError::validation(
                    msg::INVALID_SEGMENTS,
                    "before_seq 不能是负数",
                ));
            }
        }

        let window = history_window(after_seq, limit, self.limits.messages_per_page_max as i64)?;

        // `after_join` 的会话里，新成员看不到入群前的消息
        let since_ts = if conversation.history_visibility == HistoryVisibility::AfterJoin {
            membership.as_ref().map(|m| m.joined_at)
        } else {
            None
        };

        // 已退出的成员：只能看退群前的消息。
        //
        // 这是「退群保留只读历史」的边界。没有这个上限，任何人退群（或被踢）
        // 之后仍然能一直拉到群里的新消息，等于留了一个无法撤销的只读后门。
        let until_ts = match membership.as_ref() {
            Some(m) if !m.is_active() => m.left_at,
            _ => None,
        };

        // 这个用户对这个会话的隐藏状态。一次查询拿全，够两个条件用。
        let hide = self.hides.get(actor_id, conversation_id).await?;

        // 会话被整个「删除」了 → 历史也藏起来。
        //
        // 正常情况下用户删了会话就不会再点进来。但旧版本的客户端、
        // 或者 notify 推送点进来时还带着会话 id，所以这里也要挡。
        if hide.as_ref().map(|h| h.hidden_entirely).unwrap_or(false) {
            return Ok(Vec::new());
        }

        // 「删除聊天记录」后，更早的消息对这个人不可见。
        //
        // 无论 after_seq 还是 before_seq 模式都要带上这个下限——否则用户
        // 删完记录，往上一翻又全回来了。
        let hidden_before = hide.as_ref().map(|h| h.hidden_before_seq).unwrap_or(0);

        let messages = self
            .msgs
            .list_history(
                conversation_id,
                window.after_seq,
                before_seq,
                hidden_before,
                window.limit,
                since_ts,
                until_ts,
            )
            .await?;

        let mut views = Vec::with_capacity(messages.len());
        for message in messages {
            views.push(self.view(message, actor_id).await?);
        }
        Ok(views)
    }

    async fn view(&self, message: Message, actor_id: &UserId) -> Result<MessageView> {
        if message.rich.is_none() {
            return Ok(MessageView {
                message,
                state: None,
            });
        }

        let scope_key = scope_key_for(message.state_scope.as_str(), actor_id);
        let stored = self.states.get(&message.id, &scope_key).await?;
        Ok(MessageView {
            message,
            state: stored.map(|s| s.data),
        })
    }
}

pub struct GetMessage {
    convs: Arc<dyn ConversationStore>,
    msgs: Arc<dyn MessageStore>,
    states: Arc<dyn StateStore>,
}

impl GetMessage {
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

    pub async fn execute(&self, actor_id: &UserId, message_id: &MessageId) -> Result<MessageView> {
        let message = match self.msgs.get(message_id).await? {
            Some(m) => m,
            None => return Err(AppError::not_found(msg::NOT_FOUND, "消息不存在")),
        };

        let membership = self
            .convs
            .get_membership(&message.conversation_id, actor_id)
            .await?;
        if !can_read(membership.as_ref()) {
            return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
        }

        // 单条消息也要受同样的边界：已退出的人只能读退群前的那部分。
        // 否则他只要记住一个消息 id，就能绕过历史接口一直读新的。
        if let Some(m) = membership.as_ref() {
            if !m.is_active() {
                if let Some(left_at) = m.left_at {
                    if message.created_at > left_at {
                        return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
                    }
                }
            }
        }

        if message.rich.is_none() {
            return Ok(MessageView {
                message,
                state: None,
            });
        }

        let scope_key = scope_key_for(message.state_scope.as_str(), actor_id);
        let stored = self.states.get(message_id, &scope_key).await?;
        Ok(MessageView {
            message,
            state: stored.map(|s| s.data),
        })
    }
}
