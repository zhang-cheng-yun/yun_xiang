//! 好友申请存取。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::friendship::{FriendRequest, RequestStatus};
use chat_domain::shared::{Timestamp, UserId};

#[async_trait]
pub trait FriendRequestStore: Send + Sync {
    async fn get(&self, request_id: &str) -> Result<Option<FriendRequest>>;

    /// 查「from 发给 to」那条记录，不管状态。
    async fn find_between(
        &self,
        from_user_id: &UserId,
        to_user_id: &UserId,
    ) -> Result<Option<FriendRequest>>;

    /// 我收到的、还在 pending 的申请。
    async fn list_incoming(&self, user_id: &UserId) -> Result<Vec<FriendRequest>>;

    /// 我发出的、还在 pending 的申请。
    async fn list_outgoing(&self, user_id: &UserId) -> Result<Vec<FriendRequest>>;

    /// 新建或重置一条申请为 pending，返回存下来的记录。
    ///
    /// 「重置」是为了支持「上次被拒了，这次重新申请」——表上有
    /// `UNIQUE (from_user_id, to_user_id)`，不能插第二行。
    async fn upsert(
        &self,
        request_id: &str,
        from_user_id: &UserId,
        to_user_id: &UserId,
        message: Option<&str>,
        at: Timestamp,
    ) -> Result<FriendRequest>;

    async fn set_status(
        &self,
        request_id: &str,
        status: RequestStatus,
        at: Timestamp,
    ) -> Result<FriendRequest>;
}
