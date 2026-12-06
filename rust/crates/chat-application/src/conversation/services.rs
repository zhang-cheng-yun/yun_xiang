//! 会话相关的用例。
//!
//! 每个用例负责「取数据 → 调领域规则 → 存数据 → 发事件」这一串编排。
//! 规则本身（谁能做什么）在 `chat_domain::conversation::permissions`，
//! 这里只负责调用。
//!
//! 为什么用例之间不互相调用：`InviteMember` 不调用 `GetConversation`，
//! 它自己查需要的数据。这样改一个用例不会连锁影响另一个。代价是有几行
//! 重复的「取会话」代码，这部分提取成了 `crate::shared::require_conversation`。

use std::collections::BTreeSet;
use std::sync::Arc;

use chat_capability::{
    Clock, ConversationHide, ConversationHideStore, ConversationStore, Event, EventBus,
    FriendshipStore, IdGenerator, MessageStore, ReadStore, UserStore,
};
use chat_common::error_codes::{conv, friend, user};
use chat_common::errors::{AppError, Result};
use chat_domain::conversation::permissions::{
    can_dissolve, can_invite, can_kick, can_read, can_rename, can_set_role, direct_key_for,
};
use chat_domain::conversation::{
    Conversation, ConversationKind, HistoryVisibility, MemberRole, Membership, Visibility,
    DEFAULT_RICH_FREEZE_SECONDS, MAX_GROUP_MEMBERS, MIN_GROUP_MEMBERS,
};
use chat_domain::identity::{User, UserKind};
use chat_domain::messaging::Message;
use chat_domain::shared::{ConversationId, UserId};

use crate::shared::{active_member_ids, require_conversation};

const TITLE_MAX: usize = 50;

#[derive(Debug, Clone)]
pub struct MemberView {
    pub membership: Membership,
    pub user: User,
}

#[derive(Debug, Clone)]
pub struct ConversationSummary {
    pub conversation: Conversation,
    pub membership: Membership,
    /// 给界面直接显示的标题。
    ///
    /// 群聊是群名；私聊是对方的名字。由后端算而不是前端算，因为前端算就
    /// 需要为每个私聊再查一次成员，列表一长就是 N+1 次请求。
    pub display_title: String,
    /// 私聊的对方。群聊为 `None`。
    pub peer: Option<User>,
    /// 最后一条消息。列表用它显示「最后说了什么」。
    pub last_message: Option<Message>,
    /// 未读数 = 最后一条消息的 seq - 我的已读位置。
    pub unread_count: usize,
    /// 群是不是已经解散了。
    ///
    /// 界面上要标出来——不然用户看到的还是原来的群名和最后一条消息，
    /// 点进去才发现发不出话。
    ///
    /// 私聊永远是 false（私聊没有「解散」这个概念）。
    pub dissolved: bool,
}

#[derive(Debug, Clone)]
pub struct ConversationDetail {
    pub conversation: Conversation,
    pub members: Vec<MemberView>,
}

pub struct CreateConversation {
    convs: Arc<dyn ConversationStore>,
    users: Arc<dyn UserStore>,
    friends: Arc<dyn FriendshipStore>,
    ids: Arc<dyn IdGenerator>,
    clock: Arc<dyn Clock>,
    events: Arc<dyn EventBus>,
}

