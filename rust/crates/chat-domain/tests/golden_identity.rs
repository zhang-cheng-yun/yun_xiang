//! Golden test：身份校验必须和 Python 参考实现逐条一致。
//!
//! 数据由旧 Python 实现（已从仓库移除）一次性导出，结果留在
//! `rust/tests/golden/`。
//!
//! 这几个文件里最值得注意的是**多字节字符**的样本：
//!
//! ```text
//! "密码密码密码密码"  8 个字符 / 24 字节 → 合法
//! "密码密码密码"      7 个字符 / 21 字节 → 非法
//! ```
//!
//! 如果 Rust 实现用 `.len()`（字节数）而不是 `.chars().count()`（字符数），
//! 这两个样本会双双失败。这是最容易犯、也最难靠肉眼发现的错。

use chat_common::errors::AppError;
use chat_domain::identity::rules::{
    normalize_handle, validate_display_name, validate_handle, validate_password,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct NormalizeCase {
    input: String,
    expected: String,
}

#[derive(Deserialize)]
struct ValidateCase {
    input: String,
    ok: bool,
    #[serde(default)]
    code: Option<String>,
}

fn load<T: for<'de> Deserialize<'de>>(name: &str) -> Vec<T> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden")
        .join(name);
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "读不到 {}：{e}\n先跑 python scripts/export_golden.py",
            path.display()
        )
    });
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{} 不是合法 JSON：{e}", path.display()))
}

/// 把校验结果归一化成 `Some(code)` / `None`，便于和 golden 比对。
fn outcome(result: Result<(), AppError>) -> Option<String> {
    result.err().map(|e| e.code.to_string())
}

#[test]
fn normalize_handle_matches_python() {
    let cases: Vec<NormalizeCase> = load("identity_normalize.json");
    assert!(!cases.is_empty());

    let mut failures = Vec::new();
    for case in &cases {
        let got = normalize_handle(&case.input);
        if got != case.expected {
            failures.push(format!(
                "  input    = {:?}\n  expected = {:?}\n  got      = {:?}",
                case.input, case.expected, got
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} / {} 个样本不一致：\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

fn check_validate(file: &str, label: &str, validate: fn(&str) -> Result<(), AppError>) {
    let cases: Vec<ValidateCase> = load(file);
    assert!(!cases.is_empty(), "{file} 是空的");

    let mut failures = Vec::new();
    for case in &cases {
        let got = outcome(validate(&case.input));
        let expected = if case.ok {
            None
        } else {
            Some(case.code.clone().unwrap_or_default())
        };
        if got != expected {
            failures.push(format!(
                "  input    = {:?}\n  expected = {:?}\n  got      = {:?}",
                case.input, expected, got
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{label}：{} / {} 个样本不一致：\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn validate_handle_matches_python() {
    check_validate("identity_handle.json", "validate_handle", validate_handle);
}

#[test]
fn validate_password_matches_python() {
    check_validate(
        "identity_password.json",
        "validate_password",
        validate_password,
    );
}

#[test]
fn validate_display_name_matches_python() {
    check_validate(
        "identity_display_name.json",
        "validate_display_name",
        validate_display_name,
    );
}
