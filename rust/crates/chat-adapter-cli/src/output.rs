//! 输出格式与退出码。
//!
//! 这两件事必须和 Python 版一致，因为 `cli_smoke.py` 会检查退出码，而
//! 脚本解析的是 JSON 输出。

use serde_json::{Map, Value};

/// 退出码。和 `docs/protocol.md` 一致。
pub const EXIT_OK: i32 = 0;
pub const EXIT_GENERIC: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_AUTH: i32 = 3;
pub const EXIT_FORBIDDEN: i32 = 4;
pub const EXIT_CONFLICT: i32 = 5;

/// 按错误码挑退出码。
///
/// 规则和 Python 版逐条对应：先看前缀，再看后缀。
pub fn exit_code_for(code: &str) -> i32 {
    if code.starts_with("auth.") {
        return EXIT_AUTH;
    }

    // 冲突要放在「conv.」之前判断。
    //
    // `conv.dissolved` 既是 `conv.` 前缀（→4），本身又该是冲突（→5）。
    // 如果先判 `conv.`，这个分支永远走不到，等于死代码。Python 版原来
    // 就是这个顺序，导致 `conv.dissolved` 返回 4 而不是文档说的 5。
    if code.starts_with("msg.duplicate")
        || code.starts_with("rich.frozen")
        || code.starts_with("conv.dissolved")
        || code.starts_with("agent.quota")
    {
        return EXIT_CONFLICT;
    }

    if code.starts_with("conv.") || code == "pref.not_granted" {
        return EXIT_FORBIDDEN;
    }

    // 用 `contains("invalid")` 而不是 `ends_with`：
    //
    // `msg.invalid_image` 的结尾是 `image`，`ends_with("_invalid")` 匹配不到，
    // 会掉进「通用错误」。而它和 `msg.invalid` 是同一类问题（客户端给的
    // 参数不对），应该同样是「用法错误」。
    if code.contains("invalid") || code.ends_with("too_large") || code.ends_with(".not_found") {
        return EXIT_USAGE;
    }
    EXIT_GENERIC
}

/// 输出一次命令结果。
///
/// `--json` 时输出单行 JSON（`{"ok": ..., ...data}`，键按字典序）；否则
/// 逐行输出 `key: value`。
///
/// 为什么 JSON 要按键排序：让输出稳定可比。`diff` 两个版本的输出时不会
/// 因为键顺序不同而误报。
pub fn emit(ok: bool, data: &Map<String, Value>, as_json: bool) {
    if as_json {
        let mut payload = Map::new();
        payload.insert("ok".to_string(), Value::Bool(ok));
        for (k, v) in data {
            payload.insert(k.clone(), v.clone());
        }
        // serde_json::Map 默认是 BTreeMap，所以 to_string 已经是键有序的
        println!("{}", Value::Object(payload));
        return;
    }

    for (key, value) in data {
        match value {
            Value::String(s) => println!("{key}: {s}"),
            other => println!("{key}: {other}"),
        }
    }
}

/// 便捷构造：`emit(ok, json!({...}), as_json)`
pub fn emit_json(ok: bool, value: Value, as_json: bool) {
    match value {
        Value::Object(map) => emit(ok, &map, as_json),
        other => {
            let mut map = Map::new();
            map.insert("value".to_string(), other);
            emit(ok, &map, as_json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_codes_map_to_exit_3() {
        assert_eq!(exit_code_for("auth.token_missing"), EXIT_AUTH);
        assert_eq!(exit_code_for("auth.token_invalid"), EXIT_AUTH);
        assert_eq!(exit_code_for("auth.credentials_invalid"), EXIT_AUTH);
        assert_eq!(exit_code_for("auth.handle_taken"), EXIT_AUTH);
    }

    #[test]
    fn conv_codes_map_to_exit_4() {
        assert_eq!(exit_code_for("conv.not_member"), EXIT_FORBIDDEN);
        assert_eq!(exit_code_for("conv.cannot_send"), EXIT_FORBIDDEN);
        assert_eq!(exit_code_for("pref.not_granted"), EXIT_FORBIDDEN);
    }

    #[test]
    fn conflict_codes_map_to_exit_5() {
        assert_eq!(exit_code_for("msg.duplicate_id"), EXIT_CONFLICT);
        assert_eq!(exit_code_for("rich.frozen"), EXIT_CONFLICT);
        assert_eq!(exit_code_for("conv.dissolved"), EXIT_CONFLICT);
        assert_eq!(exit_code_for("agent.quota_exceeded"), EXIT_CONFLICT);
    }

    #[test]
    fn usage_codes_map_to_exit_2() {
        assert_eq!(exit_code_for("msg.invalid"), EXIT_USAGE);
        assert_eq!(exit_code_for("rich.invalid"), EXIT_USAGE);
        assert_eq!(exit_code_for("msg.invalid_image"), EXIT_USAGE);
        assert_eq!(exit_code_for("msg.too_large"), EXIT_USAGE);
        assert_eq!(exit_code_for("user.not_found"), EXIT_USAGE);
        assert_eq!(exit_code_for("file.not_found"), EXIT_USAGE);
    }

    #[test]
    fn unknown_code_is_generic() {
        assert_eq!(exit_code_for("http.bad_response"), EXIT_GENERIC);
        assert_eq!(exit_code_for(""), EXIT_GENERIC);
    }

    #[test]
    fn json_output_is_key_sorted_and_has_ok() {
        let mut map = Map::new();
        map.insert("z".to_string(), Value::from(1));
        map.insert("a".to_string(), Value::from(2));
        let mut payload = Map::new();
        payload.insert("ok".to_string(), Value::Bool(true));
        for (k, v) in &map {
            payload.insert(k.clone(), v.clone());
        }
        let text = Value::Object(payload).to_string();
        // 键按字典序：a, ok, z
        assert_eq!(text, r#"{"a":2,"ok":true,"z":1}"#);
    }
}
