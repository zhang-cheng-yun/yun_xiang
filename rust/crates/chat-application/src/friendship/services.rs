//! 好友用例。
//!
//! ## 状态机
//!
//! ```text
//! 无关系 --发申请--> pending
//! pending --同意--> accepted（同时建立双向好友关系）
//! pending --拒绝--> rejected
//! pending --撤回--> withdrawn
//! rejected/withdrawn --再申请--> pending
//! 好友 --删除--> 无关系
//! ```
//!
//! 同一对用户只有一条申请记录（按 from→to 唯一）。被拒后再申请会把这条记录
//! 重置成 pending，而不是插入新行。
//!
//! ## 为什么「同意」要同时做两件事
//!
//! 把申请置为 accepted，并在同一个调用里建立双向好友关系。如果分成两步
//! （先 accepted、再 add），中间失败会留下「申请已同意但不是好友」的
//! 不一致状态。

use std::sync::Arc;

use chat_capability::{
    Clock, Event, EventBus, FriendRequestStore, FriendshipStore, IdGenerator, UserStore,
};
use chat_common::error_codes::friend;
use chat_common::errors::{AppError, Result};
use chat_domain::friendship::FriendRequest;
use chat_domain::friendship::{validate_message, validate_target, Friendship, RequestStatus};
use chat_domain::identity::User;
use chat_domain::shared::{Timestamp, UserId};

#[derive(Debug, Clone)]
pub struct FriendView {
    pub user: User,
    pub since: Timestamp,
}

#[derive(Debug, Clone)]
pub struct RequestView {
    pub request: FriendRequest,
    /// 对收到的人来说是发送者，对发出的人来说是接收者。
    pub other: User,
}

pub struct ListFriends {
    friends: Arc<dyn FriendshipStore>,
    users: Arc<dyn UserStore>,
}

impl ListFriends {
    pub fn new(friends: Arc<dyn FriendshipStore>, users: Arc<dyn UserStore>) -> Self {
        Self { friends, users }
    }

    pub async fn execute(&self, actor_id: &UserId) -> Result<Vec<FriendView>> {
        let edges = self.friends.list_friends(actor_id).await?;
        let mut views = Vec::with_capacity(edges.len());
        for edge in edges {
            if let Some(user) = self.users.get_by_id(&edge.friend_id).await? {
                views.push(FriendView {
                    user,
                    since: edge.created_at,
                });
            }
        }
        Ok(views)
    }
}

pub struct ListIncomingRequests {
    requests: Arc<dyn FriendRequestStore>,
    users: Arc<dyn UserStore>,
}

impl ListIncomingRequests {
    pub fn new(requests: Arc<dyn FriendRequestStore>, users: Arc<dyn UserStore>) -> Self {
        Self { requests, users }
    }

    pub async fn execute(&self, actor_id: &UserId) -> Result<Vec<RequestView>> {
        let list = self.requests.list_incoming(actor_id).await?;
        let mut views = Vec::with_capacity(list.len());
        for request in list {
            if let Some(sender) = self.users.get_by_id(&request.from_user_id).await? {
                views.push(RequestView {
                    request,
                    other: sender,
                });
            }
        }
        Ok(views)
    }
}

pub struct ListOutgoingRequests {
    requests: Arc<dyn FriendRequestStore>,
    users: Arc<dyn UserStore>,
}

impl ListOutgoingRequests {
    pub fn new(requests: Arc<dyn FriendRequestStore>, users: Arc<dyn UserStore>) -> Self {
        Self { requests, users }
    }

    pub async fn execute(&self, actor_id: &UserId) -> Result<Vec<RequestView>> {
        let list = self.requests.list_outgoing(actor_id).await?;
        let mut views = Vec::with_capacity(list.len());
        for request in list {
            if let Some(target) = self.users.get_by_id(&request.to_user_id).await? {
                views.push(RequestView {
                    request,
                    other: target,
                });
            }
        }
        Ok(views)
    }
}

pub struct SendFriendRequest {
    requests: Arc<dyn FriendRequestStore>,
    friends: Arc<dyn FriendshipStore>,
    users: Arc<dyn UserStore>,
    clock: Arc<dyn Clock>,
    events: Arc<dyn EventBus>,
    ids: Arc<dyn IdGenerator>,
}

impl SendFriendRequest {
    pub fn new(
        requests: Arc<dyn FriendRequestStore>,
        friends: Arc<dyn FriendshipStore>,
        users: Arc<dyn UserStore>,
        clock: Arc<dyn Clock>,
        events: Arc<dyn EventBus>,
        ids: Arc<dyn IdGenerator>,
    ) -> Self {
        Self {
            requests,
            friends,
            users,
            clock,
            events,
            ids,
        }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        target_id: &UserId,
        message: Option<&str>,
    ) -> Result<FriendRequest> {
        validate_target(actor_id, target_id)?;
        let cleaned = validate_message(message)?;

        if self.users.get_by_id(target_id).await?.is_none() {
            return Err(AppError::not_found(
                chat_common::error_codes::user::NOT_FOUND,
                "用户不存在",
            ));
        }

        if self.friends.are_friends(actor_id, target_id).await? {
            return Err(AppError::conflict(
                friend::ALREADY_FRIENDS,
                "你们已经是好友了",
            ));
        }

        if let Some(existing) = self.requests.find_between(actor_id, target_id).await? {
            if existing.status.is_pending() {
                return Err(AppError::conflict(
                    friend::REQUEST_EXISTS,
                    "已经发过申请了，等对方处理",
                ));
            }
        }

        let request = self
            .requests
            .upsert(
                &self.ids.generate(),
                actor_id,
                target_id,
                cleaned.as_deref(),
                self.clock.now(),
            )
            .await?;

        if let Some(actor) = self.users.get_by_id(actor_id).await? {
            self.events.publish(Event::FriendRequestReceived {
                recipient_ids: vec![target_id.clone()],
                request: request.clone(),
                sender: actor,
            });
        }

        Ok(request)
    }
}

