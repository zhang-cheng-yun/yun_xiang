//! 会话模块的数据形状。

use serde::{Deserialize, Serialize};

use crate::shared::{ConversationId, Timestamp, UserId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationKind {
    Direct,
    Group,
}

impl ConversationKind {
    /// 对外/入库用的字符串。和 `#[serde(rename_all = "snake_case")]` 保持一致，
    /// 改一个必须改另一个。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Group => "group",
        }
    }
}

/// 三级角色。
///
/// - `Owner`：群主。能解散群、能配置管理员级别的 agent、能转让群主。
/// - `Admin`：管理员。能踢普通成员、能配置普通 agent。
/// - `Member`：普通成员。能发消息、能邀请。
///
/// 注意：agent 不能是 owner（由应用层在建群时强制）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberRole {
    // 派生顺序就是权限顺序：Member < Admin < Owner。
    // 这让 `role_rank` 不需要手写映射表，`actor.role >= MemberRole::Admin`
    // 这样的比较也直接可用。
    Member,
    Admin,
    Owner,
}

impl MemberRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Admin => "admin",
            Self::Member => "member",
        }
    }

    /// 角色等级。数值越大权限越高。
    pub fn rank(self) -> u8 {
        match self {
            Self::Member => 0,
            Self::Admin => 1,
            Self::Owner => 2,
        }
    }
}

/// 新成员能不能看到入群前的消息。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryVisibility {
    /// 全部可见，像 Discord 默认。
    Open,
    /// 只能看入群后的，像很多企业 IM。
    AfterJoin,
}

impl HistoryVisibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::AfterJoin => "after_join",
        }
    }
}

/// 会话的可见性。
///
/// 第一阶段只有 `Private`。`Public` 的字段先留，以后加「发现页」时不用改表。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Private,
    Public,
}

impl Visibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Public => "public",
        }
    }
}

/// 富消息默认冻结时间：7 天。建群时可以覆盖。
pub const DEFAULT_RICH_FREEZE_SECONDS: u64 = 604_800;

/// 群成员上限（含群主）。50 人以内的扇出可以全放在内存里。
pub const MAX_GROUP_MEMBERS: usize = 50;

/// 群成员下限（含群主）。
///
/// ## 为什么是 3 而不是 2
///
/// 3 个人才是「群」——有一个第三方在，成员之间的发言才有意义。
///
/// 2 个人的群和私聊在功能上完全重合，但少了几样东西：
/// - 私聊有 `direct_key`，同两个人只会有一个会话；2 人群可以建无数个
/// - 私聊要求好友关系，2 人群不要求
///
/// 允许 2 人群会让用户困惑「这两个有什么区别」。要两人对话就用私聊。
///
/// ## 为什么不是更严格
///
/// 有人会用「3 人群」做小圈子（家庭、项目组），3 是最小的有意义规模。
pub const MIN_GROUP_MEMBERS: usize = 3;


#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    pub id: ConversationId,
    pub kind: ConversationKind,
    pub title: Option<String>,
    pub created_by: UserId,
    /// 私聊的唯一键：两个 user_id 排序后拼接。群聊为 `None`。
    ///
    /// 数据库上对它加唯一约束，保证同一对用户只有一个私聊。
    pub direct_key: Option<String>,
    pub visibility: Visibility,
    pub history_visibility: HistoryVisibility,
    pub rich_freeze_after_seconds: u64,
    pub dissolved_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

impl Conversation {
    /// 新建一个群：私有、历史全可见、富消息按默认时长冻结。
    ///
    /// 这三个「默认值」以前在建群和建私聊两处各写一遍字面量，改一个容易漏另一个。
    pub fn new_group(
        id: ConversationId,
        title: impl Into<String>,
        created_by: UserId,
        now: Timestamp,
    ) -> Self {
        Self {
            id,
            kind: ConversationKind::Group,
            title: Some(title.into()),
            created_by,
            direct_key: None,
            visibility: Visibility::Private,
            history_visibility: HistoryVisibility::Open,
            rich_freeze_after_seconds: DEFAULT_RICH_FREEZE_SECONDS,
            dissolved_at: None,
            created_at: now,
        }
    }

    /// 新建一个私聊。`direct_key` 由 `permissions::direct_key_for` 生成。
    pub fn new_direct(
        id: ConversationId,
        created_by: UserId,
        direct_key: String,
        now: Timestamp,
    ) -> Self {
        Self {
            id,
            kind: ConversationKind::Direct,
            title: None,
            created_by,
            direct_key: Some(direct_key),
            visibility: Visibility::Private,
            history_visibility: HistoryVisibility::Open,
            rich_freeze_after_seconds: DEFAULT_RICH_FREEZE_SECONDS,
            dissolved_at: None,
            created_at: now,
        }
    }

    pub fn is_dissolved(&self) -> bool {
        self.dissolved_at.is_some()
    }

    pub fn is_direct(&self) -> bool {
        self.kind == ConversationKind::Direct
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Membership {
    pub conversation_id: ConversationId,
    pub user_id: UserId,
    pub role: MemberRole,
    pub joined_at: Timestamp,
    /// 离开时间。非 `None` 表示已退群或被踢，此时只读。
    pub left_at: Option<Timestamp>,
}

impl Membership {
    /// 一条「在群里且没退出」的成员关系。
    ///
    /// 之前这个五字段字面量在用例里写了 7 遍，每次都要记得 `left_at: None`。
    pub fn active(
        conversation_id: ConversationId,
        user_id: UserId,
        role: MemberRole,
        joined_at: Timestamp,
    ) -> Self {
        Self {
            conversation_id,
            user_id,
            role,
            joined_at,
            left_at: None,
        }
    }

    pub fn is_active(&self) -> bool {
        self.left_at.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_order_matches_rank() {
        assert!(MemberRole::Member < MemberRole::Admin);
        assert!(MemberRole::Admin < MemberRole::Owner);
        assert_eq!(MemberRole::Member.rank(), 0);
        assert_eq!(MemberRole::Owner.rank(), 2);
    }

    #[test]
    fn role_serializes_as_snake_case() {
        assert_eq!(
            serde_json::to_string(&MemberRole::Owner).unwrap(),
            "\"owner\""
        );
        assert_eq!(
            serde_json::to_string(&HistoryVisibility::AfterJoin).unwrap(),
            "\"after_join\""
        );
    }

    #[test]
    fn defaults_match_python() {
        assert_eq!(DEFAULT_RICH_FREEZE_SECONDS, 604_800);
        assert_eq!(MAX_GROUP_MEMBERS, 50);
    }
}
