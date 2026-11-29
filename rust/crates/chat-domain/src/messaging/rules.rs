//! 消息规则：分段校验、历史窗口、冻结判定。
//!
//! 这些是纯函数，不碰存储、不碰网络。所有「消息长什么样才算合法」的判断都在
//! 这里，应用层只负责调用。
//!
//! 长度单位有三种，混用会出错，这里标清楚：
//!
//! | 检查项 | 单位 | 对应代码 |
//! |---|---|---|
//! | 每段文字长度 | **字符** | `segment.text.chars().count()` |
//! | 整条消息文字上限 | **字节** | `body.len()` |
//! | 富消息 HTML/CSS 上限 | **字节** | `rich.html.len()` |
//! | 文件 ID 长度 | **字符** | `file_id.chars().count()` |
//!
//! 为什么整条消息按字节而每段按字符：分段限制是给人看的（「一段别太长」），
//! 整条限制是给存储看的（「别把 4KB 的列撑爆」）。两个目的不同，单位就不同。

use chat_common::error_codes::msg;
use chat_common::errors::{AppError, Result};
use chat_common::Limits;

use crate::messaging::models::{MessageDraft, MessageKind, MessageSegment, StateScope};
use crate::shared::Timestamp;

const DEFAULT_PAGE_SIZE: i64 = 50;

/// 分页参数规整后的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryWindow {
    pub after_seq: i64,
    pub limit: i64,
}

/// 校验并规整一份草稿。
///
/// 返回新的 `MessageDraft`：文本消息会补上合并后的 `body`，富消息会清掉
/// 文本字段。调用方拿到的就是可以直接入库的形状。
pub fn normalize_draft(draft: MessageDraft, limits: &Limits) -> Result<MessageDraft> {
    match draft.kind {
        MessageKind::Text => normalize_text(draft, limits),
        MessageKind::Image => normalize_image(draft),
        MessageKind::Rich => normalize_rich(draft, limits),
    }
}

fn normalize_text(draft: MessageDraft, limits: &Limits) -> Result<MessageDraft> {
    let mut segments = draft.segments.clone();

    if segments.is_empty() {
        let body = draft.body.as_deref().unwrap_or("").trim().to_string();
        if body.is_empty() {
            return Err(AppError::validation(
                msg::INVALID_SEGMENTS,
                "消息内容不能为空",
            ));
        }
        segments = vec![MessageSegment {
            text: body,
            delay_ms: 0,
        }];
    }

    if segments.len() > limits.segments_max {
        return Err(AppError::validation(
            msg::INVALID_SEGMENTS,
            format!("分段最多 {} 段", limits.segments_max),
        )
        .with_details("count", segments.len())
        .with_details("max", limits.segments_max));
    }

    for (index, segment) in segments.iter().enumerate() {
        if segment.text.is_empty() {
            return Err(AppError::validation(
                msg::INVALID_SEGMENTS,
                format!("第 {} 段是空的", index + 1),
            ));
        }
        // 字符数，不是字节数
        if segment.text.chars().count() > limits.segment_chars_max {
            return Err(AppError::validation(
                msg::INVALID_SEGMENTS,
                format!(
                    "第 {} 段超过 {} 个字符",
                    index + 1,
                    limits.segment_chars_max
                ),
            )
            .with_details("index", index)
            .with_details("max", limits.segment_chars_max));
        }
        if segment.delay_ms < 0 || segment.delay_ms as u64 > limits.segment_delay_ms_max {
            return Err(AppError::validation(
                msg::INVALID_SEGMENTS,
                format!(
                    "第 {} 段的 delay_ms 必须在 0 到 {} 之间",
                    index + 1,
                    limits.segment_delay_ms_max
                ),
            )
            .with_details("index", index)
            .with_details("value", segment.delay_ms));
        }
    }

    let body: String = segments.iter().map(|s| s.text.as_str()).collect();
    // 字节数，不是字符数
    let size = body.len() as u64;
    if size > limits.text_bytes {
        return Err(AppError::validation(
            msg::TOO_LARGE,
            format!("消息超过 {} 字节", limits.text_bytes),
        )
        .with_details("bytes", size)
        .with_details("max", limits.text_bytes));
    }

    Ok(MessageDraft {
        body: Some(body),
        segments,
        rich: None,
        ..draft
    })
}

