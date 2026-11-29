//! 在线状态用例：标记已读、广播「正在输入」、查已读位置。

pub mod services;

pub use services::{GetReadPositions, MarkRead, SendTyping};
