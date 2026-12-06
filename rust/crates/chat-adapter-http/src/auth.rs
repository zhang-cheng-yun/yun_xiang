//! 认证提取器。
//!
//! axum 的 extractor 是「类型即参数」：handler 里写 `Authed`，框架就会先跑
//! 「从请求头取 token → 校验 → 把结果塞进参数」这一串。校验失败时直接返回
//! 401，handler 根本不会执行。
//!
//! 这样每个端点都不用写「先检查 token」的样板代码，也不会漏掉。

use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::Json;
use chat_application::identity::VerifyToken;
use chat_common::error_codes::auth;
use chat_common::errors::AppError;
use chat_domain::identity::TokenClaims;
use serde_json::Value;

use crate::errors::into_response;

/// 从 `Authorization: Bearer <token>` 解析出来的身份。
///
/// 放进 handler 参数即表示「这个端点需要登录」。不写就表示公开端点。
pub struct Authed {
    pub claims: TokenClaims,
}

impl Authed {
    /// 这个 token 允许新建会话吗。
    ///
    /// ## 为什么现在才有这个检查
    ///
    /// `TokenScope` 从第一天就在 `TokenClaims` 里，但全仓库没有任何地方读它
    /// ——发出去的 token 一律是默认值（全权限），所以「scope」这个字段等于
    /// 装饰。只要有一处不检查，将来发受限 token 时那个限制就是假的。
    pub fn ensure_can_create_conversation(&self) -> Result<(), Rejection> {
        if self.claims.scope.can_create_conversation {
            return Ok(());
        }
        Err(into_response(AppError::forbidden(
            chat_common::error_codes::conv::AGENT_ACTION_DENIED,
            "这个 token 不允许新建会话",
        )))
    }

    /// 这个 token 允许发富消息吗。
    ///
    /// 富消息是唯一能塞 HTML/CSS 的消息类型，也是安全投入最重的一块。
    /// 给 agent 发「只能发文本」的 token 时，这里必须真的拦住。
    pub fn ensure_can_send_rich(&self) -> Result<(), Rejection> {
        if self.claims.scope.can_send_rich {
            return Ok(());
        }
        Err(into_response(AppError::forbidden(
            chat_common::error_codes::conv::AGENT_ACTION_DENIED,
            "这个 token 不允许发送富消息",
        )))
    }
}

/// 只放认证需要的东西，不放整个 `AppDeps`。
///
/// 这样这个提取器不依赖 HTTP 层的其它部分，测试时也容易单独注入。
#[derive(Clone)]
pub struct AuthContext {
    pub verify_token: Arc<VerifyToken>,
}

/// 拒答时用的响应类型。和正常错误响应用同一个形状。
type Rejection = (StatusCode, Json<Value>);

#[async_trait]
impl<S> FromRequestParts<S> for Authed
where
    S: Send + Sync,
{
    type Rejection = Rejection;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let verify = match parts.extensions.get::<AuthContext>() {
            Some(ctx) => ctx.verify_token.clone(),
            // 没注入说明 app 装配有问题。这是服务端 bug，但对客户端来说
            // 表现为「token 无效」——不额外暴露内部状态。
            None => {
                return Err(into_response(AppError::auth(
                    auth::TOKEN_INVALID,
                    "服务端未配置认证",
                )))
            }
        };

        let Some(raw) = bearer_token(parts) else {
            return Err(into_response(AppError::auth(
                auth::TOKEN_MISSING,
                "缺少 token",
            )));
        };

        match verify.execute(&raw).await {
            Ok(claims) => Ok(Authed { claims }),
            Err(e) => Err(into_response(e)),
        }
    }
}

/// 解析 `Authorization` 头。
fn bearer_token(parts: &Parts) -> Option<String> {
    let header = parts.headers.get(axum::http::header::AUTHORIZATION)?;
    let value = header.to_str().ok()?;
    let (scheme, raw) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn parts_with(auth: Option<&str>) -> Parts {
        let mut builder = axum::http::Request::builder().uri("/");
        if let Some(value) = auth {
            builder = builder.header(axum::http::header::AUTHORIZATION, value);
        }
        let (parts, ()) = builder.body(()).unwrap().into_parts();
        parts
    }

    #[test]
    fn parses_bearer_token() {
        let parts = parts_with(Some("Bearer abc123"));
        assert_eq!(bearer_token(&parts).as_deref(), Some("abc123"));
    }

    #[test]
    fn scheme_is_case_insensitive() {
        for scheme in ["Bearer", "bearer", "BEARER"] {
            let parts = parts_with(Some(&format!("{scheme} xyz")));
            assert_eq!(bearer_token(&parts).as_deref(), Some("xyz"));
        }
    }

    #[test]
    fn rejects_other_schemes_and_garbage() {
        assert!(bearer_token(&parts_with(None)).is_none());
        assert!(bearer_token(&parts_with(Some("Basic abc"))).is_none());
        assert!(bearer_token(&parts_with(Some("Bearer   "))).is_none());
        assert!(bearer_token(&parts_with(Some("no-space"))).is_none());
    }

    #[test]
    fn trims_surrounding_space() {
        let parts = parts_with(Some("Bearer   abc  "));
        assert_eq!(bearer_token(&parts).as_deref(), Some("abc"));
    }

    #[test]
    fn header_value_is_used_not_cloned_wrongly() {
        // 只是确认构造 header 的辅助函数没写错
        let mut request = axum::http::Request::builder().uri("/");
        request = request.header(
            axum::http::header::AUTHORIZATION,
            HeaderValue::from_static("Bearer t"),
        );
        let (parts, ()) = request.body(()).unwrap().into_parts();
        assert_eq!(bearer_token(&parts).as_deref(), Some("t"));
    }
}
