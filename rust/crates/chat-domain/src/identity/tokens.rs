//! token 的生成、哈希、过期判定。
//!
//! 为什么 token 用 sha256 而不是 argon2
//! ------------------------------------
//! 慢哈希（argon2）的目的是让「猜密码」变贵。但 token 本身是 256 位随机数，
//! 猜中的概率是 2 的 256 次方分之一，不存在暴力猜测的威胁。
//!
//! 而 token 每次请求都要校验一次，所以这里需要的恰恰是「快」。sha256 是纯
//! 计算、无内存开销，适合这个场景。
//!
//! 数据库只存哈希：即使数据库被拖走，攻击者也无法反推出明文 token。

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use sha2::{Digest, Sha256};

use crate::shared::Timestamp;

/// 随机部分的字节数。32 字节 = 256 位。
const TOKEN_BYTES: usize = 32;

/// 生成一个明文 token。只在签发时出现一次。
///
/// 用操作系统的 CSPRNG（`getrandom`），不是伪随机数。
pub fn new_raw_token() -> String {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).expect("操作系统随机数不可用");
    URL_SAFE_NO_PAD.encode(bytes)
}

/// 把明文 token 变成数据库里存的值。
pub fn hash_token(raw: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hex::encode(hasher.finalize())
}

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
    fn raw_token_has_expected_length() {
        // 32 字节的 base64url（无填充）= ceil(32*4/3) = 43 字符
        let token = new_raw_token();
        assert_eq!(token.len(), 43, "实际：{token}");
        assert!(token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    }

    #[test]
    fn raw_tokens_are_unique() {
        let a = new_raw_token();
        let b = new_raw_token();
        assert_ne!(a, b);
    }

    #[test]
    fn hash_is_stable_hex() {
        let a = hash_token("abc");
        assert_eq!(a, hash_token("abc"));
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, hash_token("abd"));
    }

    #[test]
    fn known_hash_value() {
        // sha256("abc") 的已知值，锁定实现没被换掉
        assert_eq!(
            hash_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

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
