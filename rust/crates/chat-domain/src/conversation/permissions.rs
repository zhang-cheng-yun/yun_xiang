//! 会话权限判定。
//!
//! 这里是「谁能做什么」的唯一实现。接入层不允许自己判断角色，必须调这里。
//!
//! 设计选择：所有函数都只接收 `Membership` 和 `Conversation`，不接收
//! `User`。原因是 `domain::conversation` 不能依赖 `domain::identity`
//! （同层模块互不依赖）。需要用户信息的地方（比如「agent 不能当群主」）
//! 由应用层先算好，再传 `UserId` 进来。

use crate::conversation::models::{Conversation, ConversationKind, MemberRole, Membership};
use crate::shared::UserId;

pub fn role_rank(role: MemberRole) -> u8 {
    role.rank()
}

pub fn is_at_least(role: MemberRole, threshold: MemberRole) -> bool {
    role_rank(role) >= role_rank(threshold)
}

/// 能读的条件：有成员记录。
///
/// 注意已退出（`left_at` 非空）的成员仍然有记录，所以仍然能读。
/// 这是产品决定：退群后保留只读历史。
pub fn can_read(membership: Option<&Membership>) -> bool {
    membership.is_some()
}

/// 能发消息的条件：是活跃成员，且会话没解散。
pub fn can_send(membership: Option<&Membership>, conversation: &Conversation) -> bool {
    match membership {
        Some(m) => m.is_active() && !conversation.is_dissolved(),
        None => false,
    }
}

/// 能拉人的条件：是群聊，且能发消息。
///
/// ## 为什么私聊不能拉人
///
/// 私聊的存在前提是「一对一」——`direct_key` 的唯一约束就是按这个前提建的。
/// 一旦允许往私聊里加人，这个会话就变成了三人私聊：`peer()` 只能随便挑一个
/// 当「对方」，标题、已读、推送对象全都会错。要多人聊天就建群。
///
/// 第一阶段不做「只有管理员能拉人」的限制。理由是这类小群如果每次拉人都
/// 要找管理员，用起来很别扭。以后要收紧，只改这一个函数。
pub fn can_invite(membership: Option<&Membership>, conversation: &Conversation) -> bool {
    conversation.kind == ConversationKind::Group && can_send(membership, conversation)
}

/// 能踢人的条件。
///
/// 规则：
/// - 只有群聊能踢人（私聊没有「踢」这回事，走「退出」）；
/// - 群主可以踢管理员和普通成员；
/// - 管理员只能踢普通成员；
/// - 不能踢自己（自己走用「退出」）；
/// - 会话解散后谁也不能踢。
pub fn can_kick(
    actor: Option<&Membership>,
    target: Option<&Membership>,
    conversation: &Conversation,
) -> bool {
    let (Some(actor), Some(target)) = (actor, target) else {
        return false;
    };
    if conversation.kind != ConversationKind::Group || conversation.is_dissolved() {
        return false;
    }
    if !actor.is_active() || !target.is_active() {
        return false;
    }
    if actor.user_id == target.user_id {
        return false;
    }
    match actor.role {
        MemberRole::Owner => true,
        MemberRole::Admin => target.role == MemberRole::Member,
        MemberRole::Member => false,
    }
}

/// 能改角色（含转让群主）的条件：只有群聊的群主能改，且不能改自己。
pub fn can_set_role(
    actor: Option<&Membership>,
    target: Option<&Membership>,
    conversation: &Conversation,
) -> bool {
    let (Some(actor), Some(target)) = (actor, target) else {
        return false;
    };
    if conversation.kind != ConversationKind::Group || conversation.is_dissolved() {
        return false;
    }
    if !actor.is_active() || !target.is_active() {
        return false;
    }
    if actor.role != MemberRole::Owner {
        return false;
    }
    actor.user_id != target.user_id
}

/// 能配置某个 agent 的主动发言策略的条件。
///
/// 这是产品里一条比较细的规则：
///
/// - 如果那个 agent 是普通成员：群主和管理员都能配置；
/// - 如果那个 agent 是管理员：只有群主能配置。
///
/// 理由：管理员不该有权放开另一个管理员级别的 agent 的发言限制，否则两个
/// 管理员可以互相放宽，绕开群主。
pub fn can_configure_agent(
    actor: Option<&Membership>,
    agent: Option<&Membership>,
    conversation: &Conversation,
) -> bool {
    let (Some(actor), Some(agent)) = (actor, agent) else {
        return false;
    };
    if conversation.is_dissolved() {
        return false;
    }
    if !actor.is_active() || !agent.is_active() {
        return false;
    }
    if agent.role == MemberRole::Admin {
        return actor.role == MemberRole::Owner;
    }
    is_at_least(actor.role, MemberRole::Admin)
}

