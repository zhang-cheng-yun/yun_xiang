//! 好友用例。

pub mod services;

pub use services::{
    AcceptFriendRequest, FriendView, ListFriends, ListIncomingRequests, ListOutgoingRequests,
    RejectFriendRequest, RemoveFriend, RequestView, SendFriendRequest, WithdrawFriendRequest,
};
