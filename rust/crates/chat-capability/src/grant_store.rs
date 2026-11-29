//! 偏好读授权。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::shared::{Timestamp, UserId};

#[async_trait]
pub trait GrantStore: Send + Sync {
    async fn has(&self, user_id: &UserId, agent_id: &UserId) -> Result<bool>;

    /// 这个用户已授权哪些 agent。
    async fn list_agents(&self, user_id: &UserId) -> Result<Vec<UserId>>;

    /// 重复添加是幂等的。
    async fn add(&self, user_id: &UserId, agent_id: &UserId, at: Timestamp) -> Result<()>;

    /// 不存在时静默返回。
    async fn remove(&self, user_id: &UserId, agent_id: &UserId) -> Result<()>;
}
