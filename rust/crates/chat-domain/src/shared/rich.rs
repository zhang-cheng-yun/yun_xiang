//! 富内容的结构。
//!
//! 为什么放在 shared 而不是 richtext
//! ----------------------------------
//! 富消息会出现在两个地方：
//!
//! 1. `domain::richtext` 负责把 AI 提交的原始 HTML/CSS 净化成这个结构。
//! 2. `domain::messaging` 在消息里携带这个结构。
//!
//! 如果结构定义在 richtext，messaging 就要依赖 richtext，违反「同层模块
//! 不互相依赖」的规则。所以结构放这里，两个模块都只依赖 shared。
//!
//! 规则（哪些标签允许、CSS 怎么过滤）仍然在 richtext 里，这里只有形状。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 用户能对富消息做的动作。
///
/// 用枚举而不是字符串：拼错 `"toggle_item"` 在 Rust 里是编译错误，
/// 在 Python 里要等到运行时才发现。新增动作类型时编译器会提示所有需要
/// 处理它的 `match`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionType {
    ToggleItem,
    ButtonClick,
    FormSubmit,
    TextInput,
    SelectOption,
}

impl ActionType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ToggleItem => "toggle_item",
            Self::ButtonClick => "button_click",
            Self::FormSubmit => "form_submit",
            Self::TextInput => "text_input",
            Self::SelectOption => "select_option",
        }
    }
}

/// 一条交互声明。
///
/// 对应 AI 提交的 `actions` 数组里的一项。它说「哪个元素可以交互、交互时
/// 产生什么类型的动作」。具体怎么解释由平台组件和 `domain::interaction`
/// 决定。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionSpec {
    #[serde(rename = "type")]
    pub action_type: ActionType,
    /// 指向可交互元素的 CSS 选择器。净化时会校验它只能匹配白名单标签。
    pub selector: String,
    /// 从元素上读哪个属性作为条目 ID。
    #[serde(default = "default_id_attr")]
    pub id_attr: String,
    #[serde(default)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

fn default_id_attr() -> String {
    "data-pf-id".to_string()
}

/// 净化后的富消息内容。
///
/// 这只是「表示」，不是可执行的东西：没有脚本、没有事件处理器。客户端拿到
/// 它之后，按自己的组件库渲染。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichContent {
    pub html: String,
    pub css: String,
    #[serde(default)]
    pub actions: Vec<ActionSpec>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_type_uses_snake_case() {
        assert_eq!(
            serde_json::to_string(&ActionType::ToggleItem).unwrap(),
            "\"toggle_item\""
        );
        assert_eq!(ActionType::ButtonClick.as_str(), "button_click");
    }

    #[test]
    fn action_spec_defaults_id_attr() {
        let json = r#"{"type":"toggle_item","selector":"div[data-pf-id]"}"#;
        let spec: ActionSpec = serde_json::from_str(json).unwrap();
        assert_eq!(spec.id_attr, "data-pf-id");
        assert!(spec.extra.is_empty());
    }

    #[test]
    fn rich_content_round_trips() {
        let original = RichContent {
            html: "<p>hi</p>".to_string(),
            css: "p { color: red; }".to_string(),
            actions: vec![ActionSpec {
                action_type: ActionType::ButtonClick,
                selector: "button".to_string(),
                id_attr: "data-pf-id".to_string(),
                extra: BTreeMap::new(),
            }],
        };
        let json = serde_json::to_string(&original).unwrap();
        let back: RichContent = serde_json::from_str(&json).unwrap();
        assert_eq!(original, back);
    }
}
