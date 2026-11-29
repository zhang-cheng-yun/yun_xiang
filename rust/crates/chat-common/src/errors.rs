//! 统一错误类型。
//!
//! 领域层、应用层、接入层都只抛这一套错误。接入层负责把它们映射成
//! HTTP 状态码和 CLI 退出码，所以业务代码里不会出现 HTTP 相关的类型。
//!
//! 为什么需要这个模块
//! ------------------
//! 如果每个层自己定义错误类型，接入层就要写一堆 `match` 去猜，而且 CLI 和
//! HTTP 两个通道会各自实现一遍映射，行为容易不一致。统一成一个结构体 +
//! 一个 kind 枚举，映射只写一次。

use std::collections::BTreeMap;

use serde_json::Value;

/// 业务错误的分类。接入层按它映射 HTTP 状态码。
///
/// 不按 `code` 映射是因为 `code` 有五十多个，按 `kind` 只要六条规则。
/// 少数例外（比如 `auth.registration_closed` 是 403、`msg.too_large` 是 413）
/// 在映射表里单独列。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// 输入不合法：字段缺失、格式错误、超出长度限制。→ 400
    Validation,
    /// 未认证：没有 token、token 无效、token 过期。→ 401
    Auth,
    /// 已认证但无权限。→ 403
    Forbidden,
    /// 目标不存在，或存在但无权知道它存在。→ 404
    NotFound,
    /// 状态冲突：重复创建、富消息已冻结、序号竞争。→ 409
    Conflict,
    /// 触发频率限制。→ 429
    RateLimited,
}

/// 所有业务错误。
///
/// `code` 是给机器看的稳定标识，接入层用它映射状态码，AI 用它做判断。
/// `message` 是给人看的，可能会变，不要拿来做判断依据。
#[derive(Debug, Clone, thiserror::Error)]
#[error("{code}: {message}")]
pub struct AppError {
    pub kind: ErrorKind,
    pub code: &'static str,
    pub message: String,
    pub details: BTreeMap<String, Value>,
}

impl AppError {
    pub fn new(kind: ErrorKind, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            code,
            message: message.into(),
            details: BTreeMap::new(),
        }
    }

    pub fn validation(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Validation, code, message)
    }

    pub fn auth(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Auth, code, message)
    }

    pub fn forbidden(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Forbidden, code, message)
    }

    pub fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, code, message)
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Conflict, code, message)
    }

    /// 加一条附加数据。可以链式调用：
    ///
    /// ```text
    /// use chat_common::errors::AppError;
    /// let e = AppError::forbidden("friend.required", "还不是好友")
    ///     .with_details("target_id", "01M80RWN");
    /// assert_eq!(e.details["target_id"], "01M80RWN");
    /// ```text
    pub fn with_details<K, V>(mut self, key: K, value: V) -> Self
    where
        K: Into<String>,
        V: Into<Value>,
    {
        self.details.insert(key.into(), value.into());
        self
    }
}

pub type Result<T, E = AppError> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carries_kind_code_and_message() {
        let e = AppError::not_found("user.not_found", "用户不存在");
        assert_eq!(e.kind, ErrorKind::NotFound);
        assert_eq!(e.code, "user.not_found");
        assert_eq!(e.message, "用户不存在");
        assert!(e.details.is_empty());
    }

    #[test]
    fn details_can_be_chained() {
        let e = AppError::validation("msg.too_large", "太大")
            .with_details("bytes", 5000)
            .with_details("max", 4096);
        assert_eq!(e.details["bytes"], 5000);
        assert_eq!(e.details["max"], 4096);
    }

    #[test]
    fn display_includes_code() {
        let e = AppError::conflict("rich.frozen", "已冻结");
        assert_eq!(e.to_string(), "rich.frozen: 已冻结");
    }
}
