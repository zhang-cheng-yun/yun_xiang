//! 交互模块的数据形状。

use serde_json::{Map, Value};

use crate::shared::{ConversationId, MessageId, Timestamp, UserId};

/// 客户端提交的一次交互。
///
/// `payload` 的形状由 `action_type` 决定，具体在
/// `rules::apply_action` 里校验。这里不定义联合类型，因为动作类型以后
/// 还会加，联合类型会让每加一种都要改三处。
///
/// `action_type` 用 `String` 而不是枚举：未知类型要返回
/// `rich.invalid_action`，而不是反序列化失败——后者会让错误码变成
/// 框架层的 422，客户端看到的提示就不对了。
#[derive(Debug, Clone, PartialEq)]
pub struct ActionRequest {
    pub action_type: String,
    pub payload: Map<String, Value>,
}

impl ActionRequest {
    pub fn new(action_type: impl Into<String>, payload: Map<String, Value>) -> Self {
        Self {
            action_type: action_type.into(),
            payload,
        }
    }
}

/// 某条富消息在某个作用域下的状态。
///
/// `scope_key` 是 `"shared"` 或某个 user_id。存成字符串而不是联合类型，
/// 是因为它直接对应数据库主键的一部分。
#[derive(Debug, Clone, PartialEq)]
pub struct MessageState {
    pub message_id: MessageId,
    pub scope_key: String,
    /// 形状固定是 `{"values": {...}}`。
    ///
    /// 统一包一层而不是平铺，是为了以后能加「谁改过」「什么时候改的」
    /// 这类元数据时不用改数据结构。
    pub data: Value,
    pub updated_at: Timestamp,
}

impl MessageState {
    /// 取 `data.values`。这是调用方最常用的部分。
    pub fn values(&self) -> Map<String, Value> {
        self.data
            .get("values")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    }
}

/// 一次交互产生的动作事件。
///
/// 应用层发布它，接入层推给 AI。AI 收到后可以再发消息。
#[derive(Debug, Clone, PartialEq)]
pub struct ActionEvent {
    pub message_id: MessageId,
    pub conversation_id: ConversationId,
    pub action_type: String,
    pub actor_id: UserId,
    pub payload: Map<String, Value>,
    pub state: Value,
    pub at: Timestamp,
}

/// 应用一次动作后的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ActionResult {
    pub state: MessageState,
    pub event: ActionEvent,
}
