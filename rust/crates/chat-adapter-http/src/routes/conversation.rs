//! 会话端点。

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chat_domain::conversation::{ConversationKind, MemberRole};
use chat_domain::shared::{ConversationId, UserId};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::Authed;
use crate::deps::AppDeps;
use crate::errors::into_response;
use crate::serializers::{conversation_to_json, membership_to_json, user_to_json};

type ApiResult = Result<Json<Value>, (StatusCode, Json<Value>)>;

pub fn router() -> Router<AppDeps> {
    Router::new()
        .route("/api/conversations", get(list).post(create))
        .route("/api/conversations/:id", get(detail).patch(rename))
        .route("/api/conversations/:id/members", post(invite))
        .route(
            "/api/conversations/:id/members/:user_id",
            axum::routing::delete(kick),
        )
        .route("/api/conversations/:id/leave", post(leave))
        .route("/api/conversations/:id/dissolve", post(dissolve))
        .route("/api/conversations/:id/roles/:user_id", put(set_role))
}

async fn list(State(deps): State<AppDeps>, authed: Authed) -> ApiResult {
    match deps
        .list_conversations
        .execute(&authed.claims.user_id)
        .await
    {
        Ok(summaries) => Ok(Json(json!({
            "conversations": summaries.iter().map(|s| json!({
                "conversation": conversation_to_json(&s.conversation),
                "membership": membership_to_json(&s.membership),
                "display_title": s.display_title,
                "peer": s.peer.as_ref().map(user_to_json),
                "last_message": s.last_message.as_ref().map(|m| {
                    crate::serializers::message_to_json(m, None, None)
                }),
                "unread_count": s.unread_count,
            })).collect::<Vec<_>>(),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

#[derive(Deserialize)]
struct CreateBody {
    kind: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    member_ids: Vec<String>,
}

async fn create(
    State(deps): State<AppDeps>,
    authed: Authed,
    Json(body): Json<CreateBody>,
) -> ApiResult {
    let kind = match body.kind.as_str() {
        "direct" => ConversationKind::Direct,
        "group" => ConversationKind::Group,
        other => {
            return Err(into_response(chat_common::errors::AppError::validation(
                chat_common::error_codes::conv::INVALID_GROUP,
                format!("未知的会话类型：{other}"),
            )))
        }
    };
    let members: Vec<UserId> = body.member_ids.into_iter().map(UserId::new).collect();

    match deps
        .create_conversation
        .execute(
            &authed.claims.user_id,
            kind,
            body.title.as_deref(),
            &members,
        )
        .await
    {
        Ok(conversation) => Ok(Json(json!({
            "conversation": conversation_to_json(&conversation),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn detail(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(conversation_id): Path<String>,
) -> ApiResult {
    match deps
        .get_conversation
        .execute(
            &authed.claims.user_id,
            &ConversationId::new(conversation_id),
        )
        .await
    {
        Ok(detail) => Ok(Json(json!({
            "conversation": conversation_to_json(&detail.conversation),
            "members": detail.members.iter().map(|m| json!({
                "user": user_to_json(&m.user),
                "membership": membership_to_json(&m.membership),
            })).collect::<Vec<_>>(),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

#[derive(Deserialize)]
struct InviteBody {
    user_id: String,
}

async fn invite(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(conversation_id): Path<String>,
    Json(body): Json<InviteBody>,
) -> ApiResult {
    match deps
        .invite_member
        .execute(
            &authed.claims.user_id,
            &ConversationId::new(conversation_id),
            &UserId::new(body.user_id),
        )
        .await
    {
        Ok(membership) => Ok(Json(json!({
            "membership": membership_to_json(&membership),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn kick(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path((conversation_id, user_id)): Path<(String, String)>,
) -> ApiResult {
    match deps
        .kick_member
        .execute(
            &authed.claims.user_id,
            &ConversationId::new(conversation_id),
            &UserId::new(user_id),
        )
        .await
    {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn leave(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(conversation_id): Path<String>,
) -> ApiResult {
    match deps
        .leave_conversation
        .execute(
            &authed.claims.user_id,
            &ConversationId::new(conversation_id),
        )
        .await
    {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn dissolve(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(conversation_id): Path<String>,
) -> ApiResult {
    match deps
        .dissolve_conversation
        .execute(
            &authed.claims.user_id,
            &ConversationId::new(conversation_id),
        )
        .await
    {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(into_response(e)),
    }
}

#[derive(Deserialize)]
struct RenameBody {
    title: String,
}

/// 改群名。群主和管理员能调。
async fn rename(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(conversation_id): Path<String>,
    Json(body): Json<RenameBody>,
) -> ApiResult {
    match deps
        .rename_conversation
        .execute(
            &authed.claims.user_id,
            &ConversationId::new(conversation_id),
            &body.title,
        )
        .await
    {
        Ok(conversation) => Ok(Json(json!({
            "conversation": conversation_to_json(&conversation),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

#[derive(Deserialize)]
struct SetRoleBody {
    role: String,
}

async fn set_role(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path((conversation_id, user_id)): Path<(String, String)>,
    Json(body): Json<SetRoleBody>,
) -> ApiResult {
    let role = match body.role.as_str() {
        "owner" => MemberRole::Owner,
        "admin" => MemberRole::Admin,
        "member" => MemberRole::Member,
        other => {
            return Err(into_response(chat_common::errors::AppError::validation(
                chat_common::error_codes::conv::INVALID_ROLE,
                format!("未知的角色：{other}"),
            )))
        }
    };

    match deps
        .set_role
        .execute(
            &authed.claims.user_id,
            &ConversationId::new(conversation_id),
            &UserId::new(user_id),
            role,
        )
        .await
    {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(into_response(e)),
    }
}
