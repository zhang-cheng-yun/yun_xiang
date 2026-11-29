//! 用户名、密码、显示名的校验。
//!
//! 长度一律按 **Unicode 字符数**算，不是字节数。这一条很容易写错：
//!
//! ```text
//! 密码 "密码密码密码密码"
//!   Python len() = 8   → 合法（刚好 8 个字符）
//!   Rust .len()  = 24  → 用它判断就错了
//!   Rust .chars().count() = 8  → 正确
//! ```
//!
//! golden 样本里专门放了多字节字符，就是为了抓到这类错误。

use std::sync::OnceLock;

use chat_common::error_codes::auth;
use chat_common::errors::{AppError, Result};
use regex::Regex;

const PASSWORD_MIN: usize = 8;
const PASSWORD_MAX: usize = 128;
const DISPLAY_NAME_MAX: usize = 64;

/// 3 到 32 个字符；只能小写字母、数字、下划线、连字符；不能以符号开头。
///
/// 不允许点号，是为了避免和将来「带域名的 ID」（比如 user@server）混淆。
const HANDLE_PATTERN: &str = r"^[a-z0-9][a-z0-9_-]{2,31}$";

/// 保留名。否则会出现 "@everyone" 这种和群发语义冲突的账号。
const RESERVED_HANDLES: &[&str] = &[
    "admin",
    "administrator",
    "system",
    "root",
    "chatsrv",
    "everyone",
    "here",
];

fn handle_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(HANDLE_PATTERN).expect("HANDLE_PATTERN 正则有误"))
}

/// 统一成小写并去掉首尾空白，同时去掉前导 `@`。
///
/// 界面上用户名一律显示成 `@test`，用户在登录框里照着写 `@test` 是很自然
/// 的事，不该因此登录失败。存储里永远是不带 `@` 的 `test`，`@` 只是
/// 「引用某人」的书写形式。
///
/// `"@@test"` 也会变成 `"test"`——前导 `@` 全部去掉，和 Python 的
/// `lstrip("@")` 一致。
pub fn normalize_handle(raw: &str) -> String {
    raw.trim().trim_start_matches('@').to_lowercase()
}

pub fn validate_handle(handle: &str) -> Result<()> {
    // Python 的 `$` 会匹配「字符串末尾或末尾换行之前」，Rust 的 `$` 只匹配
    // 字符串末尾。为了两边行为一致，这里先剥掉一个末尾换行再匹配。
    //
    // 只剥一个：`"test\n\n"` 剥完是 `"test\n"`，正则不通过，和 Python 一致。
    let core = handle.strip_suffix('\n').unwrap_or(handle);

    if !handle_regex().is_match(core) {
        return Err(AppError::validation(
            auth::INVALID_HANDLE,
            "用户名必须是 3-32 个字符，只能包含小写字母、数字、下划线和连字符，\
             且不能以下划线或连字符开头",
        )
        .with_details("handle", handle.to_string()));
    }

    // 保留名检查用 strip 之后的值。正则容忍末尾换行，所以 "admin\n" 能过
    // 形状校验，但绝不能绕过保留名——否则会注册出 @admin，而保留名存在的
    // 意义就是防止这种账号。
    if RESERVED_HANDLES.contains(&handle.trim()) {
        return Err(
            AppError::validation(auth::INVALID_HANDLE, "这个用户名是保留名")
                .with_details("handle", handle.to_string()),
        );
    }

    Ok(())
}

pub fn validate_password(password: &str) -> Result<()> {
    // 按字符数算，不是字节数
    let len = password.chars().count();
    if len < PASSWORD_MIN {
        return Err(AppError::validation(
            auth::INVALID_PASSWORD,
            format!("密码至少 {PASSWORD_MIN} 个字符"),
        )
        .with_details("min", PASSWORD_MIN));
    }
    if len > PASSWORD_MAX {
        // 上限存在的理由不是安全，是防止有人拿超长字符串消耗哈希 CPU
        return Err(AppError::validation(
            auth::INVALID_PASSWORD,
            format!("密码最长 {PASSWORD_MAX} 个字符"),
        )
        .with_details("max", PASSWORD_MAX));
    }
    Ok(())
}

