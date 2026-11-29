//! 用户存取。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::identity::User;
use chat_domain::shared::{Timestamp, UserId};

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

    /// 列出某个人创建的 agent（**不含已删除的**）。
    ///
    /// 用在 App 的「我的 agent」页面。按创建时间正序，最早创建的排前面。
    async fn list_agents_owned_by(&self, owner_id: &UserId) -> Result<Vec<User>>;

    /// 软删除一个账号：只标记 `deleted_at`，不删行。
    ///
    /// ## 为什么不在这里撤销 token
    ///
    /// 撤销 token 是另一个能力（`TokenStore`），不该由一个存储接口顺带做。
    /// 调用方（应用层的用例）负责两件事：软删除 + 撤销 token。
    ///
    /// 这样分开的好处是「软删除」这个动作本身可以在别的地方复用
    /// （比如管理员冻结账号，但保留 token 以便恢复）。
    async fn soft_delete(&self, user_id: &UserId, at: Timestamp) -> Result<()>;
}
