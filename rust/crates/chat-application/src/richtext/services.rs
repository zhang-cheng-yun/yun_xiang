//! 富消息准备用例。
//!
//! 为什么单独一个用例而不是让 SendMessage 内部调净化器
//! --------------------------------------------------
//! 富消息可以在发送前单独校验：客户端可以先调一个「预览/校验」接口，拿到
//! 净化后的结果和具体错误，再决定要不要发。如果净化藏在 `SendMessage` 里，
//! 用户只能「发出去才知道哪里不合法」。
//!
//! 这也是「AI 侧不必理解净化规则」的体现：它提交，平台返回明确错误。

use chat_common::errors::Result;
use chat_common::Limits;
use chat_domain::richtext::builder::build_rich_content;
use chat_domain::shared::RichContent;
use serde_json::Value;

pub struct PrepareRichMessage {
    limits: Limits,
}

impl PrepareRichMessage {
    pub fn new(limits: Limits) -> Self {
        Self { limits }
    }

    pub fn execute(
        &self,
        html: &str,
        css: Option<&str>,
        actions: Option<&Value>,
    ) -> Result<RichContent> {
        build_rich_content(html, css, actions, &self.limits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn prepares_valid_content() {
        let uc = PrepareRichMessage::new(Limits::default());
        let content = uc
            .execute(
                "<div><p>hi</p></div>",
                Some(".a { color: red; }"),
                Some(&json!([{"type": "button_click", "selector": "button"}])),
            )
            .unwrap();
        assert!(content.html.contains("<div>"));
        assert_eq!(content.css, ".a { color: red; }");
        assert_eq!(content.actions.len(), 1);
    }

    #[test]
    fn rejects_script_only_html() {
        let uc = PrepareRichMessage::new(Limits::default());
        let err = uc.execute("<script>x</script>", None, None).unwrap_err();
        assert_eq!(err.code, "rich.invalid");
    }
}
