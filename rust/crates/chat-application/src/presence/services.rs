//! 在线状态用例：标记已读、广播「正在输入」、查已读位置。

use std::sync::Arc;

use chat_capability::read_store::ReadPosition;
use chat_capability::{Clock, ConversationStore, Event, EventBus, ReadStore};
use chat_common::error_codes::conv;
use chat_common::errors::{AppError, Result};
use chat_domain::conversation::permissions::can_read;
use chat_domain::presence::rules::validate_seq;
use chat_domain::shared::{ConversationId, UserId};

use crate::shared::{active_member_ids, require_active, require_conversation};

pub struct MarkRead {
    convs: Arc<dyn ConversationStore>,
    reads: Arc<dyn ReadStore>,
    clock: Arc<dyn Clock>,
    events: Arc<dyn EventBus>,
}

impl MarkRead {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        reads: Arc<dyn ReadStore>,
        clock: Arc<dyn Clock>,
        events: Arc<dyn EventBus>,
    ) -> Self {
        Self {
            convs,
            reads,
            clock,
            events,
        }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        conversation_id: &ConversationId,
        seq: i64,
    ) -> Result<ReadPosition> {
        let _conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;

        let membership = self.convs.get_membership(conversation_id, actor_id).await?;
        if !can_read(membership.as_ref()) {
            return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
        }

        let position = ReadPosition {
            user_id: actor_id.clone(),
            conversation_id: conversation_id.clone(),
            last_read_seq: validate_seq(seq)?,
            updated_at: self.clock.now(),
        };
        let stored = self.reads.upsert(&position).await?;

        self.events.publish(Event::ReadUpdated {
            conversation_id: conversation_id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), conversation_id).await?,
            user_id: actor_id.clone(),
            last_read_seq: stored.last_read_seq,
        });

        Ok(stored)
    }
}

pub struct SendTyping {
    convs: Arc<dyn ConversationStore>,
    events: Arc<dyn EventBus>,
}

impl SendTyping {
    pub fn new(convs: Arc<dyn ConversationStore>, events: Arc<dyn EventBus>) -> Self {
        Self { convs, events }
    }

    pub async fn execute(&self, actor_id: &UserId, conversation_id: &ConversationId) -> Result<()> {
        let _conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;
        // 必须是活跃成员：已退出的人不该还能让别人看到「正在输入」
        require_active(self.convs.as_ref(), conversation_id, actor_id).await?;

        // 不落库：这只是瞬时提示。
        self.events.publish(Event::TypingStarted {
            conversation_id: conversation_id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), conversation_id).await?,
            user_id: actor_id.clone(),
        });

        Ok(())
    }
}

pub struct GetReadPositions {
    convs: Arc<dyn ConversationStore>,
    reads: Arc<dyn ReadStore>,
}

impl GetReadPositions {
    pub fn new(convs: Arc<dyn ConversationStore>, reads: Arc<dyn ReadStore>) -> Self {
        Self { convs, reads }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        conversation_id: &ConversationId,
    ) -> Result<Vec<ReadPosition>> {
        let _conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;
        let membership = self.convs.get_membership(conversation_id, actor_id).await?;
        if !can_read(membership.as_ref()) {
            return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
        }
        self.reads.list_for_conversation(conversation_id).await
    }
}
