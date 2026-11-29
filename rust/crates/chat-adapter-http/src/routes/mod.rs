//! HTTP 路由。按业务模块分组。

pub mod conversation;
pub mod file;
pub mod friendship;
pub mod identity;
pub mod message;
pub mod preference;
pub mod presence;

use axum::Router;

use crate::deps::AppDeps;

/// 把各模块的路由拼成一个。新增模块时在这里加一行。
pub fn api_routes() -> Router<AppDeps> {
    Router::new()
        .merge(identity::router())
        .merge(conversation::router())
        .merge(message::router())
        .merge(presence::router())
        .merge(friendship::router())
        .merge(file::router())
        .merge(preference::router())
}