/// 图片消息只带一个文件 ID。
///
/// 文件是否存在由应用层校验（领域层不认识 `FileStore`）。这里只保证形状
/// 正确：有 ID、没有文本内容和富消息字段。
fn normalize_image(draft: MessageDraft) -> Result<MessageDraft> {
    let file_id = draft.file_id.as_deref().unwrap_or("").trim().to_string();
    if file_id.is_empty() {
        return Err(AppError::validation(
            msg::INVALID_IMAGE,
            "图片消息缺少文件 ID",
        ));
    }
    // 字符数
    if file_id.chars().count() > 64 {
        return Err(AppError::validation(msg::INVALID_IMAGE, "文件 ID 过长"));
    }
    Ok(MessageDraft {
        body: None,
        segments: Vec::new(),
        rich: None,
        file_id: Some(file_id),
        ..draft
    })
}

fn normalize_rich(draft: MessageDraft, limits: &Limits) -> Result<MessageDraft> {
    let rich = draft
        .rich
        .as_ref()
        .ok_or_else(|| AppError::validation("rich.invalid", "富消息缺少内容"))?;

    // 字节数
    let html_size = rich.html.len() as u64;
    if html_size > limits.rich_html_bytes {
        return Err(AppError::validation(
            msg::TOO_LARGE,
            format!("富消息 HTML 超过 {} 字节", limits.rich_html_bytes),
        )
        .with_details("bytes", html_size)
        .with_details("max", limits.rich_html_bytes));
    }

    let css_size = rich.css.len() as u64;
    if css_size > limits.rich_css_bytes {
        return Err(AppError::validation(
            msg::TOO_LARGE,
            format!("富消息 CSS 超过 {} 字节", limits.rich_css_bytes),
        )
        .with_details("bytes", css_size)
        .with_details("max", limits.rich_css_bytes));
    }

    Ok(MessageDraft {
        body: None,
        segments: Vec::new(),
        state_scope: draft.state_scope,
        ..draft
    })
}

/// 规整分页参数。
///
/// `limit <= 0` 时用默认页大小而不是报错：客户端漏传参数很常见，给个合理的
/// 默认值比 400 更友好。超过上限则截断，防止有人一次拉十万条把服务器拖死。
pub fn history_window(after_seq: i64, limit: i64, max_limit: i64) -> Result<HistoryWindow> {
    if after_seq < 0 {
        return Err(AppError::validation(
            msg::INVALID_SEGMENTS,
            "after_seq 不能是负数",
        ));
    }
    let effective = if limit > 0 { limit } else { DEFAULT_PAGE_SIZE };
    Ok(HistoryWindow {
        after_seq,
        limit: effective.min(max_limit),
    })
}

/// 富消息是否已过交互冻结期。
///
/// 用 `>` 而不是 `>=`：正好等于冻结时长时**还没**冻结。
pub fn is_frozen(created_at: Timestamp, freeze_seconds: u64, now: Timestamp) -> bool {
    now.as_millis() - created_at.as_millis() > (freeze_seconds as i64) * 1000
}

/// 序号的下一个值。
///
/// 单独的纯函数是为了让「序号从 1 开始、严格递增」这条规则可测。真正的原子
/// 分配在存储层的 `next_seq` 里。
pub fn next_seq_value(current: i64) -> i64 {
    current + 1
}

