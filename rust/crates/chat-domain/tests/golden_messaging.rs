//! Golden test：消息规则必须和 Python 参考实现逐条一致。
//!
//! 三个文件分别覆盖：
//!
//! - `messaging_normalize.json`：草稿规整（23 个样本）
//! - `messaging_window.json`：分页参数（6 个样本）
//! - `messaging_freeze.json`：冻结判定（6 个样本）
//!
//! `normalize` 的样本里有一条特别关键：
//!
//! ```text
//! 1000 个汉字 = 1000 字符 / 3000 字节 → 通过（段落上限按字符算）
//! 3 段 × 2000 汉字 = 18000 字节      → 拒绝（整条上限按字节算）
//! ```
//!
//! 同一个函数里两种长度单位，写错任何一个这两条就会有一条失败。

use chat_common::errors::AppError;
use chat_domain::messaging::models::{MessageDraft, MessageSegment};
use chat_domain::messaging::rules::{history_window, is_frozen, normalize_draft};
use chat_domain::shared::{MessageId, RichContent, Timestamp, UserId};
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
struct SegmentJson {
    text: String,
    #[serde(default)]
    delay_ms: i64,
}

#[derive(Deserialize)]
struct DraftJson {
    kind: String,
    body: Option<String>,
    #[serde(default)]
    segments: Vec<SegmentJson>,
    rich: Option<RichContent>,
    file_id: Option<String>,
    #[serde(default)]
    state_scope: Option<String>,
}

impl DraftJson {
    fn to_draft(&self) -> MessageDraft {
        let kind = match self.kind.as_str() {
            "text" => chat_domain::messaging::MessageKind::Text,
            "rich" => chat_domain::messaging::MessageKind::Rich,
            "image" => chat_domain::messaging::MessageKind::Image,
            other => panic!("未知 kind: {other}"),
        };
        let scope = match self.state_scope.as_deref() {
            Some("shared") => chat_domain::messaging::StateScope::Shared,
            _ => chat_domain::messaging::StateScope::PerUser,
        };
        MessageDraft {
            kind,
            body: self.body.clone(),
            segments: self
                .segments
                .iter()
                .map(|s| MessageSegment {
                    text: s.text.clone(),
                    delay_ms: s.delay_ms,
                })
                .collect(),
            rich: self.rich.clone(),
            file_id: self.file_id.clone(),
            state_scope: scope,
            requested_by: None::<UserId>,
            reply_to: None::<MessageId>,
        }
    }
}

#[derive(Deserialize)]
struct NormalizeCase {
    input: DraftJson,
    ok: bool,
    #[serde(default)]
    output: Option<DraftJson>,
    #[serde(default)]
    code: Option<String>,
}

#[test]
fn normalize_draft_matches_python() {
    let cases: Vec<NormalizeCase> = load("messaging_normalize.json");
    assert!(!cases.is_empty());

    let limits = chat_common::Limits::default();
    let mut failures = Vec::new();

    for (index, case) in cases.iter().enumerate() {
        let draft = case.input.to_draft();
        let got = normalize_draft(draft, &limits);

        let detail = match (&got, case.ok) {
            (Ok(actual), true) => {
                let expected = case.output.as_ref().expect("ok=true 但没有 output");
                let mut diffs = Vec::new();
                if actual.body != expected.body {
                    diffs.push(format!(
                        "body: expected {:?}, got {:?}",
                        expected.body, actual.body
                    ));
                }
                if actual.file_id != expected.file_id {
                    diffs.push(format!(
                        "file_id: expected {:?}, got {:?}",
                        expected.file_id, actual.file_id
                    ));
                }
                let got_segments: Vec<_> = actual
                    .segments
                    .iter()
                    .map(|s| (s.text.clone(), s.delay_ms))
                    .collect();
                let want_segments: Vec<_> = expected
                    .segments
                    .iter()
                    .map(|s| (s.text.clone(), s.delay_ms))
                    .collect();
                if got_segments != want_segments {
                    diffs.push(format!(
                        "segments len: expected {}, got {}",
                        want_segments.len(),
                        got_segments.len()
                    ));
                }
                if actual.rich.is_some() != expected.rich.is_some() {
                    diffs.push(format!(
                        "rich presence: expected {}, got {}",
                        expected.rich.is_some(),
                        actual.rich.is_some()
                    ));
                }
                if diffs.is_empty() {
                    None
                } else {
                    Some(diffs.join("; "))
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
            (Ok(_), false) => Some("expected Err, got Ok".to_string()),
            (Err(e), true) => Some(format!("expected Ok, got Err({})", e.code)),
        };

        if let Some(d) = detail {
            failures.push(format!(
                "  case[{index}] kind={} body={:?} segments={} file_id={:?}\n    {}",
                case.input.kind,
                case.input.body,
                case.input.segments.len(),
                case.input.file_id,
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

#[derive(Deserialize)]
struct WindowCase {
    after_seq: i64,
    limit: i64,
    ok: bool,
    #[serde(default)]
    result_after_seq: Option<i64>,
    #[serde(default)]
    result_limit: Option<i64>,
    #[serde(default)]
    code: Option<String>,
}

#[test]
fn history_window_matches_python() {
    let cases: Vec<WindowCase> = load("messaging_window.json");
    let mut failures = Vec::new();

    for case in &cases {
        let got = history_window(case.after_seq, case.limit, 100);
        let ok_match = match (&got, case.ok) {
            (Ok(w), true) => {
                w.after_seq == case.result_after_seq.unwrap_or(-1)
                    && w.limit == case.result_limit.unwrap_or(-1)
            }
            (Err(e), false) => e.code == case.code.clone().unwrap_or_default(),
            _ => false,
        };
        if !ok_match {
            failures.push(format!(
                "  after_seq={} limit={} expected ok={} got {:?}",
                case.after_seq, case.limit, case.ok, got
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

#[derive(Deserialize)]
struct FreezeCase {
    created_at: i64,
    freeze_seconds: u64,
    now: i64,
    expected: bool,
}

#[test]
fn is_frozen_matches_python() {
    let cases: Vec<FreezeCase> = load("messaging_freeze.json");
    let mut failures = Vec::new();

    for case in &cases {
        let got = is_frozen(
            Timestamp(case.created_at),
            case.freeze_seconds,
            Timestamp(case.now),
        );
        if got != case.expected {
            failures.push(format!(
                "  created={} freeze={}s now={} expected={} got={}",
                case.created_at, case.freeze_seconds, case.now, case.expected, got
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

/// 编译期证明：`Err` 分支的类型是 `AppError`，不是别的。
#[allow(dead_code)]
fn _assert_error_type(e: AppError) -> String {
    e.code.to_string()
}
