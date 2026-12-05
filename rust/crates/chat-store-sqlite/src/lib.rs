//! SQLite 实现（sqlx）。生产用。
//!
//! ## 和 Python 版共用同一个数据库文件
//!
//! schema 一字不改地照抄 `capability/implementations/sqlite/database.py`。
//! 这是迁移的前提：切换实现时不需要导数据，两种实现可以交替启动。
//!
//! ## 并发
//!
//! 靠两点：
//!
//! 1. `PRAGMA journal_mode = WAL` 允许读写同时进行。
//! 2. 需要原子性的地方（分配消息序号）用 `BEGIN IMMEDIATE`。
//!
//! ## 为什么用连接池而不是每次新建连接
//!
//! Python 版每次操作新建连接，理由是 `sqlite3.Connection` 绑定线程、跨线程
//! 用会报错。Rust 这边 sqlx 的连接池本来就处理了线程安全，新建连接反而要
//! 重复执行 `PRAGMA foreign_keys = ON`，容易漏。所以用池。

pub mod conversation_hide_store;
pub mod conversation_store;
pub mod database;
pub mod file_store;
pub mod friend_request_store;
pub mod friendship_store;
pub mod grant_store;
pub mod message_store;
pub mod preference_store;
pub mod read_store;
pub mod state_store;
pub mod token_store;
pub mod user_store;

pub use database::{Database, SCHEMA};
