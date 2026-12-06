//! 交互用例。
//!
//! 一个用例 `DispatchAction` 覆盖了「设置消息状态」和「分发动作」两件事：
//! 客户端提交的永远是「一个动作」，而不是「一份完整状态」。用完整状态覆盖
//! 会让并发点击互相覆盖，用动作则每次都是在旧状态上叠加。

use std::sync::Arc;
use std::sync::LazyLock;

use chat_capability::{Clock, ConversationStore, Event, EventBus, MessageStore, StateStore};
use chat_common::error_codes::{conv, msg, rich};
use chat_common::errors::{AppError, Result};
use chat_domain::conversation::permissions::can_send;
use chat_domain::interaction::rules::{apply_action, scope_key_for};
use chat_domain::interaction::{ActionEvent, ActionRequest, ActionResult, MessageState};
use chat_domain::messaging::rules::is_frozen;
use chat_domain::messaging::MessageKind;
use chat_domain::shared::{MessageId, UserId};

use crate::shared::{active_member_ids, require_conversation};

/// 同一条富消息、同一个作用域上的操作必须串行。
///
/// ## 为什么需要
///
/// 「读状态 → 在内存里改一个键 → 整行写回」本身没有原子性：两个人同时勾
/// 不同条目时都读到旧值，后写的那个把前一个的结果整行覆盖掉，用户看到的
/// 就是「我刚勾的那项自己取消了」。
///
/// ## 为什么用固定分片而不是一张 HashMap
///
/// HashMap 要为每个 key 建一把锁，还得判断什么时候回收，容易泄漏。
/// 固定 64 把锁按 key 哈希取模，冲突只会让两条无关消息短暂排队。
///
/// ## 局限
///
/// 这是**进程内**的锁。项目是单实例部署（`docs/roadmap.md` 写明不做联邦），
/// 够用；如果以后要多实例共享同一个库，得改成数据库层的版本号 CAS。
static ACTION_LOCKS: LazyLock<[tokio::sync::Mutex<()>; 64]> =
    LazyLock::new(|| std::array::from_fn(|_| tokio::sync::Mutex::new(())));

fn action_lock(key: &str) -> &'static tokio::sync::Mutex<()> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    &ACTION_LOCKS[(hasher.finish() as usize) % ACTION_LOCKS.len()]
}

/// 一次动作的 payload 序列化之后最多多大。
///
/// payload 是客户端（或 AI）随便传的 JSON：表单提交可能带很多字段。没有上限
/// 的话，它可以和 HTTP body 上限一样大（51 MB），而且会被**整份**写进
/// `message_states.state_json`——一个人反复提交几次就能把 SD 卡写满。
///
/// 64 KB 对真实表单来说绰绰有余（几十个字段的文本）。
const MAX_ACTION_PAYLOAD_BYTES: usize = 64 * 1024;

pub struct DispatchAction {
    convs: Arc<dyn ConversationStore>,
    msgs: Arc<dyn MessageStore>,
    states: Arc<dyn StateStore>,
    events: Arc<dyn EventBus>,
    clock: Arc<dyn Clock>,
}

