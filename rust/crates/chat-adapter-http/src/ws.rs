//! WebSocket 端点与实时推送装配。
//!
//! ## 和 Python 版的区别
//!
//! Python 版的 `EventBus.publish` 是同步的（可能在任意线程里跑），
//! `WebSocket.send_json` 只能在事件循环里调，所以它要用
//! `loop.call_soon_threadsafe` 把消息塞进 `asyncio.Queue`。
//!
//! Rust 这边 `tokio::broadcast` 本身就是异步友好的：`publish` 只是往
//! channel 里丢一份，订阅端在异步任务里 `recv().await`。所以不需要那层
//! 线程安全的绕行——`install_realtime` 直接 `tokio::spawn` 一个循环即可。
//!
//! ## 推送范围
//!
//! 事件自带收件人列表（会话事件是 `member_ids`，好友事件是
//! `recipient_ids`）。直接按它推给这些用户的全部连接，不需要维护
//! 「谁订阅了哪个会话」这张表。

use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use chat_capability::{Event, EventBus};
use chat_common::error_codes::{auth, ws as ws_codes};
use chat_domain::shared::{ConversationId, UserId};
use serde_json::{json, Value};

use crate::connection_registry::ConnectionRegistry;
use crate::deps::AppDeps;
use crate::payloads::{event_to_payload, recipients};

pub fn router() -> Router<AppDeps> {
    Router::new().route("/api/ws", get(upgrade))
}

async fn upgrade(ws: WebSocketUpgrade, State(deps): State<AppDeps>) -> Response {
    ws.on_upgrade(move |socket| handle(socket, deps))
}

async fn handle(mut socket: WebSocket, deps: AppDeps) {
    // ---- 认证：第一条消息必须是 {"type":"auth","token":"..."} ----
    let claims = match authenticate(&mut socket, &deps).await {
        Some(claims) => claims,
        None => return,
    };

    let user_id = claims.user_id.clone();
    let Some((connection, mut outgoing)) = deps.connections.register(&user_id) else {
        // 连接数超限：告诉客户端原因再关，别让它一直重连猜。
        let _ = send_json(
            &mut socket,
            &json!({ "type": "error", "code": ws_codes::TOO_MANY_CONNECTIONS }),
        )
        .await;
        let _ = socket.send(WsMessage::Close(None)).await;
        return;
    };

    if send_json(
        &mut socket,
        &json!({ "type": "ready", "user_id": user_id.as_str() }),
    )
    .await
    .is_err()
    {
        deps.connections.unregister(&user_id, &connection);
        return;
    }

    // ---- 双向循环 ----
    //
    // 两个来源：客户端发来的消息、事件总线推来的消息。`select!` 同时等。
    loop {
        tokio::select! {
            // 服务端推送
            payload = outgoing.recv() => {
                match payload {
                    Some(payload) => {
                        if send_json(&mut socket, &payload).await.is_err() {
                            break;
                        }
                    }
                    // 发件端被丢弃（注册表清理死连接时会发生）
                    None => break,
                }
            }

            // 客户端消息
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(WsMessage::Text(text))) => {
                        let payload: Value = match serde_json::from_str(&text) {
                            Ok(v) => v,
                            // 协议错误不该断开连接：客户端可能只是想发点别的
                            Err(_) => continue,
                        };
                        if handle_incoming(&deps, &user_id, &payload, &mut socket)
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Some(Ok(WsMessage::Close(_))) | None => break,
                    // Ping/Pong/Binary 由 axum 自己处理，这里忽略
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
        }
    }

    deps.connections.unregister(&user_id, &connection);
}

/// 等第一条（认证）消息最多多久。
///
/// 握手阶段一律返回 101（WebSocket 协议限制，带不了 Authorization 头），
/// 所以任何人都能建连接。没有这个超时的话，只握手不说话就能一直占着一个
/// 任务和一对 fd——几千条就能把服务拖垮，而且连认证包都不用发。
const AUTH_TIMEOUT: Duration = Duration::from_secs(10);

