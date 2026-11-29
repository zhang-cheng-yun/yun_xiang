//! 偏好端点。

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get};
use axum::{Json, Router};
use chat_domain::shared::UserId;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::Authed;
use crate::deps::AppDeps;
use crate::errors::into_response;

type ApiResult = Result<Json<Value>, (StatusCode, Json<Value>)>;

pub fn router() -> Router<AppDeps> {
    Router::new()
        .route("/api/preferences", get(list))
        .route("/api/preferences/grants", get(list_grants).post(grant))
        .route("/api/preferences/grants/:agent_id", delete(revoke))
        .route(
            "/api/preferences/:key",
            get(get_one).put(set).delete(remove),
        )
        .route("/api/agents/users/:user_id/preferences", get(agent_list))
        .route(
            "/api/agents/users/:user_id/preferences/:key",
            get(agent_get),
        )
}

async fn list(State(deps): State<AppDeps>, authed: Authed) -> ApiResult {
    match deps.list_preferences.execute(&authed.claims.user_id).await {
        Ok(prefs) => Ok(Json(json!({ "preferences": prefs }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn get_one(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(key): Path<String>,
) -> ApiResult {
    match deps
        .get_preference
        .execute(&authed.claims.user_id, &key)
        .await
    {
        Ok(value) => Ok(Json(json!({ "key": key, "value": value }))),
        Err(e) => Err(into_response(e)),
    }
}

#[derive(Deserialize)]
struct SetBody {
    value: Value,
}

async fn set(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(key): Path<String>,
    Json(body): Json<SetBody>,
) -> ApiResult {
    match deps
        .set_preference
        .execute(&authed.claims.user_id, &key, &body.value)
        .await
    {
        Ok(value) => Ok(Json(json!({ "key": key, "value": value }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn remove(State(deps): State<AppDeps>, authed: Authed, Path(key): Path<String>) -> ApiResult {
    match deps
        .delete_preference
        .execute(&authed.claims.user_id, &key)
        .await
    {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn list_grants(State(deps): State<AppDeps>, authed: Authed) -> ApiResult {
    match deps.list_grants.execute(&authed.claims.user_id).await {
        Ok(agent_ids) => {
            // 除了 ID，还带上 handle 和显示名。
            //
            // 只返回 ID 的话客户端没法显示——用户看到一串 ULID 不知道是谁。
            // 查用户是 N+1 次，但授权的 agent 通常只有几个，代价可以接受。
            let mut agents = Vec::with_capacity(agent_ids.len());
            for id in &agent_ids {
                if let Ok(Some(user)) = deps.users.get_by_id(id).await {
                    agents.push(json!({
                        "id": user.id.as_str(),
                        "handle": user.handle,
                        "display_name": user.display_name,
                    }));
                }
            }

            let ids: Vec<&str> = agent_ids.iter().map(|id| id.as_str()).collect();

            Ok(Json(json!({
                // Python 版用这个字段名。保留它，两个实现就都能被老客户端用
                "agent_ids": ids,
                // Rust 版原本的字段名。同样保留
                "agents": ids,
                // 新增：带名字的对象数组，客户端可以直接显示
                "items": agents,
            })))
        }
        Err(e) => Err(into_response(e)),
    }
}

#[derive(Deserialize)]
struct GrantBody {
    agent_id: String,
}

async fn grant(
    State(deps): State<AppDeps>,
    authed: Authed,
    Json(body): Json<GrantBody>,
) -> ApiResult {
    match deps
        .grant_preference
        .execute(&authed.claims.user_id, &UserId::new(body.agent_id))
        .await
    {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn revoke(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(agent_id): Path<String>,
) -> ApiResult {
    match deps
        .revoke_preference
        .execute(&authed.claims.user_id, &UserId::new(agent_id))
        .await
    {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn agent_list(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(user_id): Path<String>,
) -> ApiResult {
    match deps
        .get_user_preferences_for_agent
        .execute(&authed.claims.user_id, &UserId::new(user_id))
        .await
    {
        Ok(prefs) => Ok(Json(json!({ "preferences": prefs }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn agent_get(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path((user_id, key)): Path<(String, String)>,
) -> ApiResult {
    match deps
        .get_user_preferences_for_agent
        .execute(&authed.claims.user_id, &UserId::new(user_id))
        .await
    {
        Ok(prefs) => {
            let value: Option<&BTreeMap<String, Value>> = prefs.get(&key);
            Ok(Json(json!({ "key": key, "value": value })))
        }
        Err(e) => Err(into_response(e)),
    }
}
