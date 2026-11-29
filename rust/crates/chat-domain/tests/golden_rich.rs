//! Golden test：密码哈希与动作声明校验。
//!
//! `passwords_argon2id.json` 里的哈希是 **Python 生成的**。Rust 必须能读懂
//! 并用它验证密码——这是「两个实现共享同一个用户库」的前提。如果这一步
//! 不通，迁移时所有用户都要重设密码。
//!
//! `actions_validate.json` 覆盖 27 个样本，包括数量边界（20/21 条）和
//! 选择器长度边界（200/201 字符）。

use chat_domain::identity::passwords::{hash_password, verify_password};
use chat_domain::richtext::action_validator::validate_actions;
use chat_domain::shared::ActionType;
use serde::Deserialize;
use serde_json::Value;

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

#[derive(Deserialize)]
struct PasswordCase {
    password: String,
    hash: String,
    wrong: String,
}

/// Rust 能验证 Python 生成的 argon2id 哈希。
#[test]
fn verifies_python_generated_hashes() {
    let cases: Vec<PasswordCase> = load("passwords_argon2id.json");
    assert!(!cases.is_empty());

    let mut failures = Vec::new();
    for case in &cases {
        if !verify_password(&case.password, &case.hash) {
            failures.push(format!(
                "  正确密码被拒：password={:?} hash={}",
                case.password,
                &case.hash[..40.min(case.hash.len())]
            ));
        }
        if verify_password(&case.wrong, &case.hash) {
            failures.push(format!("  错误密码被接受：password={:?}", case.password));
        }
    }

    assert!(
        failures.is_empty(),
        "{} / {} 个样本失败：\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

/// Rust 生成的哈希格式和 Python 参数一致。
///
/// 不一致意味着两种实现在同样的密码下抗暴力破解能力不同。
#[test]
fn generated_hash_uses_python_parameters() {
    let stored = hash_password("test");
    assert!(
        stored.starts_with("$argon2id$v=19$m=65536,t=3,p=4$"),
        "生成的哈希参数和 Python 不一致：{stored}"
    );
}

/// Rust 生成的哈希，Rust 自己能验证（自洽性）。
#[test]
fn rust_hash_round_trips() {
    for password in ["password123", "密码密码密码密码", "🔒🔒🔒🔒🔒🔒🔒🔒"]
    {
        let stored = hash_password(password);
        assert!(verify_password(password, &stored), "password={password:?}");
        assert!(!verify_password("wrong", &stored));
    }
}

#[derive(Deserialize)]
struct ActionCase {
    input: Value,
    ok: bool,
    #[serde(default)]
    result: Option<Vec<ExpectedSpec>>,
    #[serde(default)]
    code: Option<String>,
}

#[derive(Deserialize)]
struct ExpectedSpec {
    #[serde(rename = "type")]
    action_type: String,
    selector: String,
    id_attr: String,
}

#[test]
fn validate_actions_matches_python() {
    let cases: Vec<ActionCase> = load("actions_validate.json");
    assert!(!cases.is_empty());

    let mut failures = Vec::new();

    for case in &cases {
        // `input` 为 null 时对应 Python 的 None
        let input = if case.input.is_null() {
            None
        } else {
            Some(&case.input)
        };

        let got = validate_actions(input);

        let detail = match (&got, case.ok) {
            (Ok(specs), true) => {
                let expected = case.result.as_ref().expect("ok=true 但没有 result");
                if specs.len() != expected.len() {
                    Some(format!(
                        "条数不符：期望 {} 实际 {}",
                        expected.len(),
                        specs.len()
                    ))
                } else {
                    let mut diffs = Vec::new();
                    for (i, (actual, want)) in specs.iter().zip(expected.iter()).enumerate() {
                        if actual.action_type.as_str() != want.action_type {
                            diffs.push(format!(
                                "[{i}] type 期望 {:?} 实际 {:?}",
                                want.action_type,
                                actual.action_type.as_str()
                            ));
                        }
                        if actual.selector != want.selector {
                            diffs.push(format!(
                                "[{i}] selector 期望 {:?} 实际 {:?}",
                                want.selector, actual.selector
                            ));
                        }
                        if actual.id_attr != want.id_attr {
                            diffs.push(format!(
                                "[{i}] id_attr 期望 {:?} 实际 {:?}",
                                want.id_attr, actual.id_attr
                            ));
                        }
                    }
                    if diffs.is_empty() {
                        None
                    } else {
                        Some(diffs.join("; "))
                    }
                }
            }
            (Err(e), false) => {
                let expected = case.code.clone().unwrap_or_default();
                if e.code != expected {
                    Some(format!("期望 Err({expected})，实际 Err({})", e.code))
                } else {
                    None
                }
            }
            (Ok(specs), false) => Some(format!("期望 Err，实际 Ok({} 条)", specs.len())),
            (Err(e), true) => Some(format!("期望 Ok，实际 Err({})", e.code)),
        };

        if let Some(d) = detail {
            let shown = {
                let s = case.input.to_string();
                if s.len() > 70 {
                    format!("{}...", &s[..60])
                } else {
                    s
                }
            };
            failures.push(format!("  input = {shown}\n    {d}"));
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

/// 编译期检查：五种动作类型都能从字符串解析出来。
#[test]
fn all_action_types_are_reachable() {
    for raw in [
        ("toggle_item", ActionType::ToggleItem),
        ("button_click", ActionType::ButtonClick),
        ("form_submit", ActionType::FormSubmit),
        ("text_input", ActionType::TextInput),
        ("select_option", ActionType::SelectOption),
    ] {
        let input = serde_json::json!([{"type": raw.0, "selector": "b"}]);
        let specs = validate_actions(Some(&input)).unwrap();
        assert_eq!(specs[0].action_type, raw.1, "type={}", raw.0);
    }
}