/// 第一条消息必须是认证消息。
///
/// 为什么认证走「第一条消息」而不是 URL 查询参数：
/// URL 里的 token 会进浏览器历史、服务器访问日志、反向代理日志。
/// 放在第一条消息里，只有两端知道。
async fn authenticate(
    socket: &mut WebSocket,
    deps: &AppDeps,
) -> Option<chat_domain::identity::TokenClaims> {
    let first = match tokio::time::timeout(AUTH_TIMEOUT, socket.recv()).await {
        Ok(Some(Ok(WsMessage::Text(text)))) => serde_json::from_str::<Value>(&text).ok(),
        // 超时、对端直接关、发了个非文本帧：都当成「没拿到 token」
        _ => None,
    };

    let token = first
        .as_ref()
        .and_then(|v| v.get("token"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());

    let Some(token) = token else {
        let _ = send_json(
            socket,
            &json!({ "type": "error", "code": auth::TOKEN_MISSING }),
        )
        .await;
        let _ = socket.send(WsMessage::Close(None)).await;
        return None;
    };

    match deps.verify_token.execute(token).await {
        Ok(claims) => Some(claims),
        Err(_) => {
            let _ = send_json(
                socket,
                &json!({ "type": "error", "code": auth::TOKEN_INVALID }),
            )
            .await;
            let _ = socket.send(WsMessage::Close(None)).await;
            None
        }
    }
}

async fn handle_incoming(
    deps: &AppDeps,
    user_id: &UserId,
    payload: &Value,
    socket: &mut WebSocket,
) -> Result<(), ()> {
    let kind = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");

    match kind {
        "ping" => {
            send_json(socket, &json!({ "type": "pong" })).await?;
        }
        "typing" => {
            if let Some(conversation_id) = payload
                .get("conversation_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                // 不是成员的会话、已解散的会话等错误都静默忽略：
                // typing 是尽力而为的提示，报错没有意义。
                let _ = deps
                    .send_typing
                    .execute(user_id, &ConversationId::new(conversation_id))
                    .await;
            }
        }
        _ => {}
    }

    Ok(())
}

async fn send_json(socket: &mut WebSocket, payload: &Value) -> Result<(), ()> {
    let text = serde_json::to_string(payload).map_err(|_| ())?;
    socket.send(WsMessage::Text(text)).await.map_err(|_| ())
}

/// 把事件总线接到推送。
///
/// 在 `create_app` 里调用一次。它 `spawn` 一个后台任务，一直订阅下去。
///
/// 为什么不用「每个连接订阅一次总线」：那样 N 个连接就是 N 份事件副本，
/// 而且每个连接都要自己算「这个事件该不该发给我」。集中转发一次更省。
pub fn install_realtime(events: Arc<dyn EventBus>, connections: ConnectionRegistry) {
    let mut receiver = events.subscribe();

    tokio::spawn(async move {
        loop {
            match receiver.recv().await {
                Ok(event) => forward(&event, &connections),
                // 落下了事件（订阅者跟不上）：跳过继续，不中断推送。
                // 客户端靠 HTTP 拉历史补齐，真正的数据不会丢。
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("实时推送落后 {n} 条，客户端需要拉历史补齐");
                }
                // 总线关掉了（进程退出），结束任务
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

fn forward(event: &Event, connections: &ConnectionRegistry) {
    // 实时推送是单条消息，图片内联不会让流量爆炸。
    //
    // 这里传 `None` 而不是内联 base64：内联需要读文件，是异步操作，而
    // `forward` 是同步的。客户端收到 `image_url` 后自己去取——多一个请求，
    // 但代码简单且不会因为读文件失败而丢掉整条消息。
    let Some(payload) = event_to_payload(event, None) else {
        return;
    };
    connections.send_to_users(recipients(event), &payload);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_builds_payload() {
        let connections = ConnectionRegistry::new();
        let user = UserId::new("u1");

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let (_conn, mut rx) = connections.register(&user).expect("注册成功");
            let event = Event::TypingStarted {
                conversation_id: ConversationId::new("c1"),
                member_ids: vec![user.clone()],
                user_id: user.clone(),
            };
            forward(&event, &connections);
            let payload = rx.recv().await.unwrap();
            assert_eq!(payload["type"], "typing");
        });
    }
}
