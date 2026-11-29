//! 把原始输入组装成净化后的 `RichContent`。
//!
//! 这是富消息唯一的入口。应用层只调这个函数，不直接调三个过滤器——
//! 否则将来加一条新规则（比如禁止某种新标签）很容易只改到其中两条路径。

use chat_common::errors::Result;
use chat_common::Limits;
use serde_json::Value;

use crate::richtext::action_validator::validate_actions;
use crate::richtext::css_filter::filter_css;
use crate::richtext::html_filter::sanitize_html;
use crate::shared::RichContent;

/// 净化并组装一条富消息。
///
/// 三步全部成功才返回；任何一步失败都返回对应错误码：
///
/// - `rich.invalid`：HTML 为空 / 超长 / 净化后无内容，或 CSS 超长
/// - `rich.invalid_action`：动作声明不合法
pub fn build_rich_content(
    html: &str,
    css: Option<&str>,
    actions: Option<&Value>,
    limits: &Limits,
) -> Result<RichContent> {
    Ok(RichContent {
        html: sanitize_html(html, limits)?,
        css: filter_css(css.unwrap_or(""), limits)?,
        actions: validate_actions(actions)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn limits() -> Limits {
        Limits::default()
    }

    #[test]
    fn builds_all_three_parts() {
        let content = build_rich_content(
            r#"<div class="card"><p>hi</p></div>"#,
            Some(".card { padding: 8px; }"),
            Some(&json!([{"type": "button_click", "selector": "button"}])),
            &limits(),
        )
        .unwrap();

        assert!(content.html.contains("<div"));
        assert_eq!(content.css, ".card { padding: 8px; }");
        assert_eq!(content.actions.len(), 1);
    }

    #[test]
    fn css_defaults_to_empty() {
        let content = build_rich_content("<p>x</p>", None, None, &limits()).unwrap();
        assert_eq!(content.css, "");
        assert!(content.actions.is_empty());
    }

    #[test]
    fn html_failure_propagates() {
        let err =
            build_rich_content("<script>alert(1)</script>", None, None, &limits()).unwrap_err();
        assert_eq!(err.code, "rich.invalid");
    }

    #[test]
    fn action_failure_propagates() {
        let err = build_rich_content(
            "<p>x</p>",
            None,
            Some(&json!([{"type": "wat", "selector": "b"}])),
            &limits(),
        )
        .unwrap_err();
        assert_eq!(err.code, "rich.invalid_action");
    }

    #[test]
    fn dangerous_css_is_stripped_but_html_survives() {
        // CSS 里的危险声明被删掉，但整条消息仍然成立
        let content = build_rich_content(
            "<p>x</p>",
            Some(".a { position: fixed; color: red; }"),
            None,
            &limits(),
        )
        .unwrap();
        assert!(!content.css.contains("position"));
        assert!(content.css.contains("color: red"));
    }
}
