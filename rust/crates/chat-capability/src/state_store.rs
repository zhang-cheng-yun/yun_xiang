//! 富消息交互状态存取。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::interaction::MessageState;
use chat_domain::shared::MessageId;

#[async_trait]
pub trait StateStore: Send + Sync {
    async fn get(&self, message_id: &MessageId, scope_key: &str) -> Result<Option<MessageState>>;

    /// 存在则覆盖，不存在则插入。
    async fn set(&self, state: &MessageState) -> Result<()>;
}
