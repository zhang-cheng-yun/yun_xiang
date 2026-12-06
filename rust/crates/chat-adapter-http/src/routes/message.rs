//! 消息端点。
//!
//! 支持三种消息：文本（含分段）、富消息、图片。富消息会先经过
//! `PrepareRichMessage` 净化，再作为消息体入库。

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use chat_common::error_codes::{msg as msg_codes, rich as rich_codes};
use chat_common::errors::AppError;
use chat_domain::interaction::models::ActionRequest;
use chat_domain::messaging::{MessageDraft, MessageKind, MessageSegment, StateScope};
use chat_domain::shared::{ConversationId, MessageId};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::auth::Authed;
use crate::deps::AppDeps;
use crate::errors::into_response;
use crate::serializers::message_to_json;

type ApiResult = Result<Json<Value>, (StatusCode, Json<Value>)>;

/// `rich/prepare` 单独收紧 body 上限。
///
/// 全局上限是「附件上限 + 1MB」（默认 51MB），对只做 HTML/CSS 净化的接口
/// 来说太大了：`Json<T>` 会先把整个 body 读进内存，净化本身还要再跑一遍
/// html5ever + CSS 词法分析。64KB HTML + 32KB CSS 加上 JSON 转义开销，
/// 256KB 绰绰有余。
const RICH_PREPARE_BODY_LIMIT: usize = 256 * 1024;

pub fn router() -> Router<AppDeps> {
    Router::new()
        .route("/api/conversations/:id/messages", get(list).post(send))
        .route(
            "/api/messages/rich/prepare",
            post(prepare_rich).layer(DefaultBodyLimit::max(RICH_PREPARE_BODY_LIMIT)),
        )
        .route("/api/messages/:id", get(detail))
        .route("/api/messages/:id/state", get(get_state).post(dispatch))
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    after_seq: i64,
    /// 往前翻：只取 seq 严格小于它的消息。
    ///
    /// 不传就是原来的「往后增量」语义。传了就走「取最近的 N 条」，
    /// 客户端首次进群时用它拉最新的一页——否则会拿到最早的一页。
    #[serde(default)]
    before_seq: Option<i64>,
    #[serde(default = "default_limit")]
    limit: i64,
}

fn default_limit() -> i64 {
    50
}