impl CreateConversation {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        users: Arc<dyn UserStore>,
        friends: Arc<dyn FriendshipStore>,
        ids: Arc<dyn IdGenerator>,
        clock: Arc<dyn Clock>,
        events: Arc<dyn EventBus>,
    ) -> Self {
        Self {
            convs,
            users,
            friends,
            ids,
            clock,
            events,
        }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        kind: ConversationKind,
        title: Option<&str>,
        member_ids: &[UserId],
    ) -> Result<Conversation> {
        let actor = self.require_user(actor_id).await?;
        match kind {
            ConversationKind::Direct => self.create_direct(&actor, member_ids).await,
            ConversationKind::Group => self.create_group(&actor, title, member_ids).await,
        }
    }

    async fn require_user(&self, user_id: &UserId) -> Result<User> {
        match self.users.get_by_id(user_id).await? {
            Some(user) => Ok(user),
            None => Err(
                AppError::not_found(user::NOT_FOUND, "要拉进会话的用户不存在")
                    .with_details("user_id", user_id.to_string()),
            ),
        }
    }

    async fn create_direct(&self, actor: &User, member_ids: &[UserId]) -> Result<Conversation> {
        // 去重且排除自己，保持顺序
        let mut seen = BTreeSet::new();
        let others: Vec<&UserId> = member_ids
            .iter()
            .filter(|uid| **uid != actor.id && seen.insert((*uid).clone()))
            .collect();

        if others.len() != 1 {
            return Err(AppError::validation(
                conv::INVALID_DIRECT,
                "私聊必须且只能指定一个对方",
            ));
        }
        let other = self.require_user(others[0]).await?;

        let key = direct_key_for(&actor.id, &other.id);
        if let Some(existing) = self.convs.get_by_direct_key(&key).await? {
            // 已有私聊直接返回，**不检查好友关系**。
            //
            // 「删除好友」的语义是「以后不再方便新建对话」，不是「销毁已有的
            // 对话」。如果这里也拦，就会出现很怪的状态：历史消息还能读
            // （ListHistory 只检查成员），但同一个会话打不开。
            //
            // 但「直接返回」有个坑：调用者可能退出过这个私聊
            // （LeaveConversation 对私聊是放行的）。退出的成员 left_at 非空，
            // 能读不能发；这里不恢复成员关系的话，他「新建私聊」等于什么都
            // 没发生——永远发不出消息，而接口只返回 conversation，客户端
            // 也看不出问题。
            let membership = self.convs.get_membership(&existing.id, &actor.id).await?;
            let still_active = membership.as_ref().map(|m| m.is_active()).unwrap_or(false);
            if !still_active {
                let role = self.rejoin_role(&existing.id).await?;
                self.convs
                    .add_member(&Membership {
                        conversation_id: existing.id.clone(),
                        user_id: actor.id.clone(),
                        role,
                        joined_at: self.clock.now(),
                        left_at: None,
                    })
                    .await?;
                self.events.publish(Event::MemberJoined {
                    conversation_id: existing.id.clone(),
                    member_ids: active_member_ids(self.convs.as_ref(), &existing.id).await?,
                    user_id: actor.id.clone(),
                });
            }
            return Ok(existing);
        }

        // 只有**新建**私聊才要求好友关系。群聊不受限制。
        if !self.friends.are_friends(&actor.id, &other.id).await? {
            return Err(AppError::forbidden(
                friend::REQUIRED,
                format!("你和「{}」还不是好友，先发一条好友申请", other.display_name),
            )
            .with_details("target_id", other.id.to_string()));
        }

        let now = self.clock.now();
        let conversation = Conversation {
            id: ConversationId::new(self.ids.generate()),
            kind: ConversationKind::Direct,
            title: None,
            created_by: actor.id.clone(),
            direct_key: Some(key),
            visibility: Visibility::Private,
            history_visibility: HistoryVisibility::Open,
            rich_freeze_after_seconds: DEFAULT_RICH_FREEZE_SECONDS,
            dissolved_at: None,
            created_at: now,
        };

        // 私聊没有「群主」的管理语义，创建者标成 owner 只是为了满足
        // 「会话必须有一个 owner」这个不变量。
        self.convs
            .create(
                &conversation,
                &Membership {
                    conversation_id: conversation.id.clone(),
                    user_id: actor.id.clone(),
                    role: MemberRole::Owner,
                    joined_at: now,
                    left_at: None,
                },
            )
            .await?;
        self.convs
            .add_member(&Membership {
                conversation_id: conversation.id.clone(),
                user_id: other.id.clone(),
                role: MemberRole::Member,
                joined_at: now,
                left_at: None,
            })
            .await?;

        // 告诉双方「这个会话出现了」。
        //
        // 不通知的话，对方要等下次主动刷新会话列表才能看到新私聊——而他并不
        // 知道自己该刷新。私聊是 A 单方面就能建的，B 完全是被动的一方，
        // 只有推送能让他立刻看到。
        self.events.publish(Event::MemberJoined {
            conversation_id: conversation.id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), &conversation.id).await?,
            user_id: other.id.clone(),
        });

        Ok(conversation)
    }

    /// 重新加入一个已有会话时用什么角色。
    ///
    /// 私聊原本的 owner 退出之后，重新加入的人要接回 owner——否则这个会话
    /// 就没有 owner，破坏「每个会话至少有一个 owner」这个不变量。
    async fn rejoin_role(&self, conversation_id: &ConversationId) -> Result<MemberRole> {
        let has_owner = self
            .convs
            .list_members(conversation_id, true)
            .await?
            .iter()
            .any(|m| m.role == MemberRole::Owner);
        Ok(if has_owner {
            MemberRole::Member
        } else {
            MemberRole::Owner
        })
    }

    async fn create_group(
        &self,
        actor: &User,
        title: Option<&str>,
        member_ids: &[UserId],
    ) -> Result<Conversation> {
        let clean_title = title.unwrap_or("").trim().to_string();
        if clean_title.is_empty() {
            return Err(AppError::validation(conv::INVALID_GROUP, "群聊必须有名字"));
        }
        // 字符数，不是字节数
        if clean_title.chars().count() > TITLE_MAX {
            return Err(AppError::validation(
                conv::INVALID_GROUP,
                format!("群名最长 {TITLE_MAX} 个字符"),
            ));
        }

        let owner_id = owner_for(actor)?;

        let mut seen = BTreeSet::new();
        let others: Vec<&UserId> = member_ids
            .iter()
            .filter(|uid| **uid != actor.id && seen.insert((*uid).clone()))
            .collect();

        if others.len() + 1 < MIN_GROUP_MEMBERS {
            return Err(AppError::validation(
                conv::GROUP_TOO_SMALL,
                format!(
                    "群至少要有 {MIN_GROUP_MEMBERS} 个人（你现在是 1 + {} 个）",
                    others.len()
                ),
            )
            .with_details("min", MIN_GROUP_MEMBERS)
            .with_details("got", others.len() + 1));
        }

        if others.len() + 1 > MAX_GROUP_MEMBERS {
            return Err(AppError::validation(
                conv::GROUP_FULL,
                format!("群人数上限是 {MAX_GROUP_MEMBERS}"),
            ));
        }

        let now = self.clock.now();
        let conversation = Conversation {
            id: ConversationId::new(self.ids.generate()),
            kind: ConversationKind::Group,
            title: Some(clean_title),
            created_by: actor.id.clone(),
            direct_key: None,
            visibility: Visibility::Private,
            history_visibility: HistoryVisibility::Open,
            rich_freeze_after_seconds: DEFAULT_RICH_FREEZE_SECONDS,
            dissolved_at: None,
            created_at: now,
        };

        // 先把所有成员都校验完，再一次性写库。
        //
        // 之前是「先建会话 + 群主，再逐个 add_member」：第三个用户不存在时
        // 接口返回 404，但库里已经留下一个 2 人、谁也没通知过的半成品群。
        let mut memberships: Vec<Membership> = Vec::with_capacity(others.len() + 1);

        // agent 建群时 owner 是它的所有者，agent 自己作为普通成员加入。
        if owner_id != actor.id {
            memberships.push(Membership {
                conversation_id: conversation.id.clone(),
                user_id: actor.id.clone(),
                role: MemberRole::Member,
                joined_at: now,
                left_at: None,
            });
        }

        for user_id in others {
            // 群主已经由 create_with_members 加进去了，别重复插（主键会冲突）
            if *user_id == owner_id {
                continue;
            }
            let target = self.require_user(user_id).await?;
            // 和邀请共用同一套规则：别人的 agent、已删除的账号都不能直接塞进来
            ensure_invitable(&actor.id, &target)?;
            memberships.push(Membership {
                conversation_id: conversation.id.clone(),
                user_id: user_id.clone(),
                role: MemberRole::Member,
                joined_at: now,
                left_at: None,
            });
        }

        self.convs
            .create_with_members(
                &conversation,
                &Membership {
                    conversation_id: conversation.id.clone(),
                    user_id: owner_id.clone(),
                    role: MemberRole::Owner,
                    joined_at: now,
                    left_at: None,
                },
                &memberships,
            )
            .await?;

        self.events.publish(Event::MemberJoined {
            conversation_id: conversation.id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), &conversation.id).await?,
            user_id: actor.id.clone(),
        });

        Ok(conversation)
    }
}

