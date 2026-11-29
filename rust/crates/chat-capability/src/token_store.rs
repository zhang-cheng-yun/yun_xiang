//! token 存取。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::identity::TokenScope;
use chat_domain::shared::{Timestamp, TokenId, UserId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenRecord {
    pub id: TokenId,
    pub user_id: UserId,
    pub scope: TokenScope,
    pub expires_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub last_used_at: Option<Timestamp>,
}

#[async_trait]
pub trait TokenStore: Send + Sync {
    /// 签发一个 token，返回明文。
    ///
    /// 存储里只放哈希。数据库泄漏时，攻击者拿到的是哈希，不能直接当
    /// token 用——不过因为是随机 32 字节，哈希也几乎不可逆推。
    async fn issue(
        &self,
        user_id: &UserId,
        scope: &TokenScope,
        expires_at: Option<Timestamp>,
    ) -> Result<String>;

    /// 把明文 token 解析成记录。
    async fn resolve(&self, raw_token: &str) -> Result<Option<TokenRecord>>;

    /// 撤销单个 token。
    async fn revoke(&self, token_id: &TokenId) -> Result<()>;

    /// 撤销某个用户的**全部** token，返回撤销的条数。
    ///
    /// ## 用在哪
    ///
    /// 两个场景：
    ///
    /// 1. **重置 agent 的 token**：agent 的 token 丢了（换机器、误删配置文件），
    ///    由 owner 触发重置。旧 token 必须立刻失效，否则「重置」就没有意义——
    ///    丢失的旧 token 还能继续用。
    ///
    /// 2. **退出登录所有设备**：（暂未使用）用户怀疑 token 泄露时一键踢掉所有会话。
    ///
    /// ## 为什么不是「撤销一个再签发一个」
    ///
    /// 因为一个用户可能有多个有效 token（比如 agent 在多台机器上跑，
    /// 或者人类在多台设备登录）。只撤销「他记得的那个」会留下其他隐患。
    ///
    /// 重置的语义应该是「让所有旧的都不能用」，所以撤销全部。
    async fn revoke_all_for_user(&self, user_id: &UserId) -> Result<u64>;
}