pub struct AcceptFriendRequest {
    requests: Arc<dyn FriendRequestStore>,
    friends: Arc<dyn FriendshipStore>,
    users: Arc<dyn UserStore>,
    clock: Arc<dyn Clock>,
    events: Arc<dyn EventBus>,
}

impl AcceptFriendRequest {
    pub fn new(
        requests: Arc<dyn FriendRequestStore>,
        friends: Arc<dyn FriendshipStore>,
        users: Arc<dyn UserStore>,
        clock: Arc<dyn Clock>,
        events: Arc<dyn EventBus>,
    ) -> Self {
        Self {
            requests,
            friends,
            users,
            clock,
            events,
        }
    }

    pub async fn execute(&self, actor_id: &UserId, request_id: &str) -> Result<Friendship> {
        let request = self.require_pending(request_id).await?;

        if request.to_user_id != *actor_id {
            return Err(AppError::forbidden(
                friend::NOT_RECIPIENT,
                "这条申请不是发给你的",
            ));
        }

        let now = self.clock.now();
        self.requests
            .set_status(request_id, RequestStatus::Accepted, now)
            .await?;
        self.friends
            .add(&request.from_user_id, &request.to_user_id, now)
            .await?;

        if let Some(actor) = self.users.get_by_id(actor_id).await? {
            let friendship = Friendship {
                user_id: request.to_user_id.clone(),
                friend_id: request.from_user_id.clone(),
                created_at: now,
            };
            self.events.publish(Event::FriendRequestAccepted {
                recipient_ids: vec![request.from_user_id.clone()],
                request_id: request_id.to_string(),
                friendship: friendship.clone(),
                friend: actor,
            });
        }

        Ok(Friendship {
            user_id: request.to_user_id,
            friend_id: request.from_user_id,
            created_at: now,
        })
    }

    async fn require_pending(&self, request_id: &str) -> Result<FriendRequest> {
        let request = match self.requests.get(request_id).await? {
            Some(r) => r,
            None => return Err(AppError::not_found(friend::REQUEST_NOT_FOUND, "申请不存在")),
        };
        if !request.status.is_pending() {
            return Err(AppError::conflict(
                friend::REQUEST_NOT_PENDING,
                "这条申请已经处理过了",
            ));
        }
        Ok(request)
    }
}

pub struct RejectFriendRequest {
    requests: Arc<dyn FriendRequestStore>,
    clock: Arc<dyn Clock>,
    events: Arc<dyn EventBus>,
}

impl RejectFriendRequest {
    pub fn new(
        requests: Arc<dyn FriendRequestStore>,
        clock: Arc<dyn Clock>,
        events: Arc<dyn EventBus>,
    ) -> Self {
        Self {
            requests,
            clock,
            events,
        }
    }

    pub async fn execute(&self, actor_id: &UserId, request_id: &str) -> Result<FriendRequest> {
        let request = match self.requests.get(request_id).await? {
            Some(r) => r,
            None => return Err(AppError::not_found(friend::REQUEST_NOT_FOUND, "申请不存在")),
        };
        if request.to_user_id != *actor_id {
            return Err(AppError::forbidden(
                friend::NOT_RECIPIENT,
                "这条申请不是发给你的",
            ));
        }
        if !request.status.is_pending() {
            return Err(AppError::conflict(
                friend::REQUEST_NOT_PENDING,
                "这条申请已经处理过了",
            ));
        }

        let updated = self
            .requests
            .set_status(request_id, RequestStatus::Rejected, self.clock.now())
            .await?;

        self.events.publish(Event::FriendRequestRejected {
            recipient_ids: vec![request.from_user_id],
            request_id: request_id.to_string(),
        });

        Ok(updated)
    }
}

pub struct WithdrawFriendRequest {
    requests: Arc<dyn FriendRequestStore>,
    clock: Arc<dyn Clock>,
}

impl WithdrawFriendRequest {
    pub fn new(requests: Arc<dyn FriendRequestStore>, clock: Arc<dyn Clock>) -> Self {
        Self { requests, clock }
    }

    pub async fn execute(&self, actor_id: &UserId, request_id: &str) -> Result<FriendRequest> {
        let request = match self.requests.get(request_id).await? {
            Some(r) => r,
            None => return Err(AppError::not_found(friend::REQUEST_NOT_FOUND, "申请不存在")),
        };
        if request.from_user_id != *actor_id {
            return Err(AppError::forbidden(
                friend::NOT_SENDER,
                "只有发起方可以撤回",
            ));
        }
        if !request.status.is_pending() {
            return Err(AppError::conflict(
                friend::REQUEST_NOT_PENDING,
                "这条申请已经处理过了",
            ));
        }
        self.requests
            .set_status(request_id, RequestStatus::Withdrawn, self.clock.now())
            .await
    }
}

pub struct RemoveFriend {
    friends: Arc<dyn FriendshipStore>,
    events: Arc<dyn EventBus>,
}

impl RemoveFriend {
    pub fn new(friends: Arc<dyn FriendshipStore>, events: Arc<dyn EventBus>) -> Self {
        Self { friends, events }
    }

    pub async fn execute(&self, actor_id: &UserId, friend_id: &UserId) -> Result<()> {
        self.friends.remove(actor_id, friend_id).await?;
        self.events.publish(Event::FriendRemoved {
            recipient_ids: vec![friend_id.clone()],
            user_id: actor_id.clone(),
        });
        Ok(())
    }
}