/// 群聊的群主。
///
/// 人是自己；agent 是它的所有者。平台 agent（没有所有者）不能建群，因为
/// 建出来的群会没有人类管理者。
pub fn owner_for(creator: &User) -> Result<UserId> {
    if !creator.is_agent() {
        return Ok(creator.id.clone());
    }
    match &creator.owner_id {
        Some(owner) => Ok(owner.clone()),
        None => Err(AppError::forbidden(
            conv::AGENT_CANNOT_OWN,
            "平台 agent 没有所有者，不能创建群聊",
        )),
    }
}

/// 把一个人加进会话之前必须满足的条件。
///
/// ## 为什么抽成函数
///
/// 「邀请成员」和「建群时带人」是两条不同的路径，但规则必须一样。之前两条
/// 路径各写一份，结果建群那边漏了检查——任何人建群时都能把别人的 agent、
/// 甚至已删除的账号直接塞进群。
///
/// ## 两条规则
///
/// 1. agent 只能被它的创建者拉进来。agent 是某人的工具，别人未经允许把它
///    拉进群，等于让小张的助手参加小张不知道的会议；而且 agent 的 token 在
///    小张手里，他既不知道它进了群，也没法让它退。
/// 2. 已删除的账号不能加：它的 token 已经撤销，进来也是死的。
fn ensure_invitable(actor_id: &UserId, target: &User) -> Result<()> {
    if target.kind == UserKind::Agent && target.owner_id.as_ref() != Some(actor_id) {
        return Err(AppError::forbidden(
            conv::AGENT_NOT_YOURS,
            format!(
                "@{} 是别人的 agent，只有它的创建者能邀请它进群",
                target.handle
            ),
        )
        .with_details("agent_handle", target.handle.clone()));
    }

    if target.is_deleted() {
        return Err(AppError::not_found(
            user::NOT_FOUND,
            format!("@{} 已被删除，不能邀请", target.handle),
        ));
    }

    Ok(())
}

