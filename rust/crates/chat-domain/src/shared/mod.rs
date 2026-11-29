//! 跨模块共享的最小值对象。
//!
//! 为什么允许这个模块存在
//! ----------------------
//! 领域层有七个模块，它们之间不允许互相依赖。但有些标识符每个模块都要用：
//! 「某条消息属于哪个会话」「谁发的」。如果每个模块各定义一个自己的 ID 类型，
//! 应用层收到时就要来回转换，而且类型检查器看不出它们其实是同一个东西。
//!
//! 这里只放**标识符**和**跨模块传递的富内容结构**，不放任何规则。
//! 规则属于各自的模块。

pub mod ids;
pub mod rich;

pub use ids::{ConversationId, MessageId, Timestamp, TokenId, UserId};
pub use rich::{ActionSpec, ActionType, RichContent};
