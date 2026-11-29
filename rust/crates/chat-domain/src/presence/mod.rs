//! 在线状态：已读位置与「正在输入」。

pub mod rules;

pub use rules::{advance, is_typing_expired, validate_seq, TYPING_TTL_SECONDS};