pub struct InviteMember {
    convs: Arc<dyn ConversationStore>,
    users: Arc<dyn UserStore>,
    clock: Arc<dyn Clock>,
    events: Arc<dyn EventBus>,
}
impl InviteMember {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        users: Arc<dyn UserStore>,
        clock: Arc<dyn Clock>,
        events: Arc<dyn EventBus>,
    ) -> Self {
        Self {
            convs,
            users,
            clock,
            events,
        }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        conversation_id: &ConversationId,
        target_id: &UserId,
    ) -> Result<Membership> {
        let conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;
        let actor = self.convs.get_membership(conversation_id, actor_id).await?;
        if !can_invite(actor.as_ref(), &conversation) {
            return Err(AppError::forbidden(conv::CANNOT_SEND, "你不能邀请成员"));
        }

        let target = match self.users.get_by_id(target_id).await? {
            Some(u) => u,
            None => {
                return Err(AppError::not_found(user::NOT_FOUND, "用户不存在"));
            }
        };

        // agent 只能被它的创建者邀请进群；已删除的账号不能邀请。
        //
        // 规则和 InviteMember 共用一份（ensure_invitable）——两条路径各写一份
        // 的话，迟早会分叉，之前就是建群这条路漏了检查。
        ensure_invitable(actor_id, &target)?;

        let existing = self
            .convs
            .get_membership(conversation_id, target_id)
            .await?;
        if existing.as_ref().map(|m| m.is_active()).unwrap_or(false) {
            return Err(AppError::conflict(
                conv::ALREADY_MEMBER,
                "这个人已经在会话里",
            ));
        }

        if self.convs.list_members(conversation_id, true).await?.len() >= MAX_GROUP_MEMBERS {
            return Err(AppError::validation(
                conv::GROUP_FULL,
                format!("群人数上限是 {MAX_GROUP_MEMBERS}"),
            ));
        }

        let now = self.clock.now();
        let membership = Membership {
            conversation_id: conversation_id.clone(),
            user_id: target_id.clone(),
            role: MemberRole::Member,
            joined_at: now,
            left_at: None,
        };
        self.convs.add_member(&membership).await?;

        self.events.publish(Event::MemberJoined {
            conversation_id: conversation_id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), conversation_id).await?,
            user_id: target_id.clone(),
        });

        Ok(membership)
    }
}

pub struct LeaveConversation {
    convs: Arc<dyn ConversationStore>,
    clock: Arc<dyn Clock>,
    events: Arc<dyn EventBus>,
}

impl LeaveConversation {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        clock: Arc<dyn Clock>,
        events: Arc<dyn EventBus>,
    ) -> Self {
        Self {
            convs,
            clock,
            events,
        }
    }

    pub async fn execute(&self, actor_id: &UserId, conversation_id: &ConversationId) -> Result<()> {
        let conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;
        if conversation.is_dissolved() {
            return Err(AppError::conflict(conv::DISSOLVED, "会话已解散"));
        }

        let membership = self.convs.get_membership(conversation_id, actor_id).await?;
        let Some(membership) = membership else {
            return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
        };
        if !membership.is_active() {
            return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
        }

        // 群主退出前必须转让，否则群会没有管理者。私聊例外：私聊的 owner
        // 只是一个不变量占位，没有管理语义。
        if membership.role == MemberRole::Owner && !conversation.is_direct() {
            // 数「还在群里的人」，不是「历史上有过的人」。
            //
            // 用 active_only=false 的话，别人都退光之后 others 仍然 > 0，
            // 群主就永远退不了；而 can_set_role 要求目标活跃，他也没人能转让。
            // 结果只剩「解散群」一条路。
            let others = self
                .convs
                .list_members(conversation_id, true)
                .await?
                .into_iter()
                .filter(|m| m.user_id != *actor_id)
                .count();
            if others > 0 {
                return Err(AppError::conflict(
                    conv::OWNER_MUST_TRANSFER,
                    "群主退出前必须先把群主转让给其他人",
                ));
            }
        }

        self.convs
            .mark_left(conversation_id, actor_id, self.clock.now())
            .await?;

        self.events.publish(Event::MemberLeft {
            conversation_id: conversation_id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), conversation_id).await?,
            user_id: actor_id.clone(),
        });

        Ok(())
    }
}

