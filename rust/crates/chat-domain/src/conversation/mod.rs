//! 会话模块：数据形状和权限判定。

pub mod models;
pub mod permissions;

pub use models::{
    Conversation, ConversationKind, HistoryVisibility, MemberRole, Membership, Visibility,
    DEFAULT_RICH_FREEZE_SECONDS, MAX_GROUP_MEMBERS, MIN_GROUP_MEMBERS,
};
