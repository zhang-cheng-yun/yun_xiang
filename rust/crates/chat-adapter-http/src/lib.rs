//! HTTP 接入（axum）。

pub mod app;
pub mod auth;
pub mod connection_registry;
pub mod deps;
pub mod errors;
pub mod payloads;
pub mod routes;
pub mod serializers;
pub mod throttle;
pub mod ws;

pub use app::{create_app, VERSION};
pub use auth::{AuthContext, Authed};
pub use connection_registry::ConnectionRegistry;
pub use deps::AppDeps;
pub use errors::{into_response, status_for};
