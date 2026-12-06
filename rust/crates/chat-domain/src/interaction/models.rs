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
    /// 这次动作改的是哪个作用域的状态：`"shared"` 或操作者的 user_id。
    ///
    /// 接入层用它决定 `state` 能不能广播出去：`shared` 是大家共用的一份，
    /// 推给所有人没问题；`per_user` 是操作者私有的，推给别人就是泄露。
    pub scope_key: String,
    pub at: Timestamp,
}

impl ActionEvent {
    /// 这次动作值不值得 AI 回一条消息。
    ///
    /// ## 为什么平台要给这个判断
    ///
    /// 五种动作的语义差别很大：
    ///
    /// | 动作 | 用户意图 | 该不该回 |
    /// |---|---|---|
    /// | `form_submit` | 填完了，点提交 | **该回** |
    /// | `button_click` | 点了一个按钮，在等结果 | **该回** |
    /// | `toggle_item` | 勾了一个待办，只是记录进度 | 不该回 |
    /// | `text_input` | 打字过程中的中间态 | 不该回 |
    /// | `select_option` | 切换选项卡 | 不该回 |
    ///
    /// 不给出这个提示时，AI 只能靠自然语言理解去猜。实测中 AI 往往
    /// 「收到事件就回复」，结果是用户每勾一个复选框就收到一条消息，
    /// 对话被淹没。
    ///
    /// ## 为什么放在事件里而不是只在文档里写
    ///
    /// 文档里的建议是自然语言，不同模型的理解偏差很大。把判断结果做成
    /// 机器可读的字段，AI 可以直接按值分支，不用理解。
    ///
    /// ## 取值
    ///
    /// - `"reply"`：用户在等结果，应该回
    /// - `"silent"`：只是中间状态，不要主动发消息
    ///
    /// 注意 `"silent"` 不是「禁止回复」，是「没有理由主动回」。
    /// AI 仍然可以发消息（比如发现用户勾了全部事项，主动说一句
    /// 「都完成了，要不要开下一轮」），但这个决定应该由它自己做，
    /// 而不是被每个复选框推着走。
    pub fn reply_hint(&self) -> &'static str {
        match self.action_type.as_str() {
            "form_submit" | "button_click" => "reply",
            _ => "silent",
        }
    }
}

/// 应用一次动作后的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ActionResult {
    pub state: MessageState,
    pub event: ActionEvent,
}
