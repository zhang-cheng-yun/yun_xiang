//! 好友关系：数据形状和校验规则。

pub mod models;
pub mod rules;

pub use models::{FriendRequest, Friendship, RequestStatus};
pub use rules::{validate_message, validate_target, MESSAGE_MAX};
