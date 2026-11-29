//! 交互动作的应用规则。
//!
//! 状态形状
//! --------
//! 统一放在 `{"values": {...}}` 里，而不是顶层平铺。理由是以后要加
//! 「谁改过」「什么时候改的」这类元数据，平铺结构没有地方放。
//!
//! `values` 的键是条目 ID 或字段名，值按动作类型不同：
//!
//! | 动作类型 | 值类型 |
//! |---|---|
//! | `toggle_item` | bool |
//! | `text_input` | str |
//! | `select_option` | list[str] |
//! | `form_submit` | object |
//! | `button_click` | 不写状态，只产生事件 |
//!
//! 为什么 toggle 用「设置成什么」而不是「翻转」
//! --------------------------------------------
//! 翻转不幂等：网络重试或用户双击会把勾选翻回去。客户端传 `value: true`
//! 表示「我要它变成 true」，重试多少次结果都一样。

use chat_common::error_codes::rich;
use chat_common::errors::{AppError, Result};
use serde_json::{Map, Value};

use crate::interaction::models::{ActionRequest, MessageState};
use crate::shared::{MessageId, Timestamp, UserId};

fn require_str(payload: &Map<String, Value>, key: &str) -> Result<String> {
    match payload.get(key) {
        Some(Value::String(s)) if !s.is_empty() => Ok(s.clone()),
        _ => Err(AppError::validation(
            rich::INVALID_ACTION,
            format!("动作缺少字符串字段 {key:?}"),
        )),
    }
}

fn require_bool(payload: &Map<String, Value>, key: &str) -> Result<bool> {
    match payload.get(key) {
        Some(Value::Bool(b)) => Ok(*b),
        _ => Err(AppError::validation(
            rich::INVALID_ACTION,
            format!("动作缺少布尔字段 {key:?}"),
        )),
    }
}