pub fn validate_display_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        return Err(AppError::validation(
            auth::INVALID_DISPLAY_NAME,
            "显示名不能为空",
        ));
    }
    // 注意：长度按原串算，不按 trim 后的算。Python 版是
    // `len(name) > MAX`，所以 " " + 64 个字符会被拒。
    if name.chars().count() > DISPLAY_NAME_MAX {
        return Err(AppError::validation(
            auth::INVALID_DISPLAY_NAME,
            format!("显示名最长 {DISPLAY_NAME_MAX} 个字符"),
        )
        .with_details("max", DISPLAY_NAME_MAX));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_common::errors::ErrorKind;

    #[test]
    fn normalize_strips_leading_at_and_lowercases() {
        assert_eq!(normalize_handle("@Test"), "test");
        assert_eq!(normalize_handle("@@test"), "test");
        assert_eq!(normalize_handle("  @TEST  "), "test");
        assert_eq!(normalize_handle("TEST_USER"), "test_user");
        assert_eq!(normalize_handle("@"), "");
    }

    #[test]
    fn valid_handles_pass() {
        for h in ["abc", "test", "test_1", "test-1", "test123", "123"] {
            assert!(validate_handle(h).is_ok(), "should pass: {h}");
        }
    }

    #[test]
    fn invalid_handles_are_rejected() {
        for h in [
            "ab",
            "a",
            "_test",
            "-test",
            "test.dot",
            "Test",
            "中文名",
            "test user",
        ] {
            let err = validate_handle(h).expect_err(h);
            assert_eq!(err.kind, ErrorKind::Validation);
            assert_eq!(err.code, auth::INVALID_HANDLE);
        }
    }

    #[test]
    fn handle_length_bounds_are_32_and_3() {
        assert!(validate_handle(&"a".repeat(32)).is_ok());
        assert!(validate_handle(&"a".repeat(33)).is_err());
        assert!(validate_handle(&"a".repeat(3)).is_ok());
        assert!(validate_handle(&"a".repeat(2)).is_err());
    }

    #[test]
    fn reserved_names_are_rejected() {
        for h in RESERVED_HANDLES {
            assert!(validate_handle(h).is_err(), "should reject: {h}");
        }
    }

    #[test]
    fn reserved_name_cannot_be_bypassed_with_trailing_newline() {
        // 回归测试：修复前 "admin\n" 能通过（正则的 $ 容忍末尾换行，
        // 而保留名检查用的是原始字符串）。
        for h in ["admin\n", "system\n", "root\n", "everyone\n"] {
            let err = validate_handle(h).expect_err(h);
            assert_eq!(err.code, auth::INVALID_HANDLE);
        }
    }

    #[test]
    fn password_length_counts_chars_not_bytes() {
        // 8 个汉字 = 24 字节，但只有 8 个字符，应该通过
        assert!(validate_password("密码密码密码密码").is_ok());
        // 7 个汉字 = 21 字节，7 个字符，应该拒绝
        assert!(validate_password("密码密码密码").is_err());
        // 8 个 emoji（每个 4 字节）
        assert!(validate_password("🔒🔒🔒🔒🔒🔒🔒🔒").is_ok());
    }

    #[test]
    fn password_bounds_are_8_and_128() {
        assert!(validate_password("password").is_ok()); // 8
        assert!(validate_password("passwor").is_err()); // 7
        assert!(validate_password("").is_err());
        assert!(validate_password(&"a".repeat(128)).is_ok());
        assert!(validate_password(&"a".repeat(129)).is_err());
    }

    #[test]
    fn display_name_length_counts_chars_not_bytes() {
        assert!(validate_display_name("张三").is_ok());
        assert!(validate_display_name(&"中".repeat(64)).is_ok());
        assert!(validate_display_name(&"中".repeat(65)).is_err());
    }

    #[test]
    fn display_name_rejects_blank() {
        assert!(validate_display_name("").is_err());
        assert!(validate_display_name("   ").is_err());
    }

    #[test]
    fn display_name_length_includes_leading_space() {
        // Python 用的是 len(name)，不是 len(name.strip())，
        // 所以 " " + 64 个字符 = 65 会被拒
        let name = format!(" {}", "a".repeat(64));
        assert!(validate_display_name(&name).is_err());
    }
}
