//! 偏好键与值的校验。
//!
//! 为什么键要限前缀
//! ----------------
//! 偏好是 AI 读的东西。如果键可以是任意字符串，每个 AI 都会发明自己的命名
//! 方式，用户换一个 AI 就要重新配置一遍。限定前缀让「风格类偏好」有一个
//! 共同的命名空间。
//!
//! 为什么值必须是对象
//! ------------------
//! 偏好的用途是「一组外观参数」，用对象才能一次给出多个变量，比如
//! `{"--pf-bg": "#111", "--pf-text": "#eee"}`。放标量的话键的数量会膨胀，
//! 而且没法表达「这组参数属于同一个主题」。

use std::sync::OnceLock;

use chat_common::error_codes::pref;
use chat_common::errors::{AppError, Result};
use regex::Regex;
use std::collections::BTreeMap;

use serde_json::Value;

use crate::preference::models::KNOWN_KEY_PREFIXES;

/// 上限 64 字符：键是给人读的，再长就说明有人把数据塞进键里了。
pub const MAX_KEY_LEN: usize = 64;

pub const MAX_VALUE_BYTES: usize = 4096;

fn key_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[a-z][a-z0-9_.-]{0,63}$").expect("pref key 正则有误"))
}

pub fn validate_key(key: &str) -> Result<String> {
    // Python 的 `$` 会匹配「字符串末尾或末尾换行之前」，Rust 的 `$` 只匹配
    // 末尾。剥一个换行来对齐两边行为（和 identity 的处理一致）。
    let core = key.strip_suffix('\n').unwrap_or(key);

    if !key_regex().is_match(core) {
        return Err(AppError::validation(
            pref::INVALID_KEY,
            "偏好键只能是小写字母、数字、点、下划线和连字符，且必须小写字母开头",
        )
        .with_details("key", key.to_string()));
    }

    if !KNOWN_KEY_PREFIXES
        .iter()
        .any(|prefix| key.starts_with(prefix))
    {
        return Err(AppError::validation(
            pref::INVALID_KEY,
            format!("偏好键必须以 {} 之一开头", KNOWN_KEY_PREFIXES.join("、")),
        )
        .with_details("key", key.to_string()));
    }

    Ok(key.to_string())
}

/// 校验值必须是 JSON 对象，且序列化后不超过 4096 字节。
///
/// 大小按 `serde_json` 的紧凑输出算（等价于 Python 的
/// `json.dumps(..., ensure_ascii=False, sort_keys=True, separators=(",", ":"))`）。
pub fn validate_value(value: &Value) -> Result<BTreeMap<String, Value>> {
    let Value::Object(map) = value else {
        return Err(AppError::validation(
            pref::INVALID_VALUE,
            "偏好的值必须是 JSON 对象",
        ));
    };

    let encoded = serde_json::to_string(value).unwrap_or_default();
    let size = encoded.len();
    if size > MAX_VALUE_BYTES {
        return Err(AppError::validation(
            pref::INVALID_VALUE,
            format!("偏好的值超过 {MAX_VALUE_BYTES} 字节"),
        )
        .with_details("bytes", size as u64)
        .with_details("max", MAX_VALUE_BYTES as u64));
    }

    Ok(map.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_known_prefixes() {
        for key in [
            "style.pf_vars",
            "layout.density",
            "chart.palette",
            "report.period",
        ] {
            assert!(validate_key(key).is_ok(), "should accept: {key}");
        }
    }

    #[test]
    fn rejects_unknown_prefix() {
        for key in ["theme.dark", "foo", "Style.x", "user.name"] {
            let err = validate_key(key).unwrap_err();
            assert_eq!(err.code, pref::INVALID_KEY, "should reject: {key}");
        }
    }

    #[test]
    fn rejects_bad_shape() {
        for key in [
            "style",
            "Style.x",
            "1style.x",
            "style.x ",
            "style x",
            "style.中文",
        ] {
            assert!(validate_key(key).is_err(), "should reject: {key}");
        }
    }

    #[test]
    fn key_length_bound_is_64() {
        // "style." 占 6 个字符，后面补到 64
        let ok = format!("style.{}", "a".repeat(MAX_KEY_LEN - 6));
        assert_eq!(ok.chars().count(), MAX_KEY_LEN);
        assert!(validate_key(&ok).is_ok());

        let too_long = format!("style.{}", "a".repeat(MAX_KEY_LEN - 5));
        assert!(validate_key(&too_long).is_err());
    }

    #[test]
    fn reserved_prefix_check_uses_original_string() {
        // 末尾换行：形状校验剥掉后通过，前缀检查用原串仍然匹配 "style."
        assert!(validate_key("style.x\n").is_ok());
    }

    #[test]
    fn value_must_be_object() {
        assert!(validate_value(&json!({"a": 1})).is_ok());
        assert!(validate_value(&json!({})).is_ok());
        for bad in [json!(1), json!("s"), json!([1]), json!(null), json!(true)] {
            assert!(validate_value(&bad).is_err(), "should reject: {bad}");
        }
    }

    #[test]
    fn value_size_limit_is_4096_bytes() {
        // 紧凑序列化后的字节数要精确控制，这里用一个能算出长度的结构
        let big = json!({"a": "x".repeat(MAX_VALUE_BYTES)});
        let encoded = serde_json::to_string(&big).unwrap();
        assert!(encoded.len() > MAX_VALUE_BYTES);
        assert!(validate_value(&big).is_err());

        let small = json!({"a": "x".repeat(MAX_VALUE_BYTES - 10)});
        assert!(validate_value(&small).is_ok());
    }
}
