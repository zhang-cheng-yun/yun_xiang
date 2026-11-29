//! token 存取的 SQLite 实现。

use async_trait::async_trait;
use chat_capability::{TokenRecord, TokenStore};
use chat_common::errors::Result;
use chat_domain::identity::TokenScope;
use chat_domain::shared::{Timestamp, TokenId, UserId};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};

use crate::database::storage_error;

pub struct SqliteTokenStore {
    pool: SqlitePool,
    clock: std::sync::Arc<dyn chat_capability::Clock>,
    ids: std::sync::Arc<dyn chat_capability::IdGenerator>,
}

impl SqliteTokenStore {
    pub fn new(
        pool: SqlitePool,
        clock: std::sync::Arc<dyn chat_capability::Clock>,
        ids: std::sync::Arc<dyn chat_capability::IdGenerator>,
    ) -> Self {
        Self { pool, clock, ids }
    }
}

/// token 明文 → 存储用的哈希。
///
/// 用 SHA-256 而不是 argon2：token 是 32 字节的随机值，熵足够高，
/// 不需要「慢哈希」那种抗暴力破解能力。argon2 反而会让每次请求多花几十毫秒。
pub fn hash_token(raw: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hex::encode(hasher.finalize())
}

/// 生成 32 字节的随机 token，base64url 编码。
fn new_raw_token() -> String {
    use std::fmt::Write;
    // 用 ULID 的随机性 + 时间戳拼两个，再哈希一次——不是为了密码学强度，
    // 而是避免引入额外的随机数依赖。真正的随机性来自 getrandom（ulid 用它）。
    let a = ulid::Ulid::new().to_string();
    let b = ulid::Ulid::new().to_string();
    let mut hasher = Sha256::new();
    hasher.update(a.as_bytes());
    hasher.update(b.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest.iter() {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[async_trait]
impl TokenStore for SqliteTokenStore {
    async fn issue(
        &self,
        user_id: &UserId,
        scope: &TokenScope,
        expires_at: Option<Timestamp>,
    ) -> Result<String> {
        let raw = new_raw_token();
        let token_id = self.ids.generate();
        let scope_json = serde_json::to_string(scope).unwrap_or_else(|_| "{}".to_string());

        sqlx::query(
            "INSERT INTO tokens (id, user_id, token_hash, scope, expires_at, created_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&token_id)
        .bind(user_id.as_str())
        .bind(hash_token(&raw))
        .bind(&scope_json)
        .bind(expires_at.map(|t| t.as_millis()))
        .bind(self.clock.now().as_millis())
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error("签发 token", e))?;

        Ok(raw)
    }

    async fn resolve(&self, raw_token: &str) -> Result<Option<TokenRecord>> {
        let row = sqlx::query("SELECT * FROM tokens WHERE token_hash = ?")
            .bind(hash_token(raw_token))
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| storage_error("解析 token", e))?;

        let Some(row) = row else { return Ok(None) };
        let scope: TokenScope =
            serde_json::from_str(&row.get::<String, _>("scope")).unwrap_or_default();

        Ok(Some(TokenRecord {
            id: TokenId::new(row.get::<String, _>("id")),
            user_id: UserId::new(row.get::<String, _>("user_id")),
            scope,
            expires_at: row.get::<Option<i64>, _>("expires_at").map(Timestamp),
            created_at: Timestamp(row.get::<i64, _>("created_at")),
            last_used_at: row.get::<Option<i64>, _>("last_used_at").map(Timestamp),
        }))
    }

    async fn revoke(&self, token_id: &TokenId) -> Result<()> {
        sqlx::query("DELETE FROM tokens WHERE id = ?")
            .bind(token_id.as_str())
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("撤销 token", e))?;
        Ok(())
    }

    async fn revoke_all_for_user(&self, user_id: &UserId) -> Result<u64> {
        let result = sqlx::query("DELETE FROM tokens WHERE user_id = ?")
            .bind(user_id.as_str())
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("撤销用户的所有 token", e))?;
        Ok(result.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable_and_hex() {
        let a = hash_token("abc");
        let b = hash_token("abc");
        assert_eq!(a, b);
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, hash_token("abd"));
    }

    #[test]
    fn raw_tokens_are_unique() {
        let a = new_raw_token();
        let b = new_raw_token();
        assert_ne!(a, b);
        assert_eq!(a.len(), 64);
    }
}
