//! 在线状态端点：标记已读、查已读位置。

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use chat_domain::shared::ConversationId;
use serde::Deserialize;
use serde_json::Value;

use crate::auth::Authed;
use crate::deps::AppDeps;
use crate::errors::into_response;
use crate::serializers::read_position_to_json;

type ApiResult = Result<Json<Value>, (StatusCode, Json<Value>)>;

pub fn router() -> Router<AppDeps> {
    Router::new()
        .route("/api/conversations/:id/read", post(mark_read))
        .route("/api/conversations/:id/reads", get(list_reads))
}

#[derive(Deserialize)]
struct MarkReadBody {
    seq: i64,
}

async fn mark_read(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(conversation_id): Path<String>,
    Json(body): Json<MarkReadBody>,
) -> ApiResult {
    match deps
        .mark_read
        .execute(
            &authed.claims.user_id,
            &ConversationId::new(conversation_id),
            body.seq,
        )
        .await
    {
        // 和 Python 版一致：扁平返回，不包一层 position
        Ok(position) => Ok(Json(read_position_to_json(&position))),
        Err(e) => Err(into_response(e)),
    }
}

async fn list_reads(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(conversation_id): Path<String>,
) -> ApiResult {
    match deps
        .get_read_positions
        .execute(
            &authed.claims.user_id,
            &ConversationId::new(conversation_id),
        )
        .await
    {
        // 字段名是 reads（不是 positions），且每项不含 conversation_id——
        // 因为整个请求已经限定了会话，重复输出是浪费。
        Ok(positions) => Ok(Json(serde_json::json!({
            "reads": positions.iter().map(|p| serde_json::json!({
                "user_id": p.user_id.as_str(),
                "last_read_seq": p.last_read_seq,
                "updated_at": p.updated_at.as_millis(),
            })).collect::<Vec<_>>(),
        }))),
        Err(e) => Err(into_response(e)),
    }
}
