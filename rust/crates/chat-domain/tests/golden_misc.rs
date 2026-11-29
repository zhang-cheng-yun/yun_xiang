//! Golden test：偏好、在线状态、好友三个模块必须和 Python 参考实现一致。

use chat_domain::friendship::rules::{validate_message, validate_target, MESSAGE_MAX};
use chat_domain::preference::rules::{validate_key, validate_value};
use chat_domain::presence::rules::{advance, is_typing_expired, validate_seq};
use chat_domain::shared::{Timestamp, UserId};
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
struct KeyCase {
    input: String,
    ok: bool,
    #[serde(default)]
    code: Option<String>,
}

#[test]
fn preference_key_matches_python() {
    let cases: Vec<KeyCase> = load("preference_key.json");
    let mut failures = Vec::new();
    for case in &cases {
        let got = validate_key(&case.input).err();
        let expected = if case.ok { None } else { case.code.clone() };
        let matches = match (&got, &expected) {
            (None, None) => true,
            (Some(e), Some(code)) => e.code == code,
            _ => false,
        };
        if !matches {
            failures.push(format!(
                "  key = {:?}\n  expected {:?}, got {:?}",
                case.input,
                expected,
                got.as_ref().map(|e| e.code)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} / {} 不一致：\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn preference_value_matches_python() {
    let cases: Vec<Value> = load("preference_value.json");
    let mut failures = Vec::new();
    for case in &cases {
        let input = &case["input"];
        let ok = case["ok"].as_bool().unwrap_or(false);
        let got = validate_value(input).err();
        let expected = if ok {
            None
        } else {
            case["code"].as_str().map(str::to_string)
        };
        let matches = match (&got, &expected) {
            (None, None) => true,
            (Some(e), Some(code)) => e.code == code,
            _ => false,
        };
        if !matches {
            failures.push(format!(
                "  value = {}\n  expected {:?}, got {:?}",
                // 大字符串不打印全文
                {
                    let s = input.to_string();
                    if s.len() > 80 {
                        format!("{}...(共 {} 字节)", &s[..60], s.len())
                    } else {
                        s
                    }
                },
                expected,
                got.as_ref().map(|e| e.code)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} / {} 不一致：\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn presence_seq_matches_python() {
    let cases: Vec<Value> = load("presence_seq.json");
    for case in &cases {
        let input = case["input"].as_i64().unwrap();
        let ok = case["ok"].as_bool().unwrap();
        let got = validate_seq(input);
        assert_eq!(
            got.is_ok(),
            ok,
            "seq = {input}: expected ok={ok}, got {got:?}"
        );
    }
}

#[derive(Deserialize)]
struct AdvanceCase {
    current: i64,
    incoming: i64,
    expected: i64,
}

#[test]
fn presence_advance_matches_python() {
    let cases: Vec<AdvanceCase> = load("presence_advance.json");
    for case in &cases {
        assert_eq!(
            advance(case.current, case.incoming),
            case.expected,
            "current={} incoming={}",
            case.current,
            case.incoming
        );
    }
}

#[derive(Deserialize)]
struct TypingCase {
    at: i64,
    now: i64,
    expected: bool,
}

#[test]
fn presence_typing_matches_python() {
    let cases: Vec<TypingCase> = load("presence_typing.json");
    for case in &cases {
        assert_eq!(
            is_typing_expired(Timestamp(case.at), Timestamp(case.now)),
            case.expected,
            "at={} now={}",
            case.at,
            case.now
        );
    }
}

#[derive(Deserialize)]
struct TargetCase {
    from: String,
    to: String,
    ok: bool,
    #[serde(default)]
    code: Option<String>,
}

#[test]
fn friendship_target_matches_python() {
    let cases: Vec<TargetCase> = load("friendship_target.json");
    for case in &cases {
        let got = validate_target(&UserId::new(&case.from), &UserId::new(&case.to));
        let expected = if case.ok { None } else { case.code.clone() };
        let matches = match (got.err(), expected) {
            (None, None) => true,
            (Some(e), Some(code)) => e.code == code,
            _ => false,
        };
        assert!(
            matches,
            "from={:?} to={:?}: expected ok={}",
            case.from, case.to, case.ok
        );
    }
}

#[test]
fn friendship_message_matches_python() {
    let cases: Vec<Value> = load("friendship_message.json");
    let mut failures = Vec::new();
    for case in &cases {
        let input = match &case["input"] {
            Value::Null => None,
            Value::String(s) => Some(s.as_str()),
            _ => panic!("意外的 input"),
        };
        let ok = case["ok"].as_bool().unwrap_or(false);
        let got = validate_message(input);
        let expected: Option<Option<String>> = if ok {
            Some(match &case["result"] {
                Value::Null => None,
                Value::String(s) => Some(s.clone()),
                _ => panic!("意外的 result"),
            })
        } else {
            None
        };
        let matches = match (&got, &expected) {
            (Ok(actual), Some(want)) => actual == want,
            (Err(e), None) => e.code == case["code"].as_str().unwrap_or(""),
            _ => false,
        };
        if !matches {
            failures.push(format!(
                "  input = {:?}\n  expected {:?}, got {:?}",
                input.map(|s| if s.chars().count() > 20 {
                    format!("{}...", s.chars().take(20).collect::<String>())
                } else {
                    s.to_string()
                }),
                expected,
                got
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} / {} 不一致：\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn friendship_message_bound_is_100_chars() {
    assert!(validate_message(Some(&"中".repeat(MESSAGE_MAX))).is_ok());
    assert!(validate_message(Some(&"中".repeat(MESSAGE_MAX + 1))).is_err());
}
