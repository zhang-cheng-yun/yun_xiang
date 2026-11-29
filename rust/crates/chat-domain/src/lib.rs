//! 纯业务规则。
//!
//! 这一层不依赖任何存储、网络、时钟的实现。它只有函数和数据结构，
//! 给定输入就能算出输出。
//!
//! 依赖方向由 Cargo 强制：`chat-domain` 只依赖 `chat-common`（配置和错误）
//! 和两个纯计算 crate（`serde`、`regex`）。它物理上不可能打开数据库或发
//! HTTP 请求——这比 Python 版的 import-linter 检查更硬。

pub mod attachment;
pub mod conversation;
pub mod friendship;
pub mod identity;
pub mod interaction;
pub mod messaging;
pub mod preference;
pub mod presence;
pub mod richtext;
pub mod shared;

pub use richtext::plain_text::plain_text_of;