async fn list(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(conversation_id): Path<String>,
    Query(query): Query<ListQuery>,
) -> ApiResult {
    match deps
        .list_history
        .execute(
            &authed.claims.user_id,
            &ConversationId::new(conversation_id),
            query.after_seq,
            query.before_seq,
            query.limit,
        )
        .await
    {
        // 历史接口不内联图片：一页 50 条如果每条都带几百 KB 的 base64，
        // 响应会变成十几 MB。
        Ok(views) => Ok(Json(serde_json::json!({
            "messages": views.iter().map(|v| {
                message_to_json(&v.message, v.state.as_ref(), None)
            }).collect::<Vec<_>>(),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

#[derive(Deserialize)]
struct SegmentIn {
    text: String,
    #[serde(default)]
    delay_ms: i64,
}

#[derive(Deserialize)]
struct RichIn {
    html: String,
    #[serde(default)]
    css: String,
    #[serde(default)]
    actions: Vec<Map<String, Value>>,
}

#[derive(Deserialize)]
struct SendBody {
    #[serde(default)]
    id: Option<String>,
    #[serde(default = "default_kind")]
    kind: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    segments: Option<Vec<SegmentIn>>,
    #[serde(default)]
    rich: Option<RichIn>,
    #[serde(default)]
    file_id: Option<String>,
    #[serde(default = "default_scope")]
    state_scope: String,
    #[serde(default)]
    reply_to: Option<String>,
}

fn default_kind() -> String {
    "text".to_string()
}

fn default_scope() -> String {
    "per_user".to_string()
}

async fn send(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(conversation_id): Path<String>,
    Json(body): Json<SendBody>,
) -> ApiResult {
    let scope = if body.state_scope == "shared" {
        StateScope::Shared
    } else {
        StateScope::PerUser
    };
    let reply_to = body.reply_to.as_ref().map(MessageId::new);

    let draft = match body.kind.as_str() {
        "rich" => {
            // 富消息要单独看 scope：可以给 agent 发「只能发文本」的 token。
            authed.ensure_can_send_rich()?;
            let Some(rich) = body.rich else {
                return Err(into_response(AppError::validation(
                    rich_codes::INVALID,
                    "富消息缺少 rich 字段",
                )));
            };
            let actions = Value::Array(rich.actions.into_iter().map(Value::Object).collect());
            let content =
                match deps
                    .prepare_rich_message
                    .execute(&rich.html, Some(&rich.css), Some(&actions))
                {
                    Ok(c) => c,
                    Err(e) => return Err(into_response(e)),
                };
            MessageDraft {
                kind: MessageKind::Rich,
                rich: Some(content),
                state_scope: scope,
                reply_to,
                ..MessageDraft::new(MessageKind::Rich)
            }
        }
        "image" => MessageDraft {
            kind: MessageKind::Image,
            file_id: body.file_id,
            state_scope: scope,
            reply_to,
            ..MessageDraft::new(MessageKind::Image)
        },
        _ => {
            let segments = body
                .segments
                .unwrap_or_default()
                .into_iter()
                .map(|s| MessageSegment {
                    text: s.text,
                    delay_ms: s.delay_ms,
                })
                .collect();
            MessageDraft {
                kind: MessageKind::Text,
                body: body.text,
                segments,
                state_scope: scope,
                reply_to,
                ..MessageDraft::new(MessageKind::Text)
            }
        }
    };

    match deps
        .send_message
        .execute(
            &authed.claims.user_id,
            &ConversationId::new(conversation_id),
            draft,
            body.id.map(MessageId::new),
        )
        .await
    {
        Ok(message) => Ok(Json(serde_json::json!({
            "message": message_to_json(&message, None, None),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

/// 预先净化富消息，不落库。
///
/// ## 为什么要鉴权
///
/// 这个接口不做任何写操作，看起来「无害」，但它跑的是全仓库最重的两条
/// 净化链路（html5ever + CSS 词法分析）。不鉴权的话，任何人都能拿它当
/// 免费的 CPU 消耗器；再叠加 body 上限，还能顺带打内存。
///
/// 鉴权之后至少要先有账号，配合登录限速，成本就上来了。
async fn prepare_rich(
    State(deps): State<AppDeps>,
    _authed: Authed,
    Json(rich): Json<RichIn>,
) -> ApiResult {
    let actions = Value::Array(rich.actions.into_iter().map(Value::Object).collect());
    match deps
        .prepare_rich_message
        .execute(&rich.html, Some(&rich.css), Some(&actions))
    {
        Ok(content) => Ok(Json(serde_json::json!({
            "html": content.html,
            "css": content.css,
            "actions": content.actions.iter().map(|a| serde_json::json!({
                "type": a.action_type.as_str(),
                "selector": a.selector,
                "id_attr": a.id_attr,
            })).collect::<Vec<_>>(),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn detail(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(message_id): Path<String>,
) -> ApiResult {
    match deps
        .get_message
        .execute(&authed.claims.user_id, &MessageId::new(message_id))
        .await
    {
        Ok(view) => Ok(Json(serde_json::json!({
            "message": message_to_json(&view.message, view.state.as_ref(), None),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

async fn get_state(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(message_id): Path<String>,
) -> ApiResult {
    match deps
        .get_message_state
        .execute(&authed.claims.user_id, &MessageId::new(message_id))
        .await
    {
        // 没操作过时 state 是 null。
        //
        // 返回的是**数据本体**，不是 {message_id, scope_key, data, updated_at}
        // 那一整条记录——请求路径里已经有 message_id 了，再输出一遍是浪费。
        // `scope_key` 由服务端按 state_scope 算出来，客户端不需要知道。
        Ok(state) => Ok(Json(serde_json::json!({
            "state": state.as_ref().map(|s| s.data.clone()),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

#[derive(Deserialize)]
struct ActionIn {
    action: String,
    #[serde(default)]
    payload: Map<String, Value>,
}

async fn dispatch(
    State(deps): State<AppDeps>,
    authed: Authed,
    Path(message_id): Path<String>,
    Json(body): Json<ActionIn>,
) -> ApiResult {
    let request = ActionRequest::new(body.action, body.payload);
    match deps
        .dispatch_action
        .execute(&authed.claims.user_id, &MessageId::new(message_id), request)
        .await
    {
        Ok(result) => Ok(Json(serde_json::json!({
            "state": result.state.data,
            "scope_key": result.state.scope_key,
            "updated_at": result.state.updated_at.as_millis(),
        }))),
        Err(e) => Err(into_response(e)),
    }
}

/// 让编译期确认 `msg_codes` 被用到（错误码在应用层抛，这里只引用）。
#[allow(dead_code)]
fn _touch(_: &'static str) -> &'static str {
    msg_codes::NOT_FOUND
}
