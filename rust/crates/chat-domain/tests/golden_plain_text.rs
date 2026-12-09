//! Golden test：Rust 版的输出必须和 Python 参考实现逐字节一致。
//!
//! 数据由旧 Python 实现（已从仓库移除）一次性导出，结果留在
//! `rust/tests/golden/`。当时以它为准：不一致时是 Rust 错了——除非有
//! 明确理由改协议。
//!
//! 为什么用外部 JSON 而不是把期望值写死在代码里
//! --------------------------------------------
//! 写死的话，改实现时容易忘记同步改 Rust 的期望值。用同一份文件
//! 之后，重新生成就能让 Rust 测试自动跟上。

use chat_domain::plain_text_of;
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    input: String,
    expected: String,
}

fn golden_path(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden")
        .join(name)
}

#[test]
fn plain_text_matches_python_reference() {
    let path = golden_path("plain_text.json");
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "读不到 {}：{e}\n先跑 python scripts/export_golden.py",
            path.display()
        )
    });

    let cases: Vec<Case> = serde_json::from_str(&raw).expect("golden 文件不是合法 JSON");
    assert!(!cases.is_empty(), "golden 文件是空的");

    let mut failures = Vec::new();
    for case in &cases {
        let got = plain_text_of(&case.input);
        if got != case.expected {
            failures.push(format!(
                "  input    = {:?}\n  expected = {:?}\n  got      = {:?}",
                case.input, case.expected, got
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
