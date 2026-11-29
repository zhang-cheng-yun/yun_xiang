//! Golden test：CSS 过滤必须和 Python 参考实现一致。
//!
//! 43 个样本覆盖：多声明、at-rule、注释、危险属性、字符串里的分隔符、
//! 数值格式、`!important`、畸形输入。
//!
//! ## 和 HTML 那边的区别
//!
//! HTML 的序列化交给 ammonia，实测 51/52 逐字节相同。CSS 这边是**自己的
//! 拆分器**，所以差异更可控——但也有一处需要归一化：CSS 字符串的引号。
//!
//! ```text
//! 输入：input[type='text'] { ... }
//! Python（tinycss2.serialize）：input[type="text"] { ... }
//! Rust（保留原始文本）：        input[type='text'] { ... }
//! ```
//!
//! 两者在 CSS 里等价（浏览器解析后是同一个选择器），所以比较时把单引号
//! 归一成双引号。归一化不会掩盖真问题：如果 Rust 漏删了 `position: fixed`，
//! 归一化后仍然不同。

use chat_common::Limits;
use chat_domain::richtext::css_filter::{filter_css, is_forbidden_value, parse_stylesheet};
use serde::Deserialize;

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
    input: String,
    ok: bool,
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    code: Option<String>,
}

/// 把 CSS 字符串里的单引号归一成双引号。
///
/// 只处理简单的、不含转义的情况——测试样本里没有复杂转义，这个归一化够用。
fn normalize_quotes(css: &str) -> String {
    css.replace('\'', "\"")
}

#[test]
fn css_filter_matches_python() {
    let cases: Vec<Case> = load("css_filter.json");
    assert!(!cases.is_empty(), "css_filter.json 是空的");

    let limits = Limits::default();
    let mut failures = Vec::new();

    for case in &cases {
        let got = filter_css(&case.input, &limits);

        let detail = match (&got, case.ok) {
            (Ok(actual), true) => {
                let expected = case.output.as_deref().unwrap_or("");
                if normalize_quotes(actual) != normalize_quotes(expected) {
                    Some(format!(
                        "  expected = {expected:?}\n  actual   = {actual:?}"
                    ))
                } else {
                    None
                }
            }
            (Err(e), false) => {
                let expected = case.code.clone().unwrap_or_default();
                if e.code != expected {
                    Some(format!("  expected Err({expected})，实际 Err({})", e.code))
                } else {
                    None
                }
            }
            (Ok(actual), false) => Some(format!("  expected Err，实际 Ok({actual:?})")),
            (Err(e), true) => Some(format!("  expected Ok，实际 Err({})", e.code)),
        };

        if let Some(d) = detail {
            failures.push(format!("  input = {:?}\n{d}", case.input));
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

/// 危险声明绝不能出现在输出里。
///
/// 这条独立于 golden——就算 Python 也有 bug，这条必须成立。
#[test]
fn dangerous_declarations_never_survive() {
    let cases: Vec<Case> = load("css_filter.json");
    let limits = Limits::default();

    for case in &cases {
        if let Ok(cleaned) = filter_css(&case.input, &limits) {
            let lowered = cleaned.to_ascii_lowercase();
            for pattern in [
                "position: fixed",
                "position: sticky",
                "@import",
                "@media",
                "@font-face",
                "expression(",
                "-moz-binding",
                "behavior:",
            ] {
                assert!(
                    !lowered.contains(pattern),
                    "输入 {:?} 过滤后仍有 {pattern:?}：{cleaned:?}",
                    case.input
                );
            }
            // 外部 url 不能出现
            if lowered.contains("url(") {
                assert!(
                    lowered.contains("data:"),
                    "输入 {:?} 过滤后仍有外部 url：{cleaned:?}",
                    case.input
                );
            }
            // z-index 不能超过上限
            for part in lowered.split("z-index:").skip(1) {
                let num: String = part
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '-')
                    .collect();
                if let Ok(n) = num.parse::<i64>() {
                    assert!(
                        n <= 10,
                        "输入 {:?} 过滤后 z-index={n}：{cleaned:?}",
                        case.input
                    );
                }
            }
        }
    }
}

#[test]
fn parser_keeps_raw_text() {
    // 自己的拆分器要保留原始文本，不做颜色规范化
    let rules = parse_stylesheet(".a { color: blue; background: url(x); }");
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].selector, ".a");
    assert_eq!(rules[0].declarations[0].name, "color");
    assert_eq!(rules[0].declarations[0].value, "blue");
    assert_eq!(rules[0].declarations[1].value, "url(x)");
}

#[test]
fn parser_handles_braces_in_strings() {
    let rules = parse_stylesheet(r#".a { content: "}"; color: red; }"#);
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].declarations.len(), 2);
}

#[test]
fn forbidden_value_patterns_are_detected() {
    for value in [
        "expression(alert(1))",
        "javascript:alert(1)",
        "url(http://x)",
        "url(x)",
    ] {
        assert!(is_forbidden_value(value), "should be forbidden: {value}");
    }
    for value in ["url(data:image/png;base64,AAA)", "red", "#fff"] {
        assert!(!is_forbidden_value(value), "should be allowed: {value}");
    }
}
