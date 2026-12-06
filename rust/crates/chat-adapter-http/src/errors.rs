//! 把 `AppError` 映射成 HTTP 状态码。
//!
//! 为什么不在每个端点里手写状态码
//! ------------------------------
//! 应用层和领域层只抛 `AppError`，带一个稳定的 `code`。映射集中在这一个
//! 文件里，改一次就够。CLI 那边有自己的映射（退出码），两边的「code →
//! 语义」必须一致，所以都用同一套 code。
//!
//! 匹配规则是**最长前缀优先**：`auth.token_expired` 应该命中
//! `auth.token_` 而不是 `auth.`。所以先按前缀长度倒序，然后取第一个匹配。

use axum::http::StatusCode;
use axum::Json;
use chat_common::errors::AppError;

/// 键是 code 的前缀，值是对应的 HTTP 状态码。
const PREFIX_STATUS: &[(&str, u16)] = &[
    // 401
    ("auth.token_missing", 401),
    ("auth.token_invalid", 401),
    ("auth.token_expired", 401),
    ("auth.credentials", 401),
    // 400 校验
    ("auth.invalid", 400),
    ("auth.nothing_to_update", 400),
    // 409
    ("auth.handle_taken", 409),
    // 403
    ("conv.not_member", 403),
    ("conv.not_admin", 403),
    ("conv.not_owner", 403),
    ("conv.cannot", 403),
    ("conv.agent", 403),
    ("pref.not_granted", 403),
    ("pref.grant_target_not_agent", 403),
    ("file.too_large", 413),
    ("friend.required", 403),
    ("friend.not_recipient", 403),
    ("friend.not_sender", 403),
    ("auth.registration_closed", 403),
    // agent 相关的权限：不是 owner 不能重置 / 删除
    ("agent.not_owner", 403),
    ("agent.agent_cannot_create_agent", 403),
    // 500 是兜底，实际不会走到——agent.not_an_agent 是「传错了对象」，
    // 属于参数错误，所以是 400
    ("agent.not_an_agent", 400),
    ("auth.agent_cannot_login", 401),
    // 429：登录失败次数超限
    ("auth.too_many_attempts", 429),
    // 500：存储层内部错误。是服务端的问题，不是客户端参数问题——
    // 之前落到兜底的 400，客户端会以为自己的请求写错了。
    ("storage.", 500),
    // 409 冲突
    ("conv.dissolved", 409),
    ("conv.already_member", 409),
    ("conv.owner_must_transfer", 409),
    // 想删一个还没解散的群。是状态冲突不是参数错误——群本身没问题，
    // 只是当前状态下不允许这个操作。
    ("conv.not_dissolved", 409),
    ("msg.duplicate_id", 409),
    ("rich.frozen", 409),
    ("agent.quota_exceeded", 409),
    ("friend.already_friends", 409),
    ("friend.request_exists", 409),
    ("friend.request_not_pending", 409),
    // 400 校验
    ("friend.cannot_self", 400),
    ("friend.message_too_long", 400),
    ("file.unsupported_image", 400),
    ("msg.invalid_image", 400),
    ("user.handle_needs_at", 400),
    // 413
    ("msg.too_large", 413),
    // 400 校验
    ("msg.invalid", 400),
    ("rich.invalid", 400),
    ("pref.invalid", 400),
    // 404
    ("user.not_found", 404),
    ("conv.not_found", 404),
    ("msg.not_found", 404),
    ("pref.grant_not_found", 404),
    ("friend.request_not_found", 404),
    ("file.not_found", 404),
    ("msg.image_not_found", 404),
];

/// 按 code 前缀查状态码。找不到时返回 `default`（400）。
pub fn status_for(code: &str, default: u16) -> u16 {
    // 每次调用重排一次有点浪费，但这段表只有 45 项、且只在错误路径上走。
    // 换成一个 OnceLock 排序好的数组也可以，但如果表要热更新就麻烦了。
    let mut sorted: Vec<&(&str, u16)> = PREFIX_STATUS.iter().collect();
    sorted.sort_by_key(|(prefix, _)| std::cmp::Reverse(prefix.len()));

    for (prefix, status) in sorted {
        if code.starts_with(prefix) {
            return *status;
        }
    }
    default
}

/// 错误响应体。和 Python 版同形状：`{code, message, details}`。
pub fn error_body(error: &AppError) -> serde_json::Value {
    serde_json::json!({
        "code": error.code,
        "message": error.message,
        "details": error.details,
    })
}

/// `AppError` → HTTP 响应。
///
/// 返回 `(StatusCode, Json<Value>)` 而不是裸 `Value`：这样它既能作为
/// handler 的错误返回类型，也能直接作为 extractor 的 `Rejection`。
pub fn into_response(error: AppError) -> (StatusCode, Json<serde_json::Value>) {
    let status = status_for(error.code, 400);
    let body = error_body(&error);
    // `from_u16` 在 100..=999 内不会失败
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST),
        Json(body),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_common::error_codes::{auth, conv, file, friend, msg, user};

    #[test]
    fn longest_prefix_wins() {
        // auth.token_expired 命中 auth.token_expired，不是 auth.invalid
        assert_eq!(status_for(auth::TOKEN_EXPIRED, 400), 401);
        assert_eq!(status_for(auth::TOKEN_INVALID, 400), 401);
        assert_eq!(status_for(auth::TOKEN_MISSING, 400), 401);
        // auth.invalid_handle 命中 auth.invalid → 400
        assert_eq!(status_for(auth::INVALID_HANDLE, 400), 400);
    }

    #[test]
    fn specific_codes_are_mapped() {
        assert_eq!(status_for(auth::HANDLE_TAKEN, 400), 409);
        assert_eq!(status_for(auth::REGISTRATION_CLOSED, 400), 403);
        assert_eq!(status_for(conv::NOT_MEMBER, 400), 403);
        assert_eq!(status_for(conv::NOT_OWNER, 400), 403);
        assert_eq!(status_for(conv::DISSOLVED, 400), 409);
        assert_eq!(status_for(conv::NOT_DISSOLVED, 400), 409);
        assert_eq!(status_for(conv::ALREADY_MEMBER, 400), 409);
        assert_eq!(status_for(msg::DUPLICATE_ID, 400), 409);
        assert_eq!(status_for(msg::TOO_LARGE, 400), 413);
        assert_eq!(status_for(file::TOO_LARGE, 400), 413);
        assert_eq!(status_for(file::NOT_FOUND, 400), 404);
        assert_eq!(status_for(user::HANDLE_NEEDS_AT, 400), 400);
        assert_eq!(status_for(friend::REQUIRED, 400), 403);
        assert_eq!(status_for(friend::ALREADY_FRIENDS, 400), 409);
        assert_eq!(status_for(friend::CANNOT_SELF, 400), 400);
    }

    #[test]
    fn unknown_code_falls_back_to_default() {
        assert_eq!(status_for("wat.something", 400), 400);
        assert_eq!(status_for("wat.something", 418), 418);
    }

    #[test]
    fn response_body_has_stable_shape() {
        let error = AppError::not_found("user.not_found", "用户不存在").with_details("id", "u1");
        let (status, body) = into_response(error);
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body.0["code"], "user.not_found");
        assert_eq!(body.0["message"], "用户不存在");
        assert_eq!(body.0["details"]["id"], "u1");
    }
}
