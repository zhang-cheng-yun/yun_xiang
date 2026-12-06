//! 消息存取。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::messaging::Message;
use chat_domain::shared::{ConversationId, MessageId};

#[async_trait]
pub trait MessageStore: Send + Sync {
    /// 原子地取出下一个序号。
    ///
    /// 实现必须用 `BEGIN IMMEDIATE`（或等价手段）保证并发下不会撞号。
    /// 读-加一-写之间如果有别的写入插进来，同一会话就会出现两个相同 seq。
    async fn next_seq(&self, conversation_id: &ConversationId) -> Result<i64>;

    /// 分配序号并落库，**一个事务里完成**。
    ///
    /// 为什么要合成一步：先 `next_seq`（自己提交）再 `append`，append 失败
    /// （id 重复、外键错误、磁盘满）时序号已经消耗掉了，会话里留下一个永久
    /// 空洞。空洞对 `seq > after_seq` 的游标无害，但「条数」和「最大序号」
    /// 从此对不上，排查时非常误导。
    async fn append_next(&self, message: &mut Message) -> Result<()>;

    /// 落库。`message.id` 重复时返回 `msg.duplicate_id`（断网重发场景）。
    async fn append(&self, message: &Message) -> Result<()>;

    async fn get(&self, message_id: &MessageId) -> Result<Option<Message>>;

    /// 按 seq 升序返回。
    ///
    /// - `after_seq`：只返回 seq 严格大于它的消息（往后翻，增量拉取）
    /// - `before_seq`：只返回 seq 严格小于它的消息（往前翻，看更早的历史）。
    ///   `Some` 时走降序取最近 N 条的路径，但**返回结果仍是升序**——
    ///   调用方拿到的永远是「老的在前」。
    /// - `min_seq`：只返回 seq **严格大于**它的消息。用于「删除聊天记录」——
    ///   用户隐藏到某个 seq 之后，更早的对他不可见。0 表示不过滤。
    /// - `limit`：最多返回多少条
    /// - `since_ts`：只返回 `created_at >= since_ts` 的消息。用于
    ///   `history_visibility = after_join` 的会话——新成员看不到入群前的消息。
    /// - `until_ts`：只返回 `created_at <= until_ts` 的消息。用于**已退出**的
    ///   成员——他保留退群前的只读历史，但看不到退群之后的新消息。
    ///   `None` 表示不设上限。
    ///
    /// 两个游标同时给时 `before_seq` 优先（往前翻是有上下文的操作，
    /// `after_seq` 在这种场景下没有意义）。
    async fn list_history(
        &self,
        conversation_id: &ConversationId,
        after_seq: i64,
        before_seq: Option<i64>,
        min_seq: i64,
        limit: i64,
        since_ts: Option<chat_domain::shared::Timestamp>,
        until_ts: Option<chat_domain::shared::Timestamp>,
    ) -> Result<Vec<Message>>;

    /// 会话里 seq 最大的那条消息。没有消息时返回 `None`。
    ///
    /// `until_ts` 的含义和 [`MessageStore::list_history`] 一致：已退出的成员
    /// 只能看到退群前的最后一条。
    async fn last_message(
        &self,
        conversation_id: &ConversationId,
        until_ts: Option<chat_domain::shared::Timestamp>,
    ) -> Result<Option<Message>>;

    /// `seq` 之后有多少条消息。用来算未读数。
    async fn count_after(&self, conversation_id: &ConversationId, seq: i64) -> Result<usize>;
}
