//! 动作声明校验。
//!
//! AI 提交的 `actions` 是「哪些元素可以交互、交互时产生什么类型的事件」。
//! 这一层只校验形状，不执行任何东西——真正的行为由平台组件在客户端实现。
//!
//! 为什么动作类型要白名单
//! ----------------------
//! 如果放任 AI 声明任意 `type`，客户端就得写一个「万能分发器」，最后要么
//! 忽略未知类型（那 AI 声明的交互永远不生效，调试困难），要么把 type 当作
//! 可执行的东西（那是另一个安全漏洞）。白名单让「不支持」这件事在提交时
//! 就明确失败。

use std::collections::BTreeMap;

use chat_common::error_codes::rich;
use chat_common::errors::{AppError, Result};
use serde_json::Value;

use crate::shared::{ActionSpec, ActionType};

/// 支持的动作类型。和 `shared::ActionType` 的变体一一对应。
pub const ALLOWED_ACTION_TYPES: &[&str] = &[
    "toggle_item",
    "button_click",
    "form_submit",
    "text_input",
    "select_option",
];

pub const MAX_ACTIONS: usize = 20;
pub const MAX_SELECTOR_LENGTH: usize = 200;
pub const DEFAULT_ID_ATTRIBUTE: &str = "data-pf-id";

/// 选择器里出现这些字符说明它想逃出「选择元素」的语义。
const FORBIDDEN_SELECTOR_CHARS: &[char] = &['{', '}', ';'];

fn parse_action_type(raw: &str) -> Option<ActionType> {
    match raw {
        "toggle_item" => Some(ActionType::ToggleItem),
        "button_click" => Some(ActionType::ButtonClick),
        "form_submit" => Some(ActionType::FormSubmit),
        "text_input" => Some(ActionType::TextInput),
        "select_option" => Some(ActionType::SelectOption),
        _ => None,
    }
}

