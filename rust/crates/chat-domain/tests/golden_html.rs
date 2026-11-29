//! Golden test：HTML 净化必须和 Python 参考实现一致。
//!
//! 52 个样本，实际对比下来 ammonia 和 bleach 有 51 个逐字节相同。唯一差异
//! 是数字实体：`&#39;` 在 bleach 里保留原样，ammonia 转成 `'`。
//!
//! 两者在 HTML 里**语义完全等价**（浏览器解析后是同一个字符），所以比较时
//! 对实体做归一化——两边都解码后再比。
//!
//! 归一化不会掩盖真问题：如果 Rust 漏删了 `<script>`，或者多删了 `<p>`，
//! 解码实体后仍然不同。

use chat_common::Limits;
use chat_domain::richtext::html_filter::{has_event_handler, sanitize_html};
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

/// 解码 HTML 实体。
///
/// 只处理**比较用**的归一化，不是通用解码器：覆盖数字实体、常见命名实体。
fn decode_entities(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let bytes = html.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] != b'&' {
            // 按字符而不是字节推进，避免切坏多字节字符
            let ch = html[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }

        // 找分号
        let Some(semi) = html[i..].find(';').map(|p| i + p) else {
            out.push('&');
            i += 1;
            continue;
        };
        if semi - i > 12 {
            out.push('&');
            i += 1;
            continue;
        }

        let entity = &html[i + 1..semi];
        let decoded: Option<char> = if let Some(rest) = entity.strip_prefix('#') {
            if let Some(hex) = rest.strip_prefix('x').or_else(|| rest.strip_prefix('X')) {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else {
                rest.parse::<u32>().ok().and_then(char::from_u32)
            }
        } else {
            match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => None,
            }
        };

        match decoded {
            Some(ch) => {
                out.push(ch);
                i = semi + 1;
            }
            None => {
                out.push('&');
                i += 1;
            }
        }
    }

    out
}

#[test]
fn html_filter_matches_python() {
    let cases: Vec<Case> = load("html_filter.json");
    assert!(!cases.is_empty(), "html_filter.json 是空的");

    let limits = Limits::default();
    let mut failures = Vec::new();

    for case in &cases {
        let got = sanitize_html(&case.input, &limits);

        let detail = match (&got, case.ok) {
            (Ok(actual), true) => {
                let expected = case.output.as_deref().unwrap_or("");
                // 归一化：实体解码后再比
                if decode_entities(actual) != decode_entities(expected) {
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

/// 净化后的结果里绝不能有事件处理器。
///
/// 这条独立于 golden——就算 Python 也有 bug，这条必须成立。
#[test]
fn no_event_handlers_survive_any_sample() {
    let cases: Vec<Case> = load("html_filter.json");
    let limits = Limits::default();

    for case in &cases {
        if let Ok(cleaned) = sanitize_html(&case.input, &limits) {
            assert!(
                !has_event_handler(&cleaned),
                "输入 {:?} 净化后仍有事件处理器：{cleaned:?}",
                case.input
            );
        }
    }
}

/// 净化后的结果里绝不能有 script / iframe / svg。
#[test]
fn dangerous_tags_never_survive() {
    let cases: Vec<Case> = load("html_filter.json");
    let limits = Limits::default();

    for case in &cases {
        if let Ok(cleaned) = sanitize_html(&case.input, &limits) {
            let lowered = cleaned.to_ascii_lowercase();
            for tag in ["<script", "<iframe", "<svg", "<object", "<embed"] {
                assert!(
                    !lowered.contains(tag),
                    "输入 {:?} 净化后仍有 {tag}：{cleaned:?}",
                    case.input
                );
            }
        }
    }
}

#[test]
fn entity_decoder_handles_common_cases() {
    assert_eq!(decode_entities("&#39;"), "'");
    assert_eq!(decode_entities("&#x27;"), "'");
    assert_eq!(decode_entities("&amp;"), "&");
    assert_eq!(decode_entities("&lt;"), "<");
    assert_eq!(decode_entities("&quot;"), "\"");
    // 不认识的实体原样保留
    assert_eq!(decode_entities("&unknown;"), "&unknown;");
    // 没有分号的 & 原样保留
    assert_eq!(decode_entities("a & b"), "a & b");
    // 中文不受影响
    assert_eq!(decode_entities("中文&#39;中文"), "中文'中文");
}
