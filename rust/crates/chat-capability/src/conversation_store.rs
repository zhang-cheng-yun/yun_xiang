//! 会话与成员关系存取。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::conversation::{Conversation, MemberRole, Membership};
use chat_domain::shared::{ConversationId, Timestamp, UserId};

#[async_trait]
pub trait ConversationStore: Send + Sync {
    async fn get(&self, conversation_id: &ConversationId) -> Result<Option<Conversation>>;

    /// 按私聊唯一键查。用于「点开私聊时先看有没有现成的」。
    async fn get_by_direct_key(&self, direct_key: &str) -> Result<Option<Conversation>>;

    /// 创建会话和群主成员关系。两步必须在同一个事务里——否则会出现
    /// 「会话存在但没有任何成员」的孤儿记录，谁也访问不了它。
    ///
    /// 只是一个便捷写法，等价于 [`ConversationStore::create_with_members`]
    /// 不带其他人。
    async fn create(&self, conversation: &Conversation, owner: &Membership) -> Result<()> {
        self.create_with_members(conversation, owner, &[]).await
    }

    /// 创建会话 + 群主 + 其余成员，**全部在一个事务里**。
    ///
    /// 为什么必须有这个：只建「会话 + 群主」再逐个 `add_member` 的话，中途
    /// 失败（比如第三个用户不存在）会留下一个低于最小人数、也没通知过任何
    /// 人的半成品群——它会出现在群主的会话列表里，而且谁也没法用。
    async fn create_with_members(
        &self,
        conversation: &Conversation,
        owner: &Membership,
        others: &[Membership],
    ) -> Result<()>;

    /// 这个用户参与的所有会话，包括已退出的（`left_at` 非空）。
    async fn list_for_user(&self, user_id: &UserId) -> Result<Vec<Conversation>>;

    async fn get_membership(
        &self,
        conversation_id: &ConversationId,
        user_id: &UserId,
    ) -> Result<Option<Membership>>;

    /// 会话成员。
    ///
    /// `active_only` 默认是 `true`：只返回没退出的人。这是**推送和展示**
    /// 需要的集合。
    ///
    /// 传 `false` 时会带上已退出的成员，用于「会话详情」——那里要显示
    /// 「谁曾经在这个群里」。
    async fn list_members(
        &self,
        conversation_id: &ConversationId,
        active_only: bool,
    ) -> Result<Vec<Membership>>;

    /// 加人。已存在且已退出时，应恢复为活跃而不是报错。
    async fn add_member(&self, membership: &Membership) -> Result<()>;

    /// 标记离开。不删除记录，因为需要保留只读权限和历史。
    async fn mark_left(
        &self,
        conversation_id: &ConversationId,
        user_id: &UserId,
        at: Timestamp,
    ) -> Result<()>;

    async fn update_role(
        &self,
        conversation_id: &ConversationId,
        user_id: &UserId,
        role: MemberRole,
    ) -> Result<()>;

    /// 一次改多个成员的角色，要么全成要么全不成。
    ///
    /// 转让群主是「原群主降级 + 新群主升级」两步。分两次调用的话，中间失败
    /// 会留下「零个 owner」的群——之后谁也解散不了、谁也改不了角色。
    async fn update_roles(
        &self,
        conversation_id: &ConversationId,
        updates: &[(UserId, MemberRole)],
    ) -> Result<()>;

    async fn dissolve(&self, conversation_id: &ConversationId, at: Timestamp) -> Result<()>;

    /// 整条更新会话设置。
    async fn update(&self, conversation: &Conversation) -> Result<()>;

    /// 只改群名。
    ///
    /// 为什么不复用 [`ConversationStore::update`]：那个会把整行（含
    /// `dissolved_at`）按调用者手上的快照写回去。改名的流程是「先读、再改
    /// 名字、再写」，如果这中间另一个请求把群解散了，写回就会把
    /// `dissolved_at` 覆盖成 NULL——已解散的群被复活。只写 title 没有这个问题。
    async fn update_title(&self, conversation_id: &ConversationId, title: &str) -> Result<()>;
}
