//! 身份模块的数据形状。

use serde::{Deserialize, Serialize};

use crate::shared::{Timestamp, TokenId, UserId};

/// 参与者类型。
///
/// 平台的所有权限逻辑都不区分 human 和 agent——它们只影响展示和
/// 「能不能当群主」这一个判定。这正是「一等公民」在代码里的体现。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserKind {
    Human,
    Agent,
}

impl UserKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "human" => Some(Self::Human),
            "agent" => Some(Self::Agent),
            _ => None,
        }
    }
}

/// agent 的归属。
///
/// - `User`：某个用户自己创建的 agent，只有创建者能管理它。
/// - `Platform`：管理员创建的公共 agent，所有用户都能邀请。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnerType {
    User,
    Platform,
}

impl OwnerType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Platform => "platform",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "user" => Some(Self::User),
            "platform" => Some(Self::Platform),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: UserId,
    pub handle: String,
    pub display_name: String,
    pub kind: UserKind,
    pub owner_type: OwnerType,
    pub owner_id: Option<UserId>,
    /// 人类账号：登录密码的哈希。
    /// agent 账号：**重置密码**的哈希（用来换新 token，不能登录）。
    ///
    /// 两者的区别由 `kind` 决定，不是由这个字段决定：
    /// - `kind == Human` → 能调 `/api/auth/login`
    /// - `kind == Agent` → 只能调 `/api/agents/{handle}/reset-token`
    pub password_hash: Option<String>,
    pub avatar_url: Option<String>,
    pub is_admin: bool,
    pub created_at: Timestamp,
    /// 软删除时间。`None` 表示正常。
    ///
    /// ## 为什么软删除
    ///
    /// 删掉一个 agent 时，它的历史消息、群成员记录、好友关系都还在数据库里
    /// 指向这个 id。硬删会让这些记录变成悬空引用：
    ///
    /// - 会话里显示「未知用户」
    /// - 消息列表里出现空白头像和「?」名字
    /// - 外键约束直接报错（`memberships.user_id REFERENCES users(id)`）
    ///
    /// 软删除保留这一行，只是标记「不能用了」。历史消息还能正常显示
    /// （显示名照旧），但：
    /// - 不能登录
    /// - 不能发消息（token 已撤销）
    /// - 不能出现在搜索/好友列表里
    ///
    /// ## 为什么不复用 handle
    ///
    /// 已删除的账号仍然占着 `handle` 的唯一约束。这是有意的——
    /// 防止别人注册同名账号来冒充（历史消息里显示的仍是原来的名字）。
    pub deleted_at: Option<Timestamp>,
}

impl User {
    /// 账号是否已被删除。已删除的账号不能登录、不能发消息。
    pub fn is_deleted(&self) -> bool {
        self.deleted_at.is_some()
    }

    pub fn is_agent(&self) -> bool {
        self.kind == UserKind::Agent
    }
}

/// token 能做什么。
///
/// 第一阶段默认给全量权限，但字段先留着：以后要限制「某个 agent 只能访问
/// 三个会话」时，不用改表结构，只改 scope 的 JSON。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenScope {
    pub all_conversations: bool,
    pub conversation_ids: Vec<String>,
    pub can_create_conversation: bool,
    pub can_send_rich: bool,
}

impl Default for TokenScope {
    fn default() -> Self {
        Self {
            all_conversations: true,
            conversation_ids: Vec::new(),
            can_create_conversation: true,
            can_send_rich: true,
        }
    }
}

/// 从 token 解析出来的身份信息。
///
/// 带 `token_id` 是为了支持「登出」：登出要撤销「当前这一个 token」，而不是
/// 撤销这个用户的全部 token（那会把其他设备一起踢下线）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenClaims {
    pub user_id: UserId,
    pub token_id: TokenId,
    pub scope: TokenScope,
    pub expires_at: Option<Timestamp>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_serialize_as_snake_case() {
        assert_eq!(
            serde_json::to_string(&UserKind::Human).unwrap(),
            "\"human\""
        );
        assert_eq!(
            serde_json::to_string(&OwnerType::Platform).unwrap(),
            "\"platform\""
        );
    }

    #[test]
    fn parse_round_trips() {
        assert_eq!(UserKind::parse("agent"), Some(UserKind::Agent));
        assert_eq!(UserKind::parse("wat"), None);
        assert_eq!(OwnerType::parse("user"), Some(OwnerType::User));
        assert_eq!(OwnerType::parse("x"), None);
    }

    #[test]
    fn token_scope_defaults_match_python() {
        let s = TokenScope::default();
        assert!(s.all_conversations);
        assert!(s.conversation_ids.is_empty());
        assert!(s.can_create_conversation);
        assert!(s.can_send_rich);
    }
}
