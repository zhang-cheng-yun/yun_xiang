//! 事件总线与事件类型。
//!
//! 为什么需要事件
//! --------------
//! `SendMessage` 用例落库后需要「通知实时网关推给在线用户」，但应用层不能
//! 依赖接入层。发布一个事件，由接入层订阅，两边就解耦了。
//!
//! 这也让「以后加 Webhook、加邮件通知」变成「新增一个订阅者」，而不是改
//! 发送方。
//!
//! ## 为什么用 enum 而不是 trait 继承
//!
//! Python 版用 `class MessageCreated(Event)` 这种继承。Rust 里等价的写法要
//! 给每个事件实现 trait，然后 `publish` 收 `&dyn Event`——但那样订阅方
//! 拿到 trait object 之后还要 `downcast` 才能读具体字段。
//!
//! 用 enum 之后，订阅方一个 `match` 就能处理所有事件，编译器还会在新增
//! 事件时提示「这个 match 没覆盖新分支」。

use std::sync::Arc;

use chat_domain::friendship::{FriendRequest, Friendship};
use chat_domain::identity::User;
use chat_domain::interaction::ActionEvent;
use chat_domain::messaging::Message;
use chat_domain::shared::{ConversationId, MessageId, UserId};
use serde_json::Value;
use tokio::sync::broadcast;

/// 所有会话内事件。
///
/// 每个都带 `conversation_id` 和 `member_ids`，因为绝大多数订阅者只关心
/// 「我所在会话发生的事」。`member_ids` 是事件发生时会话内的活跃成员，
/// 接入层拿它做推送，不必再查一次成员表。
#[derive(Debug, Clone)]
pub enum Event {
    MessageCreated {
        conversation_id: ConversationId,
        member_ids: Vec<UserId>,
        message: Message,
    },
    MessageStateChanged {
        conversation_id: ConversationId,
        member_ids: Vec<UserId>,
        message_id: MessageId,
        scope_key: String,
        state: Value,
    },
    ActionFired {
        conversation_id: ConversationId,
        member_ids: Vec<UserId>,
        action: ActionEvent,
    },
    MemberJoined {
        conversation_id: ConversationId,
        member_ids: Vec<UserId>,
        user_id: UserId,
    },
    MemberLeft {
        conversation_id: ConversationId,
        member_ids: Vec<UserId>,
        user_id: UserId,
    },
    ConversationDissolved {
        conversation_id: ConversationId,
        member_ids: Vec<UserId>,
    },
    /// 群名被改了。
    ///
    /// 为什么单独一个事件而不是复用别的事件：群名是会话列表和聊天页
    /// 顶栏上一直显示的东西，改完要让所有在线成员立刻看到新名字。
    /// 不发事件的话，其他人得等下次刷新会话列表才知道。
    ConversationRenamed {
        conversation_id: ConversationId,
        member_ids: Vec<UserId>,
        title: String,
    },
    /// 成员角色变了（含转让群主）。
    ///
    /// 单独一个事件而不是复用 `member.joined`：角色决定「谁能解散群、谁能
    /// 改群名」，客户端要立刻更新自己的按钮，不能等下次刷新。
    MemberRoleChanged {
        conversation_id: ConversationId,
        member_ids: Vec<UserId>,
        user_id: UserId,
        /// `"owner"` / `"admin"` / `"member"`
        role: String,
    },
    TypingStarted {
        conversation_id: ConversationId,
        member_ids: Vec<UserId>,
        user_id: UserId,
    },
    ReadUpdated {
        conversation_id: ConversationId,
        member_ids: Vec<UserId>,
        user_id: UserId,
        last_read_seq: i64,
    },
    // -----------------------------------------------------------------
    // 好友事件
    //
    // 它不属于任何会话，所以没有 conversation_id / member_ids，只有
    // recipient_ids（谁需要收到这个通知）。
    // -----------------------------------------------------------------
    FriendRequestReceived {
        recipient_ids: Vec<UserId>,
        request: FriendRequest,
        sender: User,
    },
    FriendRequestAccepted {
        recipient_ids: Vec<UserId>,
        request_id: String,
        friendship: Friendship,
        friend: User,
    },
    FriendRequestRejected {
        recipient_ids: Vec<UserId>,
        request_id: String,
    },
    FriendRemoved {
        recipient_ids: Vec<UserId>,
        user_id: UserId,
    },
}