/// 校验 `actions` 数组。
///
/// `None` 表示没有声明动作，返回空列表。
pub fn validate_actions(raw: Option<&Value>) -> Result<Vec<ActionSpec>> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };

    let Value::Array(items) = raw else {
        return Err(AppError::validation(
            rich::INVALID_ACTION,
            "actions 必须是一个数组",
        ));
    };

    if items.len() > MAX_ACTIONS {
        return Err(AppError::validation(
            rich::INVALID_ACTION,
            format!("最多 {MAX_ACTIONS} 条动作声明"),
        )
        .with_details("count", items.len())
        .with_details("max", MAX_ACTIONS));
    }

    let mut specs = Vec::with_capacity(items.len());

    for (index, item) in items.iter().enumerate() {
        let position = index + 1;

        let Value::Object(obj) = item else {
            return Err(AppError::validation(
                rich::INVALID_ACTION,
                format!("第 {position} 条动作必须是一个对象"),
            ));
        };

        let action_type = match obj.get("type").and_then(Value::as_str) {
            Some(raw_type) => match parse_action_type(raw_type) {
                Some(t) => t,
                None => {
                    let mut allowed: Vec<&str> = ALLOWED_ACTION_TYPES.to_vec();
                    allowed.sort_unstable();
                    return Err(AppError::validation(
                        rich::INVALID_ACTION,
                        format!("第 {position} 条动作的类型不受支持：{raw_type:?}"),
                    )
                    .with_details("allowed", allowed.join(",")));
                }
            },
            None => {
                return Err(AppError::validation(
                    rich::INVALID_ACTION,
                    format!("第 {position} 条动作的类型不受支持：null"),
                ));
            }
        };

        let selector = match obj.get("selector") {
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
            _ => {
                return Err(AppError::validation(
                    rich::INVALID_ACTION,
                    format!("第 {position} 条动作缺少 selector"),
                ));
            }
        };

        // 字符数，不是字节数
        if selector.chars().count() > MAX_SELECTOR_LENGTH {
            return Err(AppError::validation(
                rich::INVALID_ACTION,
                format!("第 {position} 条动作的 selector 太长"),
            )
            .with_details("max", MAX_SELECTOR_LENGTH));
        }

        if selector
            .chars()
            .any(|c| FORBIDDEN_SELECTOR_CHARS.contains(&c))
        {
            return Err(AppError::validation(
                rich::INVALID_ACTION,
                format!("第 {position} 条动作的 selector 含有非法字符"),
            ));
        }

        let id_attr = match obj.get("id_attr") {
            None => DEFAULT_ID_ATTRIBUTE.to_string(),
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
            _ => {
                return Err(AppError::validation(
                    rich::INVALID_ACTION,
                    format!("第 {position} 条动作的 id_attr 不合法"),
                ));
            }
        };

        specs.push(ActionSpec {
            action_type,
            selector,
            id_attr,
            extra: BTreeMap::new(),
        });
    }

    Ok(specs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn none_yields_empty() {
        assert_eq!(validate_actions(None).unwrap(), vec![]);
        assert_eq!(validate_actions(Some(&json!([]))).unwrap(), vec![]);
    }

    #[test]
    fn non_array_is_rejected() {
        for bad in [json!({}), json!("s"), json!(1)] {
            assert!(
                validate_actions(Some(&bad)).is_err(),
                "should reject: {bad}"
            );
        }
    }

    #[test]
    fn valid_action_is_parsed() {
        let raw = json!([{"type": "toggle_item", "selector": "div[data-pf-id]"}]);
        let specs = validate_actions(Some(&raw)).unwrap();
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].action_type, ActionType::ToggleItem);
        assert_eq!(specs[0].selector, "div[data-pf-id]");
        assert_eq!(specs[0].id_attr, DEFAULT_ID_ATTRIBUTE);
    }

    #[test]
    fn selector_is_trimmed() {
        let raw = json!([{"type": "button_click", "selector": "  button  "}]);
        assert_eq!(validate_actions(Some(&raw)).unwrap()[0].selector, "button");
    }

    #[test]
    fn unknown_type_is_rejected() {
        let raw = json!([{"type": "wat", "selector": "div"}]);
        let err = validate_actions(Some(&raw)).unwrap_err();
        assert_eq!(err.code, rich::INVALID_ACTION);
    }

    #[test]
    fn missing_type_is_rejected() {
        let raw = json!([{"selector": "div"}]);
        assert!(validate_actions(Some(&raw)).is_err());
    }

    #[test]
    fn selector_cannot_contain_brace_or_semicolon() {
        for bad in ["div{x}", "div;", "a{b}", "}div"] {
            let raw = json!([{"type": "button_click", "selector": bad}]);
            assert!(
                validate_actions(Some(&raw)).is_err(),
                "should reject selector: {bad}"
            );
        }
    }

    #[test]
    fn too_many_actions_is_rejected() {
        let items: Vec<Value> = (0..=MAX_ACTIONS)
            .map(|_| json!({"type": "button_click", "selector": "b"}))
            .collect();
        let err = validate_actions(Some(&json!(items))).unwrap_err();
        assert_eq!(err.code, rich::INVALID_ACTION);
    }

    #[test]
    fn selector_length_counts_chars() {
        // 200 个汉字 = 200 字符 / 600 字节，应该通过
        let ok = "中".repeat(MAX_SELECTOR_LENGTH);
        let raw = json!([{"type": "button_click", "selector": ok}]);
        assert!(validate_actions(Some(&raw)).is_ok());

        let too_long = "中".repeat(MAX_SELECTOR_LENGTH + 1);
        let raw = json!([{"type": "button_click", "selector": too_long}]);
        assert!(validate_actions(Some(&raw)).is_err());
    }

    #[test]
    fn id_attr_defaults_and_validates() {
        let raw = json!([{"type": "button_click", "selector": "b", "id_attr": "data-x"}]);
        assert_eq!(validate_actions(Some(&raw)).unwrap()[0].id_attr, "data-x");

        for bad in [json!(1), json!(""), json!("   "), json!(null)] {
            let raw = json!([{"type": "button_click", "selector": "b", "id_attr": bad}]);
            assert!(
                validate_actions(Some(&raw)).is_err(),
                "should reject id_attr"
            );
        }
    }
}
