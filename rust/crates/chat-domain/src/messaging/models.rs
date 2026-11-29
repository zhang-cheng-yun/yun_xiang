//! 消息模块的数据形状。

use serde::{Deserialize, Serialize};

use crate::shared::{MessageId, RichContent, UserId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    Text,
    Rich,
    Image,
}

impl MessageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Rich => "rich",
            Self::Image => "image",
        }
    }
}

/// 交互状态的作用域。
///
/// - `Shared`：所有人共用一份。比如团队共享的待办清单。
/// - `PerUser`：每人一份。比如「我勾掉我完成的」。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateScope {
    Shared,
    #[default]
    PerUser,
}

impl StateScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::PerUser => "per_user",
        }
    }
}

/// 一段文本。客户端按 `delay_ms` 逐段显示。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageSegment {
    pub text: String,
    #[serde(default)]
    pub delay_ms: i64,
}

/// 发送请求经过校验后的形状。
///
/// 应用层构造它，`SendMessage` 用例消费它。它还不含 id、seq、created_at
/// ——那些由用例或存储层分配。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageDraft {
    pub kind: MessageKind,
    /// 文本消息的合并全文。分段消息时由各段拼接而成。
    pub body: Option<String>,
    pub segments: Vec<MessageSegment>,
    pub rich: Option<RichContent>,
    /// 图片消息引用的文件 ID。其他类型为 `None`。
    pub file_id: Option<String>,
    pub state_scope: StateScope,
    /// 公共 agent 被谁请求。普通消息为 `None`。
    pub requested_by: Option<UserId>,
    pub reply_to: Option<MessageId>,
}

impl MessageDraft {
    /// 造一份只有类型的草稿，其余字段取默认值。
    ///
    /// 测试里用得多：`MessageDraft::text("hi")` 比写全七个字段清楚。
    pub fn new(kind: MessageKind) -> Self {
        Self {
            kind,
            body: None,
            segments: Vec::new(),
            rich: None,
            file_id: None,
            state_scope: StateScope::PerUser,
            requested_by: None,
            reply_to: None,
        }
    }

    pub fn text(body: impl Into<String>) -> Self {
        Self {
            body: Some(body.into()),
            ..Self::new(MessageKind::Text)
        }
    }
}

/// 已落库的消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub id: MessageId,
    pub conversation_id: crate::shared::ConversationId,
    pub seq: i64,
    pub sender_id: UserId,
    pub kind: MessageKind,
    pub body: Option<String>,
    pub segments: Vec<MessageSegment>,
    pub rich: Option<RichContent>,
    pub file_id: Option<String>,
    pub state_scope: StateScope,
    pub requested_by: Option<UserId>,
    pub origin: String,
    pub reply_to: Option<MessageId>,
    pub created_at: crate::shared::Timestamp,
}
