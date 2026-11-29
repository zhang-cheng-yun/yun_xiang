//! Golden test：交互动作应用必须和 Python 参考实现逐条一致。
//!
//! 23 个样本覆盖五种动作类型 + 未知类型 + 各种畸形 payload。
//!
//! 其中三条是回归样本，对应一次真实修复：
//!
//! ```text
//! selected: [1, 2]   → 现在报错（之前会转成 ["1", "2"]）
//! selected: [null]   → 现在报错（之前会转成 ["None"]）
//! value: 1           → 报错（toggle 要真 bool，数字 1 不算）
//! ```
//!
//! 前两条修复前会把垃圾数据写进状态并显示在界面上。

use chat_domain::interaction::models::ActionRequest;
use chat_domain::interaction::rules::{apply_action, scope_key_for};
use chat_domain::shared::{MessageId, Timestamp, UserId};
use serde::Deserialize;
use serde_json::{Map, Value};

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
struct Case {
    action_type: String,
    payload: Map<String, Value>,
    current: Option<Value>,
    ok: bool,
    #[serde(default)]
    values: Option<Value>,
    #[serde(default)]
    code: Option<String>,
}

#[test]
fn apply_action_matches_python() {
    let cases: Vec<Case> = load("interaction_apply.json");
    assert!(!cases.is_empty());

    let mut failures = Vec::new();

    for case in &cases {
        let result = apply_action(
            &MessageId::new("m1"),
            "u1",
            case.current.as_ref(),
            &ActionRequest::new(&case.action_type, case.payload.clone()),
            &UserId::new("u1"),
            Timestamp(1000),
        );

        let detail = match (&result, case.ok) {
            (Ok(state), true) => {
                let got = Value::Object(state.values());
                let expected = case.values.clone().unwrap_or(Value::Object(Map::new()));
                if got != expected {
                    Some(format!("expected values {expected}, got {got}"))
                } else {
                    None
                }
            }
            (Err(e), false) => {
                let expected = case.code.clone().unwrap_or_default();
                if e.code != expected {
                    Some(format!("expected Err({expected}), got Err({})", e.code))
                } else {
                    None
                }
            }
            (Ok(state), false) => Some(format!(
                "expected Err, got Ok with values {}",
                Value::Object(state.values())
            )),
            (Err(e), true) => Some(format!("expected Ok, got Err({})", e.code)),
        };

        if let Some(d) = detail {
            failures.push(format!(
                "  action_type = {:?}\n  payload     = {}\n  current     = {}\n  {}",
                case.action_type,
                Value::Object(case.payload.clone()),
                case.current
                    .as_ref()
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "null".to_string()),
                d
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

#[test]
fn scope_key_rule_is_shared_else_user() {
    let actor = UserId::new("u1");
    assert_eq!(scope_key_for("shared", &actor), "shared");
    assert_eq!(scope_key_for("per_user", &actor), "u1");
    // 任何非 "shared" 的字符串都落到用户 ID
    assert_eq!(scope_key_for("anything", &actor), "u1");
}