/// 草稿的交互作用域，`None` 时用默认值。
///
/// `normalize_draft` 内部用；单独暴露是因为测试里常常只需要这一条。
pub fn effective_scope(draft: &MessageDraft) -> StateScope {
    draft.state_scope
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::{ActionSpec, ActionType, RichContent};

    fn limits() -> Limits {
        Limits::default()
    }

    fn segments_of(texts: &[&str]) -> Vec<MessageSegment> {
        texts
            .iter()
            .map(|t| MessageSegment {
                text: (*t).to_string(),
                delay_ms: 0,
            })
            .collect()
    }

    #[test]
    fn text_draft_keeps_body() {
        let draft = MessageDraft::text("  hello  ");
        let out = normalize_draft(draft, &limits()).unwrap();
        assert_eq!(out.body.as_deref(), Some("hello"));
        assert_eq!(out.segments.len(), 1);
        assert_eq!(out.segments[0].text, "hello");
        assert_eq!(out.segments[0].delay_ms, 0);
    }

    #[test]
    fn empty_text_is_rejected() {
        for body in ["", "   ", "\n\t"] {
            let draft = MessageDraft::text(body);
            let err = normalize_draft(draft, &limits()).unwrap_err();
            assert_eq!(err.code, msg::INVALID_SEGMENTS, "body = {body:?}");
        }
    }

    #[test]
    fn segments_are_joined_into_body() {
        let draft = MessageDraft {
            segments: segments_of(&["第一句。", "第二句。"]),
            ..MessageDraft::new(MessageKind::Text)
        };
        let out = normalize_draft(draft, &limits()).unwrap();
        assert_eq!(out.body.as_deref(), Some("第一句。第二句。"));
        assert_eq!(out.segments.len(), 2);
    }

    #[test]
    fn empty_segment_is_rejected() {
        let draft = MessageDraft {
            segments: segments_of(&["ok", ""]),
            ..MessageDraft::new(MessageKind::Text)
        };
        let err = normalize_draft(draft, &limits()).unwrap_err();
        assert_eq!(err.code, msg::INVALID_SEGMENTS);
    }

    #[test]
    fn segment_length_counts_chars_not_bytes() {
        let l = limits();

        // 关键样本：1000 个汉字 = **3000 字节**，但只有 **1000 个字符**。
        // 段落上限是 2000 字符，所以应该通过。
        // 如果实现用 `.len()`（字节数），3000 > 2000 会被误判为超长。
        // 同时 3000 字节 < text_bytes(4096)，不会撞上整条消息的上限。
        let draft = MessageDraft {
            segments: segments_of(&[&"中".repeat(1000)]),
            ..MessageDraft::new(MessageKind::Text)
        };
        assert!(
            normalize_draft(draft, &l).is_ok(),
            "1000 个汉字 = 1000 字符 / 3000 字节，不该被判超长"
        );

        // 2001 个 ASCII 字符：字符数确实超了上限
        let draft = MessageDraft {
            segments: segments_of(&[&"a".repeat(l.segment_chars_max + 1)]),
            ..MessageDraft::new(MessageKind::Text)
        };
        assert!(normalize_draft(draft, &l).is_err(), "2001 个字符应该被拒");
    }

    #[test]
    fn too_many_segments_is_rejected() {
        let l = limits();
        let texts: Vec<String> = (0..=l.segments_max).map(|i| format!("s{i}")).collect();
        let refs: Vec<&str> = texts.iter().map(|s| s.as_str()).collect();
        let draft = MessageDraft {
            segments: segments_of(&refs),
            ..MessageDraft::new(MessageKind::Text)
        };
        let err = normalize_draft(draft, &l).unwrap_err();
        assert_eq!(err.code, msg::INVALID_SEGMENTS);
    }

    #[test]
    fn negative_delay_is_rejected() {
        let draft = MessageDraft {
            segments: vec![MessageSegment {
                text: "x".to_string(),
                delay_ms: -1,
            }],
            ..MessageDraft::new(MessageKind::Text)
        };
        assert!(normalize_draft(draft, &limits()).is_err());
    }

    #[test]
    fn total_text_size_counts_bytes() {
        let l = limits();
        // 每段 2000 个汉字 = 6000 字节；3 段 = 18000 字节 > 4096
        let seg = "中".repeat(2000);
        let draft = MessageDraft {
            segments: segments_of(&[&seg, &seg, &seg]),
            ..MessageDraft::new(MessageKind::Text)
        };
        let err = normalize_draft(draft, &l).unwrap_err();
        assert_eq!(err.code, msg::TOO_LARGE);
    }

    #[test]
    fn image_requires_file_id() {
        let draft = MessageDraft::new(MessageKind::Image);
        let err = normalize_draft(draft, &limits()).unwrap_err();
        assert_eq!(err.code, msg::INVALID_IMAGE);
    }

    #[test]
    fn image_clears_text_fields() {
        let draft = MessageDraft {
            file_id: Some("  01M818KV  ".to_string()),
            ..MessageDraft::text("should be cleared")
        };
        let draft = MessageDraft {
            kind: MessageKind::Image,
            ..draft
        };
        let out = normalize_draft(draft, &limits()).unwrap();
        assert_eq!(out.file_id.as_deref(), Some("01M818KV"));
        assert!(out.body.is_none());
        assert!(out.segments.is_empty());
        assert!(out.rich.is_none());
    }

    #[test]
    fn image_rejects_overlong_file_id() {
        let draft = MessageDraft {
            file_id: Some("x".repeat(65)),
            ..MessageDraft::new(MessageKind::Image)
        };
        assert!(normalize_draft(draft, &limits()).is_err());
    }

    #[test]
    fn rich_requires_content() {
        let draft = MessageDraft::new(MessageKind::Rich);
        let err = normalize_draft(draft, &limits()).unwrap_err();
        assert_eq!(err.code, "rich.invalid");
    }

    #[test]
    fn rich_clears_text_fields() {
        let draft = MessageDraft {
            kind: MessageKind::Rich,
            body: Some("ignored".to_string()),
            segments: segments_of(&["ignored"]),
            rich: Some(RichContent {
                html: "<p>hi</p>".to_string(),
                css: String::new(),
                actions: vec![ActionSpec {
                    action_type: ActionType::ButtonClick,
                    selector: "button".to_string(),
                    id_attr: "data-pf-id".to_string(),
                    extra: Default::default(),
                }],
            }),
            ..MessageDraft::new(MessageKind::Rich)
        };
        let out = normalize_draft(draft, &limits()).unwrap();
        assert!(out.body.is_none());
        assert!(out.segments.is_empty());
        assert!(out.rich.is_some());
    }

    #[test]
    fn rich_html_size_counts_bytes() {
        let l = limits();
        let at_limit = RichContent {
            html: "中".repeat((l.rich_html_bytes / 3) as usize),
            css: String::new(),
            actions: Vec::new(),
        };
        let draft = MessageDraft {
            rich: Some(at_limit),
            ..MessageDraft::new(MessageKind::Rich)
        };
        assert!(normalize_draft(draft, &l).is_ok());

        let over = RichContent {
            html: "中".repeat((l.rich_html_bytes / 3) as usize + 1),
            css: String::new(),
            actions: Vec::new(),
        };
        let draft = MessageDraft {
            rich: Some(over),
            ..MessageDraft::new(MessageKind::Rich)
        };
        let err = normalize_draft(draft, &l).unwrap_err();
        assert_eq!(err.code, msg::TOO_LARGE);
    }

    #[test]
    fn history_window_defaults_and_clamps() {
        assert_eq!(history_window(0, 0, 100).unwrap().limit, 50);
        assert_eq!(history_window(0, -5, 100).unwrap().limit, 50);
        assert_eq!(history_window(0, 10, 100).unwrap().limit, 10);
        assert_eq!(history_window(0, 1000, 100).unwrap().limit, 100);
        assert_eq!(history_window(7, 10, 100).unwrap().after_seq, 7);
    }

    #[test]
    fn history_window_rejects_negative_after_seq() {
        assert!(history_window(-1, 10, 100).is_err());
    }

    #[test]
    fn freeze_boundary_is_exclusive() {
        let created = Timestamp(1_000_000);
        // freeze_seconds = 7，即 7000 毫秒
        assert!(!is_frozen(created, 7, Timestamp(1_007_000))); // 正好等于：未冻结
        assert!(is_frozen(created, 7, Timestamp(1_007_001))); // 多 1 毫秒：冻结
        assert!(!is_frozen(created, 7, Timestamp(1_000_000)));
    }

    #[test]
    fn next_seq_starts_from_one() {
        assert_eq!(next_seq_value(0), 1);
        assert_eq!(next_seq_value(41), 42);
    }
}
