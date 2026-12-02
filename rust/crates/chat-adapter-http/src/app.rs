//! axum 应用装配。
//!
//! 为什么单独一个文件：它是唯一允许「看到全部路由」的地方。路由模块之间
//! 互不依赖，由这里拼起来。

use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Extension, Json, Router};
use chat_common::Config;
use tower_http::services::{ServeDir, ServeFile};

use crate::auth::AuthContext;
use crate::deps::AppDeps;
use crate::routes;
use crate::ws;

/// 服务版本，出现在 `GET /health` 的响应里。
///
/// 从 `Cargo.toml` 的 `version` 读（`chat-adapter-http` 用
/// `version.workspace = true`，所以实际是 workspace 的版本）。
///
/// **不要改成硬编码的字符串**——之前这里写的是 `"0.1.0"`，导致
/// 把 workspace 版本提到 0.2.0 之后 `/health` 仍然返回 0.1.0，
/// 排查了半天才发现是常量没跟着变。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// 建应用。
pub fn create_app(deps: AppDeps) -> Router {
    let config = deps.config.clone();

    // 上传的请求体上限放开到「附件上限 + 一点余量」：具体的大小检查在
    // application 层做，这里只是不让 axum 提前拒绝。
    let body_limit = config.limits.attachment_bytes as usize + 1024 * 1024;

    // 把事件总线接到 WebSocket 推送。只装一次：重复装会有多份转发。
    ws::install_realtime(deps.events.clone(), deps.connections.clone());

    let mut app = Router::new()
        .route("/health", get(health))
        .merge(routes::api_routes())
        .merge(ws::router())
        .layer(Extension(AuthContext {
            verify_token: deps.verify_token.clone(),
        }))
        .layer(DefaultBodyLimit::max(body_limit))
        .with_state(deps);

    // 前端静态文件。必须放在 API 路由之后：axum 的 fallback 会吃掉后面
    // 注册的路由。
    if config.web_dir.is_dir() {
        let index = config.web_dir.join("index.html");
        app = app.fallback_service(ServeDir::new(&config.web_dir).fallback(ServeFile::new(index)));
    }

    app
}

async fn health() -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::OK,
        Json(serde_json::json!({ "ok": true, "version": VERSION })),
    )
}

/// 供测试用：拿一份最小的配置。
pub fn test_config(data_dir: impl Into<std::path::PathBuf>) -> Config {
    let dir = data_dir.into();
    Config {
        data_dir: dir.clone(),
        database_url: format!("sqlite://{}", dir.join("chat.db").display()),
        host: "127.0.0.1".to_string(),
        port: 0,
        log_level: "INFO".to_string(),
        token_ttl_seconds: 86_400,
        agent_token_ttl_seconds: 31_536_000,
        limits: chat_common::Limits::default(),
        allow_open_registration: true,
        web_dir: dir.join("web"),
    }
}
