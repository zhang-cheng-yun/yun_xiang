//! Golden test：图片校验必须和 Python 参考实现逐条一致。
//!
//! 数据由旧 Python 实现（已从仓库移除）一次性导出，结果留在
//! `rust/tests/golden/`。文件头用十六进制字符串
//! 表示，所以样本文件本身是可读的。
//!
//! 这里最值得注意的两条：
//!
//! 1. **大小上限是闭区间**：正好等于 `attachment_bytes` 要通过，
//!    多一个字节才拒绝（`>` 而不是 `>=`）。
//! 2. **类型和内容必须匹配**：`image/png` 的文件头如果不是 PNG 魔数，
//!    无论 Content-Type 写得多正确都拒绝。这是防存储型 XSS 的关键。

use chat_common::errors::AppError;
use chat_common::Limits;
use chat_domain::attachment::rules::validate_image;
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    filename: String,
    content_type: String,
    head_hex: String,
    size: u64,
    ok: bool,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    result: Option<String>,
}

fn from_hex(s: &str) -> Vec<u8> {
    assert!(s.len() % 2 == 0, "hex 长度必须是偶数：{s:?}");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or_else(|_| panic!("坏 hex：{s:?}")))
        .collect()
}

#[test]
fn validate_image_matches_python() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden/attachment.json");
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "读不到 {}：{e}\n先跑 python scripts/export_golden.py",
            path.display()
        )
    });
    let cases: Vec<Case> = serde_json::from_str(&raw).expect("attachment.json 不是合法 JSON");
    assert!(!cases.is_empty(), "attachment.json 是空的");

    let limits = Limits::default();
    let mut failures = Vec::new();

    for case in &cases {
        let head = from_hex(&case.head_hex);
        let got: Result<String, AppError> = validate_image(
            &case.filename,
            &case.content_type,
            &head,
            case.size,
            &limits,
        );

        // 把实际结果归一化成「成功时的类型」或「失败时的 code」
        let mismatch = match (&got, case.ok) {
            (Ok(actual), true) => {
                let expected = case.result.clone().unwrap_or_default();
                if *actual != expected {
                    Some(format!("expected Ok({expected:?}), got Ok({actual:?})"))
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
            (Ok(actual), false) => Some(format!("expected Err, got Ok({actual:?})")),
            (Err(e), true) => Some(format!("expected Ok, got Err({})", e.code)),
        };

        if let Some(detail) = mismatch {
            failures.push(format!(
                "  content_type = {:?}\n  size         = {}\n  head_hex     = {:?}\n  {}",
                case.content_type, case.size, case.head_hex, detail
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "{} / {} 个样本和 Python 不一致：\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}