/// 能解散的条件：群聊的群主，且会话还没解散。
///
/// 私聊不能解散——「解散」在客户端是删掉整个会话的语义，私聊一旦解散，
/// 两个人就再也开不出新的私聊（`direct_key` 还在，创建时会直接返回这条
/// 已解散的会话），等于永久断交。
pub fn can_dissolve(actor: Option<&Membership>, conversation: &Conversation) -> bool {
    match actor {
        Some(m) => {
            conversation.kind == ConversationKind::Group
                && m.is_active()
                && m.role == MemberRole::Owner
                && !conversation.is_dissolved()
        }
        None => false,
    }
}

/// 能不能改群名。
///
/// ## 谁能改
///
/// **群主和管理员**。普通成员不行。
///
/// ## 为什么不是所有人都能改
///
/// 微信是所有人都能改群名——这在熟人小群里没问题，但群一大就会有人
/// 乱改（改成广告、改成和内容无关的名字）。群主/管理员是「对这个群
/// 负责的人」，让他们管名字是合理的责任划分。
///
/// 想改成「所有人都能改」的话，把这个函数改成 `can_send` 的判断即可。
///
/// ## 私聊不能改
///
/// 私聊的「标题」是对方的显示名，动态算出来的（见 `display_title`），
/// 不存在「改私聊名字」这回事。
pub fn can_rename(actor: Option<&Membership>, conversation: &Conversation) -> bool {
    match actor {
        Some(m) => {
            m.is_active()
                && conversation.kind == ConversationKind::Group
                && !conversation.is_dissolved()
                && is_at_least(m.role, MemberRole::Admin)
        }
        None => false,
    }
}

