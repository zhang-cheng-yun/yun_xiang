//! token 的过期判定。
//!
//! ## 这个模块现在只剩一件事
//!
//! 早先这里还有一份「生成明文 token + sha256 哈希」的实现
//! （`new_raw_token` / `hash_token`），但实际签发走的是 `chat-store-sqlite`
//! 里那份（双 ULID 拼接后 sha256）。两套实现并存，读者会以为可以换，实际
//! 换不了——两边生成的 token 形状都不一样（43 字符 base64url vs 64 位 hex）。
//!
//! 2026-12 把这里的死实现删了：生产引用为 0，而且 `chat-domain` 为它背了
//! `getrandom` / `base64` / `sha2` / `hex` 四个依赖。哈希和随机数的说明
//! 现在只留在真正实现它的地方：`chat-store-sqlite/src/token_store.rs`。
//!
//! ## 为什么过期判定留在这里
//!
//! 它是纯逻辑（比较两个时间戳），不碰随机数、不碰哈希，存储层和接入层都要用，
//! 放领域层最合适。

use crate::shared::Timestamp;

/// 过期判定。`None` 表示永不过期。
///
/// 注意是 `<=` 不是 `<`：正好到期时算已过期。
pub fn is_expired(expires_at: Option<Timestamp>, now: Timestamp) -> bool {
    match expires_at {
        Some(at) => at.as_millis() <= now.as_millis(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_is_inclusive() {
        let at = Timestamp(1000);
        assert!(!is_expired(None, Timestamp(999_999)));
        assert!(!is_expired(Some(at), Timestamp(999)));
        // 正好到期 → 已过期
        assert!(is_expired(Some(at), Timestamp(1000)));
        assert!(is_expired(Some(at), Timestamp(1001)));
    }
}