pub struct KickMember {
    convs: Arc<dyn ConversationStore>,
    clock: Arc<dyn Clock>,
    events: Arc<dyn EventBus>,
}

impl KickMember {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        clock: Arc<dyn Clock>,
        events: Arc<dyn EventBus>,
    ) -> Self {
        Self {
            convs,
            clock,
            events,
        }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        conversation_id: &ConversationId,
        target_id: &UserId,
    ) -> Result<()> {
        let conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;
        let actor = self.convs.get_membership(conversation_id, actor_id).await?;
        let target = self
            .convs
            .get_membership(conversation_id, target_id)
            .await?;

        if !can_kick(actor.as_ref(), target.as_ref(), &conversation) {
            return Err(AppError::forbidden(conv::CANNOT_KICK, "你不能踢这个人"));
        }

        self.convs
            .mark_left(conversation_id, target_id, self.clock.now())
            .await?;

        self.events.publish(Event::MemberLeft {
            conversation_id: conversation_id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), conversation_id).await?,
            user_id: target_id.clone(),
        });

        Ok(())
    }
}

pub struct DissolveConversation {
    convs: Arc<dyn ConversationStore>,
    clock: Arc<dyn Clock>,
    events: Arc<dyn EventBus>,
}

impl DissolveConversation {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        clock: Arc<dyn Clock>,
        events: Arc<dyn EventBus>,
    ) -> Self {
        Self {
            convs,
            clock,
            events,
        }
    }

    pub async fn execute(&self, actor_id: &UserId, conversation_id: &ConversationId) -> Result<()> {
        let conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;
        let actor = self.convs.get_membership(conversation_id, actor_id).await?;

        if !can_dissolve(actor.as_ref(), &conversation) {
            return Err(AppError::forbidden(
                conv::CANNOT_DISSOLVE,
                "只有群主能解散会话",
            ));
        }

        self.convs
            .dissolve(conversation_id, self.clock.now())
            .await?;

        self.events.publish(Event::ConversationDissolved {
            conversation_id: conversation_id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), conversation_id).await?,
        });

        Ok(())
    }
}

/// 改群名。
///
/// ## 谁能改
///
/// 群主和管理员。规则在 `can_rename` 里，注释也写在那儿。
///
/// ## 为什么不能改私聊
///
/// 私聊没有「名字」这个字段——它的标题是对方的 `display_name`，
/// 每次读取时动态算出来（见会话列表的 `display_title`）。所以
/// `can_rename` 直接对私聊返回 false。
///
/// ## 改完怎么让别人看到
///
/// 发 `ConversationRenamed` 事件，所有在线成员会收到
/// `{"type":"conversation.renamed","conversation_id":"...","title":"新名字"}`
/// 客户端据此更新顶栏和列表，不用等下次刷新。
pub struct RenameConversation {
    convs: Arc<dyn ConversationStore>,
    events: Arc<dyn EventBus>,
}

