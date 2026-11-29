//! 已读位置存取。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::shared::{ConversationId, Timestamp, UserId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadPosition {
    pub user_id: UserId,
    pub conversation_id: ConversationId,
    pub last_read_seq: i64,
    pub updated_at: Timestamp,
}

#[async_trait]
pub trait ReadStore: Send + Sync {
    async fn get(
        &self,
        user_id: &UserId,
        conversation_id: &ConversationId,
    ) -> Result<Option<ReadPosition>>;

    /// 只前进不后退，返回**实际存储**的值。
    ///
    /// 返回存储值而不是入参，是因为调用方需要知道「我这次上报有没有推进
    /// 已读」——如果两个人同时上报，后到的旧值会被忽略，返回的是较大的那个。
    async fn upsert(&self, position: &ReadPosition) -> Result<ReadPosition>;

    /// 会话内所有人的已读位置。群聊显示「N 人已读」要用。
    async fn list_for_conversation(
        &self,
        conversation_id: &ConversationId,
    ) -> Result<Vec<ReadPosition>>;
}
