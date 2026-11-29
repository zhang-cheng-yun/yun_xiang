//! 身份相关的端点。

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use chat_common::errors::AppError;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::Authed;
use crate::deps::AppDeps;
use crate::errors::into_response;
use crate::serializers::user_to_json;

type ApiResult = Result<Json<Value>, (StatusCode, Json<Value>)>;

pub fn router() -> Router<AppDeps> {
    Router::new()
        .route("/api/auth/register", post(register))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/me", get(me))
        .route("/api/users/:handle", get(find_user))
        .route("/api/agents", post(create_agent))
}

#[derive(Deserialize)]
struct RegisterBody {
    handle: String,
    password: String,
    #[serde(default)]
    display_name: String,
}

/// 注册。
///
/// `X-Admin-Token` 这个头是给「关闭自助注册」场景用的：管理员带自己的
/// token 时可以继续给人开账号。
///
/// 为什么不用标准的 `Authorization` 头：注册是「未登录也能调」的接口，
/// 如果拿 `Authorization` 当管理员凭据，客户端就没法区分「我是匿名注册」
/// 和「我带了 token 但 token 过期了」。分开两个头之后语义清楚。
async fn register(
    State(deps): State<AppDeps>,
    headers: axum::http::HeaderMap,
    Json(body): Json<RegisterBody>,
) -> ApiResult {
    let acting_as = admin_claims(&deps, &headers).await;

    let display = if body.display_name.is_empty() {
        body.handle.clone()
    } else {
        body.display_name
    };

    match deps
        .register_user
        .execute(&body.handle, &body.password, &display, acting_as.as_ref())
        .await
    {
        Ok(user) => Ok(Json(json!({ "user": user_to_json(&user) }))),
        Err(e) => Err(into_response(e)),
    }
}

/// 从 `X-Admin-Token` 解析管理员身份。没有或无效时返回 None（当作匿名）。
async fn admin_claims(
    deps: &AppDeps,
    headers: &axum::http::HeaderMap,
) -> Option<chat_domain::shared::UserId> {
    let raw = headers.get("x-admin-token")?.to_str().ok()?.trim();
    if raw.is_empty() {
        return None;
    }
    deps.verify_token.execute(raw).await.ok().map(|c| c.user_id)
}

#[derive(Deserialize)]
struct LoginBody {
    handle: String,
    password: String,
}

async fn login(State(deps): State<AppDeps>, Json(body): Json<LoginBody>) -> ApiResult {
    match deps.login.execute(&body.handle, &body.password).await {
        Ok(result) => Ok(Json(json!({
            "ok": true,
            "token": result.token,
            "expires_at": result.expires_at.as_millis(),
            "user": user_to_json(&result.user),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn logout(State(deps): State<AppDeps>, authed: Authed) -> ApiResult {
    match deps.logout.execute(&authed.claims.token_id).await {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn me(State(deps): State<AppDeps>, authed: Authed) -> ApiResult {
    match deps.whoami.execute(&authed.claims.user_id).await {
        Ok(user) => Ok(Json(json!({ "user": user_to_json(&user) }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn find_user(
    State(deps): State<AppDeps>,
    _authed: Authed,
    Path(handle): Path<String>,
) -> ApiResult {
    // 路径里的 @ 会被 URL 编码成 %40，axum 已经解码过了
    match deps.find_user_by_handle.execute(&handle).await {
        Ok(user) => Ok(Json(json!({ "user": user_to_json(&user) }))),
        Err(e) => Err(into_response(e)),
    }
}

#[derive(Deserialize)]
struct CreateAgentBody {
    handle: String,
    #[serde(default)]
    display_name: String,
}

async fn create_agent(
    State(deps): State<AppDeps>,
    authed: Authed,
    Json(body): Json<CreateAgentBody>,
) -> ApiResult {
    let display = if body.display_name.is_empty() {
        body.handle.clone()
    } else {
        body.display_name
    };

    match deps
        .create_agent
        .execute(&authed.claims.user_id, &body.handle, &display)
        .await
    {
        Ok(result) => Ok(Json(json!({
            "user": user_to_json(&result.user),
            "token": result.token,
        }))),
        Err(e) => Err(into_response(e)),
    }
}

/// 让 `AppError` 也能直接用 `?`。目前路由里都是显式 match，这里留个占位
/// 说明为什么不这么做：显式 match 让每个端点的错误路径一眼可见。
#[allow(dead_code)]
fn _error_to_response(error: AppError) -> (StatusCode, Json<Value>) {
    into_response(error)
}
