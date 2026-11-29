//! 好友端点。

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chat_domain::shared::UserId;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::Authed;
use crate::deps::AppDeps;
use crate::errors::into_response;
use crate::serializers::{friend_request_to_json, user_to_json};

type ApiResult = Result<Json<Value>, (StatusCode, Json<Value>)>;

pub fn router() -> Router<AppDeps> {
    Router::new()
        .route("/api/friends", get(list))
        .route("/api/friends/:user_id", delete(remove))
        .route("/api/friends/requests", get(incoming).post(send))
        .route("/api/friends/requests/outgoing", get(outgoing))
        .route("/api/friends/requests/:request_id/accept", post(accept))
        .route("/api/friends/requests/:request_id/reject", post(reject))
        .route("/api/friends/requests/:request_id", delete(withdraw))
}

async fn list(State(deps): State<AppDeps>, authed: Authed) -> ApiResult {
    match deps.list_friends.execute(&authed.claims.user_id).await {
        Ok(views) => Ok(Json(json!({
            "friends": views.iter().map(|v| json!({
                "user": user_to_json(&v.user),
                "since": v.since.as_millis(),
            })).collect::<Vec<_>>(),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn remove(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(user_id): Path<String>,
) -> ApiResult {
    match deps
        .remove_friend
        .execute(&authed.claims.user_id, &UserId::new(user_id))
        .await
    {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn incoming(State(deps): State<AppDeps>, authed: Authed) -> ApiResult {
    match deps
        .list_incoming_requests
        .execute(&authed.claims.user_id)
        .await
    {
        Ok(views) => Ok(Json(json!({
            "requests": views.iter().map(|v| {
                let mut item = friend_request_to_json(&v.request);
                item["other"] = user_to_json(&v.other);
                item
            }).collect::<Vec<_>>(),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn outgoing(State(deps): State<AppDeps>, authed: Authed) -> ApiResult {
    match deps
        .list_outgoing_requests
        .execute(&authed.claims.user_id)
        .await
    {
        Ok(views) => Ok(Json(json!({
            "requests": views.iter().map(|v| {
                let mut item = friend_request_to_json(&v.request);
                item["other"] = user_to_json(&v.other);
                item
            }).collect::<Vec<_>>(),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

#[derive(Deserialize)]
struct SendBody {
    to_user_id: String,
    #[serde(default)]
    message: Option<String>,
}

async fn send(
    State(deps): State<AppDeps>,
    authed: Authed,
    Json(body): Json<SendBody>,
) -> ApiResult {
    match deps
        .send_friend_request
        .execute(
            &authed.claims.user_id,
            &UserId::new(body.to_user_id),
            body.message.as_deref(),
        )
        .await
    {
        Ok(request) => Ok(Json(friend_request_to_json(&request))),
        Err(e) => Err(into_response(e)),
    }
}

async fn accept(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(request_id): Path<String>,
) -> ApiResult {
    match deps
        .accept_friend_request
        .execute(&authed.claims.user_id, &request_id)
        .await
    {
        Ok(friendship) => Ok(Json(json!({
            "ok": true,
            "user_id": friendship.user_id.as_str(),
            "friend_id": friendship.friend_id.as_str(),
            "since": friendship.created_at.as_millis(),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn reject(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(request_id): Path<String>,
) -> ApiResult {
    match deps
        .reject_friend_request
        .execute(&authed.claims.user_id, &request_id)
        .await
    {
        Ok(request) => Ok(Json(friend_request_to_json(&request))),
        Err(e) => Err(into_response(e)),
    }
}

async fn withdraw(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(request_id): Path<String>,
) -> ApiResult {
    match deps
        .withdraw_friend_request
        .execute(&authed.claims.user_id, &request_id)
        .await
    {
        Ok(request) => Ok(Json(friend_request_to_json(&request))),
        Err(e) => Err(into_response(e)),
    }
}
