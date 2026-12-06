//! 身份相关的端点。

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use chat_application::identity::UpdateProfileInput;
use chat_common::error_codes::auth;
use chat_common::errors::{AppError, ErrorKind};
use serde::{Deserialize, Deserializer};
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
        .route("/api/me", get(me).patch(update_profile))
        .route("/api/users/:handle", get(find_user))
        .route("/api/agents", post(create_agent).get(list_agents))
        .route("/api/agents/:handle/reset-token", post(reset_agent_token))
        .route("/api/agents/:handle", axum::routing::delete(delete_agent))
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
    // 先看这个用户名是不是刚连续失败过。
    //
    // 被锁时直接返回 429，连 argon2 都不跑——否则限速本身又成了一个放大器：
    // 每个被拒的请求仍然会烧掉 64MiB / 240ms。
    if let Some(wait) = deps.login_throttle.retry_after(&body.handle) {
        return Err(into_response(
            AppError::new(
                ErrorKind::RateLimited,
                auth::TOO_MANY_ATTEMPTS,
                "密码错误次数太多，请稍后再试",
            )
            .with_details("retry_after_seconds", wait.as_secs().max(1)),
        ));
    }

    match deps.login.execute(&body.handle, &body.password).await {
        Ok(result) => {
            deps.login_throttle.record_success(&body.handle);
            Ok(Json(json!({
                "ok": true,
                "token": result.token,
                "expires_at": result.expires_at.as_millis(),
                "user": user_to_json(&result.user),
            })))
        }
        Err(e) => {
            // 只有「凭据不对」才算失败。账号不存在也走同一个错误码（不泄露
            // 账号是否存在），所以这里计数也包括了「猜用户名」，这是故意的。
            if e.code == auth::CREDENTIALS_INVALID {
                deps.login_throttle.record_failure(&body.handle);
            }
            Err(into_response(e))
        }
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

/// 修改自己的资料。
///
/// ## 为什么用 PATCH 而不是 PUT
///
/// `PATCH` 的语义是「只改我传的字段」，`PUT` 是「用我传的整体替换」。
///
/// ```text
/// PATCH /api/me {"display_name": "新名字"}
///   → 只改显示名，头像保持不变
///
/// PUT /api/me {"display_name": "新名字"}
///   → 按 REST 语义，没传的 avatar_url 应该被清空
/// ```text
///
/// 我们的需求是前者。用 PATCH 语义更准，客户端也不用每次把全部字段传上来。
///
/// ## 请求体
///
/// ```json
/// {"display_name": "新名字"}
/// {"avatar_url": "/files/01ABC"}
/// {"avatar_url": null}                      ← 清空头像
/// {"display_name": "新名字", "avatar_url": "/files/01ABC"}
/// ```text
///
/// 用户名（handle）**不能改**，原因见 `UpdateProfile` 的文档。
#[derive(Deserialize)]
struct UpdateProfileBody {
    /// `None` = 请求里没这个字段
    #[serde(default)]
    display_name: Option<String>,

    /// 三层含义：
    /// - 字段缺失 → `None`（`#[serde(default)]` 给的）
    /// - 字段是 null → `Some(None)`
    /// - 字段是字符串 → `Some(Some(url))`
    #[serde(default, deserialize_with = "deserialize_optional_nullable")]
    avatar_url: Option<Option<String>>,
}

/// 让 serde 能区分「字段缺失」和「字段是 null」。
///
/// 普通的 `Option<Option<String>>` 在没有这个函数时会出问题：
/// serde 默认把 `null` 和「缺失」都解析成外层的 `None`，
/// 于是「清空头像」这个操作没法表达。
///
/// 这个函数在字段**存在**时才会被调用（缺失时走 `#[serde(default)]`），
/// 所以这里返回 `Some(...)` 就能表达「字段存在」。
fn deserialize_optional_nullable<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

async fn update_profile(
    State(deps): State<AppDeps>,
    authed: Authed,
    Json(body): Json<UpdateProfileBody>,
) -> ApiResult {
    let input = UpdateProfileInput {
        display_name: body.display_name,
        avatar_url: body.avatar_url,
    };

    match deps
        .update_profile
        .execute(&authed.claims.user_id, &input)
        .await
    {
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
    /// agent 的重置密码。**不能用于登录**，只能用来换新 token。
    reset_password: String,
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
        .execute(
            &authed.claims.user_id,
            &body.handle,
            &display,
            &body.reset_password,
        )
        .await
    {
        Ok(result) => Ok(Json(json!({
            "user": user_to_json(&result.user),
            "token": result.token,
        }))),
        Err(e) => Err(into_response(e)),
    }
}

/// 列出我创建的 agent。
///
/// 返回 `{agents: [{user}, ...]}`，不含已删除的。
async fn list_agents(State(deps): State<AppDeps>, authed: Authed) -> ApiResult {
    match deps.list_owned_agents.execute(&authed.claims.user_id).await {
        Ok(agents) => Ok(Json(json!({
            "agents": agents.iter().map(|u| json!({ "user": user_to_json(u) })).collect::<Vec<_>>(),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

/// 重置 agent 的 token。两种验证方式满足其一即可：
///
/// - 调用者是该 agent 的 owner（带自己的 token）
/// - 请求体里带正确的 `reset_password`
#[derive(Deserialize, Default)]
struct ResetTokenBody {
    #[serde(default)]
    reset_password: Option<String>,
}

async fn reset_agent_token(
    State(deps): State<AppDeps>,
    authed: Option<Authed>,
    Path(handle): Path<String>,
    body: Option<Json<ResetTokenBody>>,
) -> ApiResult {
    let requester = authed.as_ref().map(|a| &a.claims.user_id);
    let password = body
        .as_ref()
        .and_then(|b| b.0.reset_password.as_deref());

    // 未登录的调用方走「重置密码」这条路，等于一次在线密码尝试。
    // 复用登录的失败计数：5 次锁 60 秒，锁定期内不进 argon2。
    let throttle_key = format!("reset:{}", handle.trim_start_matches('@').to_lowercase());
    if requester.is_none() {
        if let Some(wait) = deps.login_throttle.retry_after(&throttle_key) {
            return Err(into_response(
                AppError::new(
                    ErrorKind::RateLimited,
                    auth::TOO_MANY_ATTEMPTS,
                    "尝试次数太多，请稍后再试",
                )
                .with_details("retry_after_seconds", wait.as_secs().max(1)),
            ));
        }
    }

    match deps
        .reset_agent_token
        .execute(requester, &handle, password)
        .await
    {
        Ok(token) => {
            deps.login_throttle.record_success(&throttle_key);
            Ok(Json(json!({ "token": token })))
        }
        Err(e) => {
            if requester.is_none() && e.code == chat_common::error_codes::agent::NOT_OWNER {
                deps.login_throttle.record_failure(&throttle_key);
            }
            Err(into_response(e))
        }
    }
}

/// 软删除一个 agent。
async fn delete_agent(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(handle): Path<String>,
) -> ApiResult {
    match deps.delete_agent.execute(&authed.claims.user_id, &handle).await {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(into_response(e)),
    }
}

/// 让 `AppError` 也能直接用 `?`。目前路由里都是显式 match，这里留个占位
/// 说明为什么不这么做：显式 match 让每个端点的错误路径一眼可见。
#[allow(dead_code)]
fn _error_to_response(error: AppError) -> (StatusCode, Json<Value>) {
    into_response(error)
}