impl DispatchAction {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        msgs: Arc<dyn MessageStore>,
        states: Arc<dyn StateStore>,
        events: Arc<dyn EventBus>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            convs,
            msgs,
            states,
            events,
            clock,
        }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        message_id: &MessageId,
        action: ActionRequest,
    ) -> Result<ActionResult> {
        let message = match self.msgs.get(message_id).await? {
            Some(m) => m,
            None => return Err(AppError::not_found(msg::NOT_FOUND, "消息不存在")),
        };

        if message.kind != MessageKind::Rich {
            return Err(AppError::validation(
                rich::INVALID_ACTION,
                "这条消息不是富消息",
            ));
        }

        // payload 会被整份写进 message_states，先量一下大小再往下走。
        let payload_size = serde_json::to_string(&action.payload)
            .map(|s| s.len())
            .unwrap_or(0);
        if payload_size > MAX_ACTION_PAYLOAD_BYTES {
            return Err(AppError::validation(
                rich::INVALID_ACTION,
                format!(
                    "动作参数太大（{} 字节，上限 {}）",
                    payload_size, MAX_ACTION_PAYLOAD_BYTES
                ),
            )
            .with_details("max_bytes", MAX_ACTION_PAYLOAD_BYTES));
        }

        let conversation =
            require_conversation(self.convs.as_ref(), &message.conversation_id).await?;
        let membership = self
            .convs
            .get_membership(&message.conversation_id, actor_id)
            .await?;

        // 用 can_send 而不是 can_read：已退出的人能看历史，但不应该还能勾选
        // 别人消息里的清单。
        if !can_send(membership.as_ref(), &conversation) {
            return Err(AppError::forbidden(
                conv::CANNOT_SEND,
                "你不能操作这个富消息",
            ));
        }

        let now = self.clock.now();
        if is_frozen(
            message.created_at,
            conversation.rich_freeze_after_seconds,
            now,
        ) {
            return Err(
                AppError::conflict(rich::FROZEN, "这条富消息已过交互期限，只能查看")
                    .with_details("freeze_seconds", conversation.rich_freeze_after_seconds),
            );
        }

        let scope_key = scope_key_for(message.state_scope.as_str(), actor_id);

        // 同一 (消息, 作用域) 上的「读-改-写」串行执行，否则并发勾选会互相覆盖。
        let _guard = action_lock(&format!("{}:{}", message_id.as_str(), scope_key))
            .lock()
            .await;

        let current = self.states.get(message_id, &scope_key).await?;

        let updated = apply_action(
            message_id,
            &scope_key,
            current.as_ref().map(|s| &s.data),
            &action,
            actor_id,
            now,
        )?;
        self.states.set(&updated).await?;

        let event = ActionEvent {
            message_id: message_id.clone(),
            conversation_id: message.conversation_id.clone(),
            action_type: action.action_type.clone(),
            actor_id: actor_id.clone(),
            payload: action.payload.clone(),
            state: updated.data.clone(),
            scope_key: scope_key.clone(),
            at: now,
        };

        let member_ids =
            active_member_ids(self.convs.as_ref(), &message.conversation_id).await?;

        // 动作事件。事件里带不带 `state`，由接入层按 `scope_key` 判断：
        // `shared` 是大家共用的一份，推给所有人没问题；`per_user` 是操作者
        // 私有的，推给别人就是泄露他勾了什么。
        self.events.publish(Event::ActionFired {
            conversation_id: message.conversation_id.clone(),
            member_ids: member_ids.clone(),
            action: event.clone(),
        });

        // 状态变了要通知「该看到它的人」：
        // - shared：所有人都看同一份，谁都该刷新
        // - per_user：只发给操作者自己
        let state_recipients = if scope_key == "shared" {
            member_ids
        } else {
            vec![actor_id.clone()]
        };
        self.events.publish(Event::MessageStateChanged {
            conversation_id: message.conversation_id.clone(),
            member_ids: state_recipients,
            message_id: message_id.clone(),
            scope_key,
            state: updated.data.clone(),
        });

        Ok(ActionResult {
            state: updated,
            event,
        })
    }
}

pub struct GetMessageState {
    convs: Arc<dyn ConversationStore>,
    msgs: Arc<dyn MessageStore>,
    states: Arc<dyn StateStore>,
}

impl GetMessageState {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        msgs: Arc<dyn MessageStore>,
        states: Arc<dyn StateStore>,
    ) -> Self {
        Self {
            convs,
            msgs,
            states,
        }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        message_id: &MessageId,
    ) -> Result<Option<MessageState>> {
        let message = match self.msgs.get(message_id).await? {
            Some(m) => m,
            None => return Err(AppError::not_found(msg::NOT_FOUND, "消息不存在")),
        };

        let membership = self
            .convs
            .get_membership(&message.conversation_id, actor_id)
            .await?;
        if membership.is_none() {
            return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
        }

        let scope_key = scope_key_for(message.state_scope.as_str(), actor_id);
        self.states.get(message_id, &scope_key).await
    }
}
