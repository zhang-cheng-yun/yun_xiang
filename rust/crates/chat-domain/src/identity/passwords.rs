//! 密码哈希。
//!
//! 用 argon2id。参数是 time_cost=3、memory_cost=64 MiB、parallelism=4，
//! 一次哈希几十毫秒。这个「慢」是安全属性，不是性能问题：
//!
//! 密码的熵很低（很多人用生日、单词），攻击者拿到哈希后可以拿字典逐个试。
//! 每算一次哈希都要几十毫秒、64 MB 内存，字典攻击的成本就被放大到不可行。
//! 如果换成 sha256（每秒几亿次），字典攻击几秒钟就能跑完。
//!
//! 为什么参数要显式写
//! ------------------
//! `argon2::Argon2::default()` 的默认值是 19 MiB / parallelism=1，比 Python
//! 版（64 MiB / parallelism=4）弱。默认值不同意味着同一份代码在两种实现下
//! 抗暴力破解能力不同——这种差异不该由「哪个库的默认值」决定。
//!
//! 验证时参数从哈希串里读，所以就算以后调参数，老哈希仍然能验证。

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};

/// 内存开销，单位 KiB。65536 KiB = 64 MiB。
const MEMORY_COST_KIB: u32 = 65_536;
const TIME_COST: u32 = 3;
const PARALLELISM: u32 = 4;
const OUTPUT_LEN: usize = 32;

fn hasher() -> Argon2<'static> {
    let params = Params::new(MEMORY_COST_KIB, TIME_COST, PARALLELISM, Some(OUTPUT_LEN))
        .expect("argon2 参数常量有误");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// 把明文密码转成可存储的哈希串。
///
/// 返回的字符串里已经包含算法参数和盐，所以同一个密码每次结果不同，
/// 不需要额外存盐。
pub fn hash_password(raw: &str) -> String {
    let salt = SaltString::generate(&mut OsRng);
    hasher()
        .hash_password(raw.as_bytes(), &salt)
        .expect("argon2 哈希失败：参数合法、盐已生成，不该走到这里")
        .to_string()
}

/// 校验密码。
///
/// 任何异常都当成「不匹配」返回 false，不向上抛。原因是：
///
/// - 哈希串损坏或者来自别的算法时，不该让登录接口 500；
/// - 攻击者通过「报错类型」可以推断出这个账号是否存在。
pub fn verify_password(raw: &str, stored: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(stored) else {
        return false;
    };
    Argon2::default()
        .verify_password(raw.as_bytes(), &parsed)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let stored = hash_password("password123");
        assert!(verify_password("password123", &stored));
    }

    #[test]
    fn wrong_password_fails() {
        let stored = hash_password("password123");
        assert!(!verify_password("password124", &stored));
        assert!(!verify_password("", &stored));
    }

    #[test]
    fn each_hash_is_unique() {
        // 盐不同，所以同一密码两次结果不同
        let a = hash_password("same");
        let b = hash_password("same");
        assert_ne!(a, b);
        assert!(verify_password("same", &a));
        assert!(verify_password("same", &b));
    }

    #[test]
    fn malformed_stored_hash_returns_false() {
        for bad in ["", "not-a-hash", "$argon2id$broken", "plain-text"] {
            assert!(!verify_password("x", bad), "bad stored: {bad:?}");
        }
    }

    #[test]
    fn hash_format_matches_python_parameters() {
        // Python: PasswordHasher() 默认 time_cost=3, memory_cost=65536,
        // parallelism=4, hash_len=32
        let stored = hash_password("x");
        assert!(
            stored.starts_with("$argon2id$v=19$m=65536,t=3,p=4$"),
            "实际: {stored}"
        );
    }

    #[test]
    fn unsupported_algorithm_is_rejected_not_panicking() {
        // argon2i 的哈希串用 argon2id 验证器应该失败，而不是 panic
        let argon2i_hash = "$argon2i$v=19$m=65536,t=3,p=4$c29tZXNhbHQ$";
        assert!(!verify_password("x", argon2i_hash));
    }
}
