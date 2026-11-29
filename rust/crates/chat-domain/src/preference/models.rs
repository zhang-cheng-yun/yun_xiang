//! 偏好模块的数据形状与常量。

use std::collections::BTreeMap;

use serde_json::Value;

/// 允许的偏好键前缀。
///
/// 限定前缀而不是放任任意字符串，是为了让 AI 读偏好时能预期结构，也让
/// 客户端知道该把哪些键注入成 CSS 变量。
///
/// 不在前缀里的键会被 `validate_key` 拒绝。
pub const KNOWN_KEY_PREFIXES: &[&str] = &["style.", "layout.", "chart.", "report."];

#[derive(Debug, Clone, PartialEq)]
pub struct PreferenceEntry {
    pub key: String,
    /// 值必须是 JSON 对象而不是任意标量。
    ///
    /// 理由：偏好的用途是「描述一组外观参数」，用对象才能一次给出多个变量
    /// （比如 `{"mode": "dark", "accent": "#f00"}`）。放标量的话，键的数量
    /// 会膨胀。
    pub value: BTreeMap<String, Value>,
}