impl RenameConversation {
    pub fn new(convs: Arc<dyn ConversationStore>, events: Arc<dyn EventBus>) -> Self {
        Self { convs, events }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        conversation_id: &ConversationId,
        new_title: &str,
    ) -> Result<Conversation> {
        let mut conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;
        let actor = self.convs.get_membership(conversation_id, actor_id).await?;

        if !can_rename(actor.as_ref(), &conversation) {
            return Err(AppError::forbidden(
                conv::CANNOT_RENAME,
                "只有群主和管理员能改群名",
            ));
        }

        let clean = new_title.trim();
        if clean.is_empty() {
            return Err(AppError::validation(conv::INVALID_GROUP, "群名不能为空"));
        }
        // 字符数，不是字节数——「测试群」是 3 个字符、9 个字节
        if clean.chars().count() > TITLE_MAX {
            return Err(AppError::validation(
                conv::INVALID_GROUP,
                format!("群名最长 {TITLE_MAX} 个字符"),
            ));
        }

        // 名字没变就不写库、不发事件。
        // 避免客户端重复提交时产生无意义的事件风暴。
        if conversation.title.as_deref() == Some(clean) {
            return Ok(conversation);
        }

        // 只写 title。
        //
        // 用整行 `update(&conversation)` 的话，会把这份**先读出来的快照**里的
        // dissolved_at 一起写回去：如果在这两步之间另一个请求解散了群，
        // 这次改名就把 dissolved_at 覆盖成 NULL，已解散的群被复活、又能发消息。
        self.convs.update_title(conversation_id, clean).await?;
        conversation.title = Some(clean.to_string());

        self.events.publish(Event::ConversationRenamed {
            conversation_id: conversation_id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), conversation_id).await?,
            title: clean.to_string(),
        });

        Ok(conversation)
    }
}

pub struct SetRole {
    convs: Arc<dyn ConversationStore>,
    events: Arc<dyn EventBus>,
}

impl SetRole {
    pub fn new(convs: Arc<dyn ConversationStore>, events: Arc<dyn EventBus>) -> Self {
        Self { convs, events }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        conversation_id: &ConversationId,
        target_id: &UserId,
        role: MemberRole,
    ) -> Result<()> {
        let conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;
        let actor = self.convs.get_membership(conversation_id, actor_id).await?;
        let target = self
            .convs
            .get_membership(conversation_id, target_id)
            .await?;

        if !can_set_role(actor.as_ref(), target.as_ref(), &conversation) {
            return Err(AppError::forbidden(conv::NOT_OWNER, "只有群主能改角色"));
        }

        // 转让群主是两步：原群主降为管理员 + 目标升为群主。必须在一个事务里，
        // 否则中间失败会留下「零个 owner」的群——之后谁也解散不了、谁也改不了
        // 角色，只能改库。
        let mut updates = Vec::with_capacity(2);
        if role == MemberRole::Owner {
            updates.push((actor_id.clone(), MemberRole::Admin));
        }
        updates.push((target_id.clone(), role));
        self.convs.update_roles(conversation_id, &updates).await?;

        // 不广播的话：新群主不知道自己已经能解散群，旧群主的客户端还显示自己
        // 是群主，双方都要等下次刷新才对齐。
        self.events.publish(Event::MemberRoleChanged {
            conversation_id: conversation_id.clone(),
            member_ids: active_member_ids(self.convs.as_ref(), conversation_id).await?,
            user_id: target_id.clone(),
            role: match role {
                MemberRole::Owner => "owner",
                MemberRole::Admin => "admin",
                MemberRole::Member => "member",
            }
            .to_string(),
        });
        Ok(())
    }
}

pub struct ListConversations {
    convs: Arc<dyn ConversationStore>,
    users: Arc<dyn UserStore>,
    msgs: Arc<dyn MessageStore>,
    reads: Arc<dyn ReadStore>,
    hides: Arc<dyn ConversationHideStore>,
}