/// 把一次动作应用到状态上，返回新状态。不写存储。
///
/// `current` 是已有状态；`None` 表示这是第一次操作。
pub fn apply_action(
    message_id: &MessageId,
    scope_key: &str,
    current: Option<&Value>,
    action: &ActionRequest,
    _actor_id: &UserId,
    now: Timestamp,
) -> Result<MessageState> {
    let mut values: Map<String, Value> = current
        .and_then(|v| v.get("values"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let payload = &action.payload;

    match action.action_type.as_str() {
        "toggle_item" => {
            let item_id = require_str(payload, "item_id")?;
            let value = require_bool(payload, "value")?;
            values.insert(item_id, Value::Bool(value));
        }

        "text_input" => {
            let field = require_str(payload, "field")?;
            let value = require_str(payload, "value")?;
            values.insert(field, Value::String(value));
        }

        "select_option" => {
            let field = require_str(payload, "field")?;
            let selected = match payload.get("selected") {
                Some(Value::Array(items)) => items,
                _ => {
                    return Err(AppError::validation(
                        rich::INVALID_ACTION,
                        "select_option 的 selected 必须是数组",
                    ))
                }
            };
            // 只接受字符串元素。异常输入要报错，而不是被悄悄转成
            // "None" / "True" 这种看起来像数据的字符串写进状态。
            let mut out = Vec::with_capacity(selected.len());
            for (index, item) in selected.iter().enumerate() {
                match item {
                    Value::String(s) => out.push(Value::String(s.clone())),
                    other => {
                        return Err(AppError::validation(
                            rich::INVALID_ACTION,
                            "select_option 的 selected 只能包含字符串",
                        )
                        .with_details("index", index as u64)
                        .with_details("actual", other.to_string()));
                    }
                }
            }
            values.insert(field, Value::Array(out));
        }

        "form_submit" => {
            let form_id = require_str(payload, "form_id")?;
            let fields = match payload.get("fields") {
                Some(Value::Object(map)) => map.clone(),
                _ => {
                    return Err(AppError::validation(
                        rich::INVALID_ACTION,
                        "form_submit 的 fields 必须是对象",
                    ))
                }
            };
            values.insert(form_id, Value::Object(fields));
        }

        // 按钮点击只产生事件，不改变状态。需要「记录被点过」的富消息
        // 应该用 toggle_item 或 form_submit 表达。
        "button_click" => {}

        other => {
            return Err(AppError::validation(
                rich::INVALID_ACTION,
                format!("不支持的动作类型：{other:?}"),
            ))
        }
    }

    Ok(MessageState {
        message_id: message_id.clone(),
        scope_key: scope_key.to_string(),
        data: Value::Object(Map::from_iter([(
            "values".to_string(),
            Value::Object(values),
        )])),
        updated_at: now,
    })
}

/// 状态作用域的键。
///
/// `shared` 用固定的字符串；`per_user` 用用户 ID。存储层的主键是
/// `(message_id, scope_key)`，所以两种模式共用一张表。
pub fn scope_key_for(scope: &str, actor_id: &UserId) -> String {
    if scope == "shared" {
        "shared".to_string()
    } else {
        actor_id.as_str().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn payload(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    fn run(action_type: &str, body: Value, current: Option<Value>) -> Result<MessageState> {
        apply_action(
            &MessageId::new("m1"),
            "u1",
            current.as_ref(),
            &ActionRequest::new(action_type, payload(body)),
            &UserId::new("u1"),
            Timestamp(1000),
        )
    }

    #[test]
    fn toggle_sets_value() {
        let state = run("toggle_item", json!({"item_id": "t1", "value": true}), None).unwrap();
        assert_eq!(state.values()["t1"], json!(true));
    }

    #[test]
    fn toggle_requires_real_bool() {
        // 数字 1 不是 bool
        assert!(run("toggle_item", json!({"item_id": "t1", "value": 1}), None).is_err());
        assert!(run("toggle_item", json!({"item_id": "t1"}), None).is_err());
    }

    #[test]
    fn toggle_is_idempotent() {
        let once = run("toggle_item", json!({"item_id": "t1", "value": true}), None).unwrap();
        let twice = run(
            "toggle_item",
            json!({"item_id": "t1", "value": true}),
            Some(once.data.clone()),
        )
        .unwrap();
        assert_eq!(once.values(), twice.values());
    }

    #[test]
    fn merging_keeps_other_keys() {
        let state = run(
            "toggle_item",
            json!({"item_id": "t1", "value": false}),
            Some(json!({"values": {"t1": true, "t2": true}})),
        )
        .unwrap();
        assert_eq!(state.values()["t1"], json!(false));
        assert_eq!(state.values()["t2"], json!(true));
    }

    #[test]
    fn text_input_requires_non_empty() {
        assert!(run("text_input", json!({"field": "f", "value": "hi"}), None).is_ok());
        assert!(run("text_input", json!({"field": "f", "value": ""}), None).is_err());
    }

    #[test]
    fn select_option_accepts_string_arrays() {
        let state = run(
            "select_option",
            json!({"field": "f", "selected": ["a", "b"]}),
            None,
        )
        .unwrap();
        assert_eq!(state.values()["f"], json!(["a", "b"]));

        let empty = run("select_option", json!({"field": "f", "selected": []}), None).unwrap();
        assert_eq!(empty.values()["f"], json!([]));
    }

    #[test]
    fn select_option_rejects_non_string_items() {
        // 回归测试：修复前会把 None 转成字符串 "None" 写进状态
        for bad in [
            json!({"field": "f", "selected": [1, 2]}),
            json!({"field": "f", "selected": [null]}),
            json!({"field": "f", "selected": [true]}),
            json!({"field": "f", "selected": "not-a-list"}),
        ] {
            assert!(
                run("select_option", bad.clone(), None).is_err(),
                "should reject: {bad}"
            );
        }
    }

    #[test]
    fn form_submit_stores_fields() {
        let state = run(
            "form_submit",
            json!({"form_id": "fm", "fields": {"a": 1, "b": "x"}}),
            None,
        )
        .unwrap();
        assert_eq!(state.values()["fm"], json!({"a": 1, "b": "x"}));

        let empty = run("form_submit", json!({"form_id": "fm", "fields": {}}), None).unwrap();
        assert_eq!(empty.values()["fm"], json!({}));

        assert!(run("form_submit", json!({"form_id": "fm"}), None).is_err());
    }

    #[test]
    fn button_click_does_not_touch_state() {
        let state = run("button_click", json!({"id": "b1"}), None).unwrap();
        assert!(state.values().is_empty());
    }

    #[test]
    fn unknown_action_type_is_rejected() {
        let err = run("wat", json!({}), None).unwrap_err();
        assert_eq!(err.code, rich::INVALID_ACTION);
    }

    #[test]
    fn missing_current_starts_empty() {
        let state = run("toggle_item", json!({"item_id": "t9", "value": true}), None).unwrap();
        assert_eq!(state.values().len(), 1);
        // current 里没有 values 键时也不该崩
        let state2 = run(
            "toggle_item",
            json!({"item_id": "t9", "value": true}),
            Some(json!({})),
        )
        .unwrap();
        assert_eq!(state2.values()["t9"], json!(true));
    }

    #[test]
    fn scope_key_uses_shared_or_user_id() {
        let actor = UserId::new("u1");
        assert_eq!(scope_key_for("shared", &actor), "shared");
        assert_eq!(scope_key_for("per_user", &actor), "u1");
        assert_eq!(scope_key_for("anything", &actor), "u1");
    }
}
