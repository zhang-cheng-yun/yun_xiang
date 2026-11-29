//! 消息模块：数据形状和规则。

pub mod models;
pub mod rules;

pub use models::{Message, MessageDraft, MessageKind, MessageSegment, StateScope};
