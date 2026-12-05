//! 会话相关的用例。

pub mod services;

pub use services::{
    ConversationDetail, ConversationSummary, CreateConversation, DissolveConversation,
    GetConversation, HideConversation, HideMessages, InviteMember, KickMember, LeaveConversation,
    ListConversations, MemberView, RenameConversation, SetRole,
};
