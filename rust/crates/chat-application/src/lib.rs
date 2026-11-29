//! 用例编排。
//!
//! 这一层把「领域规则」和「能力接口」拼起来：查存储 → 调规则 → 写存储 →
//! 发事件。它自己不实现任何业务判断（那在 `chat-domain`），也不碰具体
//! 存储（那在 `chat-store-*`）。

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

pub use shared::{active_member_ids, require_active, require_conversation, require_membership};
