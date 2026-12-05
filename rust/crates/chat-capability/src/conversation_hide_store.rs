//! 会话隐藏记录。
//!
//! 用户可以对一个会话做两种「删除」：
//!
//! | 操作 | 效果 | 谁能用 |
//! |---|---|---|
//! | 删除聊天记录 | 隐藏到当前 seq，有新消息会重新出现 | 所有会话 |
//! | 删除会话 | 永久不显示 | 只有已解散的群 |
//!
//! ## 为什么是「按用户隐藏」而不是真删
//!
//! 群聊里 A 删掉的消息，B 还想看。真要支持「双方都删」得先有权限模型
//! （谁能删谁说的话），那是另一个功能。
//!
//! 所以这里只记「这个用户从哪里开始不想看到」，消息本身不动。
//!
//! ## 为什么用 seq 而不是时间戳
//!
//! seq 是单调递增的整数，没有并列。时间戳可能撞（同一毫秒发两条），
//! 用 `created_at < deleted_at` 过滤时边界会算错——要么多删一条要么少删。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::shared::{ConversationId, UserId};

/// 一个用户对某个会话的隐藏状态。
///
/// 没有记录时等价于「什么都没隐藏」——两个字段的默认值分别是 0 和 false。
#[derive(Debug, Clone, PartialEq)]
pub struct ConversationHide {
    pub user_id: UserId,
    pub conversation_id: ConversationId,
    /// 隐藏到哪个 seq 为止（**含**这个 seq）。
    ///
    /// 查询历史时过滤掉 `seq <= hidden_before_seq` 的消息。
    /// 0 表示不隐藏任何消息。
    pub hidden_before_seq: i64,
    /// 整个会话都不显示。
    ///
    /// 只有已解散的群允许设成 true——不然用户删掉一个活跃会话，
    /// 别人发消息他收不到提醒，会以为服务器坏了。
    pub hidden_entirely: bool,
}

impl ConversationHide {
    /// 什么都没隐藏。
    pub fn none(user_id: UserId, conversation_id: ConversationId) -> Self {
        Self {
            user_id,
            conversation_id,
            hidden_before_seq: 0,
            hidden_entirely: false,
        }
    }

    /// 这条消息该不该对我隐藏。
    pub fn hides(&self, seq: i64) -> bool {
        self.hidden_entirely || seq <= self.hidden_before_seq
    }
}

#[async_trait]
pub trait ConversationHideStore: Send + Sync {
    /// 读隐藏记录。没有记录返回 `None`（等价于没隐藏任何东西）。
    async fn get(
        &self,
        user_id: &UserId,
        conversation_id: &ConversationId,
    ) -> Result<Option<ConversationHide>>;

    /// 写入或覆盖。
    ///
    /// 用覆盖语义而不是「只前进」：用户可能先删了聊天记录（`hidden_before_seq = 50`），
    /// 后来又想把 `hidden_entirely` 打开。两次操作是独立的，不该互相限制。
    async fn upsert(&self, hide: &ConversationHide) -> Result<()>;
}
