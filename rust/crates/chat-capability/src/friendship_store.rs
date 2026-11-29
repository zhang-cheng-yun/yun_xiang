//! 好友关系存取。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::friendship::Friendship;
use chat_domain::shared::{Timestamp, UserId};

#[async_trait]
pub trait FriendshipStore: Send + Sync {
    /// 两个方向都查。关系成立时有两行，但这里不假设存储方式。
    async fn are_friends(&self, first: &UserId, second: &UserId) -> Result<bool>;

    async fn list_friends(&self, user_id: &UserId) -> Result<Vec<Friendship>>;

    /// 建立双向关系。
    async fn add(&self, first: &UserId, second: &UserId, at: Timestamp) -> Result<()>;

    /// 删除双向关系。不存在时静默返回。
    async fn remove(&self, first: &UserId, second: &UserId) -> Result<()>;
}
