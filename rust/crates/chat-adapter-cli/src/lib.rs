//! `chat` 命令行工具。
//!
//! ## 为什么 CLI 是 AI 的主通道
//!
//! Codex、DSH 这类 agent 有 shell 能力。让它跑一条
//! `chat msg send --text "..."`，比让它拼一个 HTTP 请求、处理 JSON 引号
//! 转义、管理认证头要容易得多。
//!
//! ## 和 HTTP 的关系
//!
//! CLI 和 HTTP 共用同一批应用层用例（在服务端），所以能力一定对等。
//! CLI 本身只是「拼请求 + 解析响应 + 翻译退出码」。
//!
//! ## 认证
//!
//! 每条命令接受 `--token`，也接受环境变量 `CHAT_TOKEN`。token 由
//! `chat login` 打印出来，调用方自己保存。

pub mod bridge;
pub mod cli;
pub mod client;
pub mod commands;
pub mod output;

pub use cli::{Cli, Command};
pub use client::ApiClient;
pub use output::{emit, exit_code_for};