impl ListConversations {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        users: Arc<dyn UserStore>,
        msgs: Arc<dyn MessageStore>,
        reads: Arc<dyn ReadStore>,
        hides: Arc<dyn ConversationHideStore>,
    ) -> Self {
        Self {
            convs,
            users,
            msgs,
            reads,
            hides,
        }
    }

    pub async fn execute(&self, actor_id: &UserId) -> Result<Vec<ConversationSummary>> {
        let conversations = self.convs.list_for_user(actor_id).await?;
        let mut summaries = Vec::with_capacity(conversations.len());

        for conversation in conversations {
            let Some(membership) = self
                .convs
                .get_membership(&conversation.id, actor_id)
                .await?
            else {
                continue;
            };

            let peer = self.peer(&conversation, actor_id).await?;
            let title = match &peer {
                Some(p) => p.display_name.clone(),
                None => conversation
                    .title
                    .clone()
                    .unwrap_or_else(|| "群聊".to_string()),
            };

            // 已退出的成员只保留退群前的只读历史：最后一条消息和未读数都
            // 必须卡在 `left_at`，否则他一轮询就能看到退群之后的所有内容。
            let left_at = if membership.is_active() {
                None
            } else {
                membership.left_at
            };

            let last = self.msgs.last_message(&conversation.id, left_at).await?;

            // 隐藏记录：两种删除方式各自过滤
            let hide = self.hides.get(actor_id, &conversation.id).await?;

            // 「删除会话」——彻底不显示
            if hide.as_ref().map(|h| h.hidden_entirely).unwrap_or(false) {
                continue;
            }

            // 「删除聊天记录」——隐藏到某个 seq。
            //
            // 判断依据是「最后一条消息的 seq 有没有超过隐藏线」：
            //   - 没超过 → 说明删完之后没有新消息，整条会话不该出现
            //   - 超过了 → 有新消息了，会话重新出现（但老消息仍然对他不可见，
            //              这个过滤在 ListHistory 里做）
            if let (Some(h), Some(latest)) = (hide.as_ref(), last.as_ref()) {
                if latest.seq <= h.hidden_before_seq {
                    continue;
                }
            }

            let position = self.reads.get(actor_id, &conversation.id).await?;
            let last_read = position.map(|p| p.last_read_seq).unwrap_or(0);

            // 「删除聊天记录」之后，隐藏线之前的消息对他不可见，也不能算进
            // 未读：删掉 50 条、对方再发 1 条，未读数应该是 1，不是 51。
            let visible_floor = last_read.max(
                hide.as_ref()
                    .map(|h| h.hidden_before_seq)
                    .unwrap_or(0),
            );

            // 退群之后不该再有「未读」——他没资格读了
            let unread = if left_at.is_some() {
                0
            } else {
                match &last {
                    Some(_) => self.msgs.count_after(&conversation.id, visible_floor).await?,
                    None => 0,
                }
            };

            let dissolved = conversation.is_dissolved();
            summaries.push(ConversationSummary {
                conversation,
                membership,
                display_title: title,
                peer,
                last_message: last,
                unread_count: unread,
                dissolved,
            });
        }

        // 有消息的按最后一条消息时间倒序；没消息的用创建时间排在后面。
        summaries.sort_by_key(|s| {
            std::cmp::Reverse(
                s.last_message
                    .as_ref()
                    .map(|m| m.created_at)
                    .unwrap_or(s.conversation.created_at),
            )
        });

        Ok(summaries)
    }

    /// 私聊的对方。群聊返回 `None`。
    async fn peer(&self, conversation: &Conversation, actor_id: &UserId) -> Result<Option<User>> {
        if !conversation.is_direct() {
            return Ok(None);
        }
        for member in self.convs.list_members(&conversation.id, false).await? {
            if member.user_id == *actor_id {
                continue;
            }
            if let Some(user) = self.users.get_by_id(&member.user_id).await? {
                return Ok(Some(user));
            }
        }
        Ok(None)
    }
}

/// 删除聊天记录。
///
/// ## 语义
///
/// **只影响调用者自己**。把「隐藏到当前最后一条的 seq」记下来，之后
/// 查历史时过滤掉更早的消息。消息本身不从数据库删，别人那边不受影响。
///
/// ## 为什么不是真删
///
/// 群聊里 A 删掉的消息，B 还想看。真要支持「双方都删」得先有权限模型
/// （谁能删谁说的话），那是另一个功能。
///
/// ## 删完之后会话会消失吗
///
/// 会。列表查询里判断「最后一条的 seq 有没有超过隐藏线」，没超过就不显示。
/// 有新消息时 `last_seq` 变大，会话自动重新出现——但老消息仍然不可见。
///
/// 这个行为和 QQ 一致：删了聊天记录，会话从列表消失；对方再说话，会话
/// 回来，但只能看到新的那条。
pub struct HideMessages {
    convs: Arc<dyn ConversationStore>,
    msgs: Arc<dyn MessageStore>,
    hides: Arc<dyn ConversationHideStore>,
}

impl HideMessages {
    pub fn new(
        convs: Arc<dyn ConversationStore>,
        msgs: Arc<dyn MessageStore>,
        hides: Arc<dyn ConversationHideStore>,
    ) -> Self {
        Self { convs, msgs, hides }
    }

