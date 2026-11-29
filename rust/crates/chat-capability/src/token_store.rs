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
}