/// 私聊唯一键。
///
/// 两个 ID 排序后拼接。排序保证 (A,B) 和 (B,A) 得到同一个键，数据库上的
/// 唯一约束因此能保证「同一对用户只有一个私聊」。
///
/// 用 `|` 分隔，因为 ULID 只含大写字母和数字，不会撞上。
pub fn direct_key_for(first: &UserId, second: &UserId) -> String {
    if first.as_str() <= second.as_str() {
        format!("{}|{}", first.as_str(), second.as_str())
    } else {
        format!("{}|{}", second.as_str(), first.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::models::{ConversationKind, HistoryVisibility, Visibility};
    use crate::shared::{ConversationId, Timestamp};

    fn conversation(dissolved: bool) -> Conversation {
        Conversation {
            id: ConversationId::new("c1"),
            kind: ConversationKind::Group,
            title: Some("测试群".to_string()),
            created_by: UserId::new("u1"),
            direct_key: None,
            visibility: Visibility::Private,
            history_visibility: HistoryVisibility::AfterJoin,
            rich_freeze_after_seconds: 604_800,
            dissolved_at: if dissolved {
                Some(Timestamp(1_000))
            } else {
                None
            },
            created_at: Timestamp(0),
        }
    }

    fn member(uid: &str, role: MemberRole, left: bool) -> Membership {
        Membership {
            conversation_id: ConversationId::new("c1"),
            user_id: UserId::new(uid),
            role,
            joined_at: Timestamp(0),
            left_at: if left { Some(Timestamp(500)) } else { None },
        }
    }

    #[test]
    fn read_requires_membership_even_if_left() {
        let conv = conversation(false);
        assert!(can_read(Some(&member("u1", MemberRole::Member, false))));
        // 已退出仍能读（保留只读历史）
        assert!(can_read(Some(&member("u1", MemberRole::Member, true))));
        assert!(!can_read(None));
        let _ = conv;
    }

    #[test]
    fn send_requires_active_member_and_open_conversation() {
        let open = conversation(false);
        let closed = conversation(true);
        let active = member("u1", MemberRole::Member, false);
        let left = member("u1", MemberRole::Member, true);

        assert!(can_send(Some(&active), &open));
        assert!(!can_send(Some(&left), &open));
        assert!(!can_send(Some(&active), &closed));
        assert!(!can_send(None, &open));
    }

    #[test]
    fn invite_matches_send() {
        let conv = conversation(false);
        let m = member("u1", MemberRole::Member, false);
        assert_eq!(can_invite(Some(&m), &conv), can_send(Some(&m), &conv));
    }

    #[test]
    fn owner_can_kick_admin_and_member() {
        let conv = conversation(false);
        let owner = member("u1", MemberRole::Owner, false);
        assert!(can_kick(
            Some(&owner),
            Some(&member("u2", MemberRole::Admin, false)),
            &conv
        ));
        assert!(can_kick(
            Some(&owner),
            Some(&member("u3", MemberRole::Member, false)),
            &conv
        ));
    }

    #[test]
    fn admin_can_only_kick_member() {
        let conv = conversation(false);
        let admin = member("u1", MemberRole::Admin, false);
        assert!(can_kick(
            Some(&admin),
            Some(&member("u2", MemberRole::Member, false)),
            &conv
        ));
        assert!(!can_kick(
            Some(&admin),
            Some(&member("u2", MemberRole::Admin, false)),
            &conv
        ));
        assert!(!can_kick(
            Some(&admin),
            Some(&member("u2", MemberRole::Owner, false)),
            &conv
        ));
    }

    #[test]
    fn member_cannot_kick_anyone() {
        let conv = conversation(false);
        let m = member("u1", MemberRole::Member, false);
        assert!(!can_kick(
            Some(&m),
            Some(&member("u2", MemberRole::Member, false)),
            &conv
        ));
    }

    #[test]
    fn cannot_kick_self_or_after_dissolve() {
        let conv = conversation(false);
        let owner = member("u1", MemberRole::Owner, false);
        assert!(!can_kick(Some(&owner), Some(&owner), &conv));

        let closed = conversation(true);
        assert!(!can_kick(
            Some(&owner),
            Some(&member("u2", MemberRole::Member, false)),
            &closed
        ));
    }

    #[test]
    fn only_owner_can_set_role_and_not_self() {
        let conv = conversation(false);
        let owner = member("u1", MemberRole::Owner, false);
        let admin = member("u2", MemberRole::Admin, false);
        let target = member("u3", MemberRole::Member, false);

        assert!(can_set_role(Some(&owner), Some(&target), &conv));
        assert!(!can_set_role(Some(&admin), Some(&target), &conv));
        assert!(!can_set_role(Some(&owner), Some(&owner), &conv));
    }

    #[test]
    fn configure_agent_has_two_tiers() {
        let conv = conversation(false);
        let owner = member("u1", MemberRole::Owner, false);
        let admin = member("u2", MemberRole::Admin, false);
        let plain_agent = member("a1", MemberRole::Member, false);
        let admin_agent = member("a2", MemberRole::Admin, false);

        // 普通 agent：群主和管理员都能配置
        assert!(can_configure_agent(Some(&owner), Some(&plain_agent), &conv));
        assert!(can_configure_agent(Some(&admin), Some(&plain_agent), &conv));

        // 管理员级 agent：只有群主能配置
        assert!(can_configure_agent(Some(&owner), Some(&admin_agent), &conv));
        assert!(!can_configure_agent(
            Some(&admin),
            Some(&admin_agent),
            &conv
        ));
    }

    #[test]
    fn dissolve_requires_owner() {
        let conv = conversation(false);
        assert!(can_dissolve(
            Some(&member("u1", MemberRole::Owner, false)),
            &conv
        ));
        assert!(!can_dissolve(
            Some(&member("u1", MemberRole::Admin, false)),
            &conv
        ));
        assert!(!can_dissolve(
            Some(&member("u1", MemberRole::Owner, true)),
            &conv
        ));
        assert!(!can_dissolve(None, &conv));
    }

    #[test]
    fn direct_key_is_order_independent() {
        let a = UserId::new("01AAA");
        let b = UserId::new("01BBB");
        assert_eq!(direct_key_for(&a, &b), direct_key_for(&b, &a));
        assert_eq!(direct_key_for(&a, &b), "01AAA|01BBB");
        assert_eq!(direct_key_for(&b, &a), "01AAA|01BBB");
    }

    /// 私聊不能被当成群管理：拉人、踢人、改角色、解散都必须拒绝。
    ///
    /// 之前这四个函数只看角色，私聊创建者是 `owner`，于是他能往私聊里加
    /// 第三人（对方能看到全部历史）、能把对方踢出去、甚至能「解散」私聊。
    #[test]
    fn direct_conversation_has_no_group_management() {
        let mut conv = conversation(false);
        conv.kind = ConversationKind::Direct;
        conv.title = None;
        conv.direct_key = Some("01AAA|01BBB".to_string());

        let owner = member("u1", MemberRole::Owner, false);
        let other = member("u2", MemberRole::Member, false);
        let stranger = member("u3", MemberRole::Member, false);

        // 能读、能发——只是没有管理动作
        assert!(can_read(Some(&owner)));
        assert!(can_send(Some(&owner), &conv));

        assert!(!can_invite(Some(&owner), &conv));
        assert!(!can_kick(Some(&owner), Some(&other), &conv));
        assert!(!can_set_role(Some(&owner), Some(&other), &conv));
        assert!(!can_dissolve(Some(&owner), &conv));

        // 陌生人当然也不行
        assert!(!can_invite(Some(&stranger), &conv));
    }
}
