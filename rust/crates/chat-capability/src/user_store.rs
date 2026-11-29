//! 用户存取。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::identity::User;
use chat_domain::shared::UserId;

#[async_trait]
pub trait UserStore: Send + Sync {
    async fn get_by_id(&self, user_id: &UserId) -> Result<Option<User>>;

    /// handle 大小写不敏感。实现负责在写入时统一小写。
    async fn get_by_handle(&self, handle: &str) -> Result<Option<User>>;

    /// `user.id` 由调用方生成。handle 重复时返回 `auth.handle_taken`。
    async fn create(&self, user: &User) -> Result<()>;

    async fn update(&self, user: &User) -> Result<()>;

    /// 用户总数。用于判断「是不是第一个用户」（第一个注册者成为管理员）。
    async fn count_all(&self) -> Result<usize>;

    /// 某个用户名下的 agent 数量。用于配额检查。
    async fn count_agents_owned_by(&self, owner_id: &UserId) -> Result<usize>;
}