impl Event {
    /// 事件名。用于日志和调试。
    pub fn name(&self) -> &'static str {
        match self {
            Self::MessageCreated { .. } => "message.created",
            Self::MessageStateChanged { .. } => "message.state_changed",
            Self::ActionFired { .. } => "action",
            Self::MemberJoined { .. } => "member.joined",
            Self::MemberLeft { .. } => "member.left",
            Self::ConversationDissolved { .. } => "conversation.dissolved",
            Self::ConversationRenamed { .. } => "conversation.renamed",
            Self::MemberRoleChanged { .. } => "member.role_changed",
            Self::TypingStarted { .. } => "typing",
            Self::ReadUpdated { .. } => "read.updated",
            Self::FriendRequestReceived { .. } => "friend.request_received",
            Self::FriendRequestAccepted { .. } => "friend.request_accepted",
            Self::FriendRequestRejected { .. } => "friend.request_rejected",
            Self::FriendRemoved { .. } => "friend.removed",
        }
    }
}

/// 事件总线。
///
/// 第一阶段是内存广播：`publish` 把事件丢进 `tokio::broadcast`，订阅者各自
/// 收一份。接口留好了，以后换成 Redis 或消息队列，上层不用改。
#[async_trait::async_trait]
pub trait EventBus: Send + Sync {
    /// 同步地把事件交给所有订阅者。
    ///
    /// 「同步」在这里的意思是：调用方不等待订阅者处理完。用 `broadcast`
    /// 是因为它天然支持多订阅者，且不会因为某个订阅者慢而阻塞发布方。
    ///
    /// 代价是**慢订阅者会丢事件**（channel 满了之后 `send` 返回错误）。
    /// 对实时推送来说这是可以接受的：丢一条 typing 提示无伤大雅，
    /// 而阻塞发布方会让整个发送消息的接口变慢。连接断开时客户端会重新
    /// 拉历史，真正的数据不会丢。
    fn publish(&self, event: Event);

    /// 订阅所有事件。返回的 receiver 收到后续每一条事件。
    ///
    /// 每个 WebSocket 连接调用一次。
    fn subscribe(&self) -> broadcast::Receiver<Event>;
}

/// 基于 `tokio::broadcast` 的实现。
pub struct BroadcastEventBus {
    sender: broadcast::Sender<Event>,
}

impl BroadcastEventBus {
    /// `capacity` 是每个订阅者的缓冲深度。
    ///
    /// 1024 条足够覆盖「客户端短暂卡顿」的场景；再大只会让内存占用变高，
    /// 因为订阅者跟不上时本来就会丢。
    pub fn new(capacity: usize) -> Self {
        let (sender, _) = broadcast::channel(capacity);
        Self { sender }
    }

    pub fn with_default_capacity() -> Self {
        Self::new(1024)
    }
}

impl EventBus for BroadcastEventBus {
    fn publish(&self, event: Event) {
        // 没有订阅者时 send 返回 Err。这是正常的（比如 CLI 模式下没有
        // WebSocket 连接），不该报错也不该 panic。
        let _ = self.sender.send(event);
    }

    fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.sender.subscribe()
    }
}

/// 供组合根使用的共享句柄。
pub type SharedEventBus = Arc<dyn EventBus>;

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_event() -> Event {
        Event::TypingStarted {
            conversation_id: ConversationId::new("c1"),
            member_ids: vec![UserId::new("u1")],
            user_id: UserId::new("u1"),
        }
    }

    #[test]
    fn event_names_match_python() {
        assert_eq!(sample_event().name(), "typing");
        assert_eq!(
            Event::ConversationDissolved {
                conversation_id: ConversationId::new("c1"),
                member_ids: vec![],
            }
            .name(),
            "conversation.dissolved"
        );
    }

    #[tokio::test]
    async fn publish_reaches_subscriber() {
        let bus = BroadcastEventBus::new(16);
        let mut rx = bus.subscribe();

        bus.publish(sample_event());
        let received = rx.recv().await.unwrap();
        assert_eq!(received.name(), "typing");
    }

    #[tokio::test]
    async fn multiple_subscribers_each_get_a_copy() {
        let bus = BroadcastEventBus::new(16);
        let mut a = bus.subscribe();
        let mut b = bus.subscribe();

        bus.publish(sample_event());
        assert_eq!(a.recv().await.unwrap().name(), "typing");
        assert_eq!(b.recv().await.unwrap().name(), "typing");
    }

    #[tokio::test]
    async fn publish_without_subscribers_does_not_panic() {
        let bus = BroadcastEventBus::new(16);
        bus.publish(sample_event());
        // 没有 panic 就通过
    }

    #[tokio::test]
    async fn lagging_subscriber_does_not_block_publisher() {
        // 容量 2，发 5 条，订阅者只读 1 条：发布方不该被阻塞
        let bus = BroadcastEventBus::new(2);
        let mut rx = bus.subscribe();
        for _ in 0..5 {
            bus.publish(sample_event());
        }
        // 第一条能读到（或者因为 lag 而报错，都算「没阻塞」）
        let _ = rx.recv().await;
    }
}