    /// 返回隐藏到哪个 seq。
    pub async fn execute(
        &self,
        actor_id: &UserId,
        conversation_id: &ConversationId,
    ) -> Result<i64> {
        let _conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;

        // 必须是**活跃**成员。已退出的人不能删——他本来也看不到新消息，
        // 让他删会让「隐藏线」和退群时间混在一起，语义混乱。
        //
        // 注意这里不能用 `can_read`：它的语义是「有成员记录就能读」，包含
        // 已退出的人。之前就是用错成 can_read，注释写的规则根本没执行。
        let membership = self.convs.get_membership(conversation_id, actor_id).await?;
        if !membership.as_ref().map(|m| m.is_active()).unwrap_or(false) {
            return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
        }

        // 隐藏到当前最后一条。没有消息时是 0（等于不隐藏任何东西，
        // 但会话本来也没内容，列表会显示「还没有消息」）。
        let hidden_before = self
            .msgs
            .last_message(conversation_id, None)
            .await?
            .map(|m| m.seq)
            .unwrap_or(0);

        let mut hide = self
            .hides
            .get(actor_id, conversation_id)
            .await?
            .unwrap_or_else(|| ConversationHide::none(actor_id.clone(), conversation_id.clone()));
        hide.hidden_before_seq = hidden_before;
        self.hides.upsert(&hide).await?;

        Ok(hidden_before)
    }
}

/// 删除会话。
///
/// ## 只允许已解散的群
///
/// 私聊和活跃的群不能删。理由是：删了之后别人发消息，用户收不到提醒，
/// 会以为服务器坏了。已解散的群不会有新消息（服务端拒绝发送），删掉
/// 就真的不会回来了。
///
/// 想「不看某个活跃会话」，正确做法是「删除聊天记录」——它会随新消息
/// 自动回来。
pub struct HideConversation {
    convs: Arc<dyn ConversationStore>,
    hides: Arc<dyn ConversationHideStore>,
}

impl HideConversation {
    pub fn new(convs: Arc<dyn ConversationStore>, hides: Arc<dyn ConversationHideStore>) -> Self {
        Self { convs, hides }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        conversation_id: &ConversationId,
    ) -> Result<()> {
        let conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;

        let membership = self.convs.get_membership(conversation_id, actor_id).await?;
        if !can_read(membership.as_ref()) {
            return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
        }

        if !conversation.is_dissolved() {
            return Err(AppError::conflict(
                conv::NOT_DISSOLVED,
                "这个会话还没解散，不能删除。不想看的话用「删除聊天记录」",
            ));
        }

        let mut hide = self
            .hides
            .get(actor_id, conversation_id)
            .await?
            .unwrap_or_else(|| ConversationHide::none(actor_id.clone(), conversation_id.clone()));
        hide.hidden_entirely = true;
        self.hides.upsert(&hide).await?;

        Ok(())
    }
}

pub struct GetConversation {
    convs: Arc<dyn ConversationStore>,
    users: Arc<dyn UserStore>,
}

impl GetConversation {
    pub fn new(convs: Arc<dyn ConversationStore>, users: Arc<dyn UserStore>) -> Self {
        Self { convs, users }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        conversation_id: &ConversationId,
    ) -> Result<ConversationDetail> {
        let conversation = require_conversation(self.convs.as_ref(), conversation_id).await?;
        let membership = self.convs.get_membership(conversation_id, actor_id).await?;
        if !can_read(membership.as_ref()) {
            return Err(AppError::forbidden(conv::NOT_MEMBER, "你不在这个会话里"));
        }

        // active_only = false：详情页要显示「谁曾经在这个群里」
        let mut members = Vec::new();
        for member in self.convs.list_members(conversation_id, false).await? {
            if let Some(user) = self.users.get_by_id(&member.user_id).await? {
                members.push(MemberView {
                    membership: member,
                    user,
                });
            }
        }
        Ok(ConversationDetail {
            conversation,
            members,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_domain::identity::{OwnerType, UserKind};
    use chat_domain::shared::Timestamp;

    fn user(id: &str, kind: UserKind, owner: Option<&str>) -> User {
        User {
            id: UserId::new(id),
            handle: id.to_string(),
            display_name: id.to_string(),
            kind,
            owner_type: OwnerType::User,
            owner_id: owner.map(UserId::new),
            password_hash: None,
            avatar_url: None,
            is_admin: false,
            created_at: Timestamp(0),
            deleted_at: None,
        }
    }

    #[test]
    fn human_owns_own_group() {
        let u = user("alice", UserKind::Human, None);
        assert_eq!(owner_for(&u).unwrap(), UserId::new("alice"));
    }

    #[test]
    fn agent_group_owned_by_its_owner() {
        let bot = user("bot", UserKind::Agent, Some("alice"));
        assert_eq!(owner_for(&bot).unwrap(), UserId::new("alice"));
    }

    #[test]
    fn platform_agent_cannot_create_group() {
        // 平台 agent 没有所有者，建出来的群会没有人类管理者
        let shared = user("shared", UserKind::Agent, None);
        let err = owner_for(&shared).unwrap_err();
        assert_eq!(err.code, conv::AGENT_CANNOT_OWN);
    }
}
