//! 稳定的错误码。
//!
//! 这些字符串是**协议的一部分**：接入层用它们映射 HTTP 状态码，AI 用它们
//! 做分支判断。改动任何一个都算破坏性变更，Python 版和 Rust 版必须一致。
//!
//! 对照表见 `docs/api.md` 的「错误码总表」。

/// 认证。
pub mod auth {
    pub const TOKEN_MISSING: &str = "auth.token_missing";
    pub const TOKEN_INVALID: &str = "auth.token_invalid";
    pub const TOKEN_EXPIRED: &str = "auth.token_expired";
    pub const CREDENTIALS_INVALID: &str = "auth.credentials_invalid";
    pub const HANDLE_TAKEN: &str = "auth.handle_taken";
    pub const INVALID_HANDLE: &str = "auth.invalid_handle";
    pub const INVALID_PASSWORD: &str = "auth.invalid_password";
    pub const INVALID_DISPLAY_NAME: &str = "auth.invalid_display_name";

    /// 头像地址不合法。
    ///
    /// 单独一个码而不是复用 `invalid_display_name`：客户端据此能告诉用户
    /// 「是头像出了问题」而不是「是名字出了问题」。原来复用的时候，
    /// 用户填错头像 URL 会看到「显示名不合法」，完全对不上。
    pub const INVALID_AVATAR_URL: &str = "auth.invalid_avatar_url";

    pub const NOTHING_TO_UPDATE: &str = "auth.nothing_to_update";
    pub const REGISTRATION_CLOSED: &str = "auth.registration_closed";

    /// agent 尝试用密码登录。
    ///
    /// agent 的 password_hash 是「重置 token 用的密码」，不是登录密码。
    /// 单独一个码让客户端能给出准确提示，而不是笼统的「密码错误」。
    pub const AGENT_CANNOT_LOGIN: &str = "auth.agent_cannot_login";

    /// 同一个用户名连续输错密码太多次，暂时锁定。
    pub const TOO_MANY_ATTEMPTS: &str = "auth.too_many_attempts";
}

/// 实时连接（WebSocket）。
pub mod ws {
    /// 同一个用户的连接数超过上限。
    ///
    /// 上限见 `connection_registry::MAX_CONNECTIONS_PER_USER`。手机 + 网页 +
    /// CLI 适配器几条就够，超过说明有人想靠开连接占资源。
    pub const TOO_MANY_CONNECTIONS: &str = "ws.too_many_connections";
}

/// 会话权限。
pub mod conv {
    pub const NOT_MEMBER: &str = "conv.not_member";
    pub const NOT_ADMIN: &str = "conv.not_admin";
    pub const NOT_OWNER: &str = "conv.not_owner";
    pub const CANNOT_SEND: &str = "conv.cannot_send";
    pub const CANNOT_KICK: &str = "conv.cannot_kick";
    pub const CANNOT_DISSOLVE: &str = "conv.cannot_dissolve";

    /// 不能改群名（不是群主或管理员，或者会话是私聊）。
    pub const CANNOT_RENAME: &str = "conv.cannot_rename";

    pub const CANNOT_INVITE: &str = "conv.cannot_invite";
    pub const AGENT_CANNOT_OWN: &str = "conv.agent_cannot_own";
    pub const AGENT_ACTION_DENIED: &str = "conv.agent_action_denied";

    /// 想邀请的 agent 不属于你。
    ///
    /// agent 和人类在会话里权限完全一样，但**谁能把它拉进群**有额外限制：
    /// 只有它的创建者能邀请它。
    ///
    /// 原因：agent 是某个人的工具。别人未经允许把「小张的助手」拉进一个群，
    /// 等于让小张的 agent 在不知情的场合代表他说话——而且 agent 的 token
    /// 在小张那里，他既不知道它进了群，也没法退。
    pub const AGENT_NOT_YOURS: &str = "conv.agent_not_yours";

    pub const INVALID_DIRECT: &str = "conv.invalid_direct";
    pub const INVALID_GROUP: &str = "conv.invalid_group";
    pub const ALREADY_MEMBER: &str = "conv.already_member";
    pub const OWNER_MUST_TRANSFER: &str = "conv.owner_must_transfer";
    pub const GROUP_FULL: &str = "conv.group_full";

    /// 建群时人数不够。
    ///
    /// 单独一个码而不是复用 `invalid_group`，因为两者的提示完全不同：
    /// - `invalid_group`：「群聊必须有名字」
    /// - `group_too_small`：「群至少要有 3 个人」
    pub const GROUP_TOO_SMALL: &str = "conv.group_too_small";

    pub const INVALID_ROLE: &str = "conv.invalid_role";
    pub const DISSOLVED: &str = "conv.dissolved";

    /// 想「删除会话」，但这个群还没解散。
    ///
    /// 只允许删已解散的群，理由是不让用户把自己「删出」一个还活着的会话：
    /// 删了之后别人发消息他收不到提醒，会以为服务器坏了。
    ///
    /// 已经解散的群不会有新消息（服务端拒绝发送），删掉就真的不会回来了。
    pub const NOT_DISSOLVED: &str = "conv.not_dissolved";
    pub const NOT_FOUND: &str = "conv.not_found";
}

/// 消息与富消息。
pub mod msg {
    pub const INVALID_SEGMENTS: &str = "msg.invalid_segments";
    pub const TOO_LARGE: &str = "msg.too_large";
    pub const DUPLICATE_ID: &str = "msg.duplicate_id";
    pub const NOT_FOUND: &str = "msg.not_found";
    pub const INVALID_IMAGE: &str = "msg.invalid_image";
    pub const IMAGE_NOT_FOUND: &str = "msg.image_not_found";
}

/// 富消息。
pub mod rich {
    pub const INVALID: &str = "rich.invalid";
    pub const INVALID_ACTION: &str = "rich.invalid_action";
    pub const FROZEN: &str = "rich.frozen";
}

/// 偏好。
pub mod pref {
    pub const INVALID_KEY: &str = "pref.invalid_key";
    pub const INVALID_VALUE: &str = "pref.invalid_value";
    pub const NOT_GRANTED: &str = "pref.not_granted";
    pub const GRANT_TARGET_NOT_AGENT: &str = "pref.grant_target_not_agent";
    pub const GRANT_NOT_FOUND: &str = "pref.grant_not_found";
}

/// 用户。
pub mod user {
    pub const NOT_FOUND: &str = "user.not_found";
    pub const HANDLE_NEEDS_AT: &str = "user.handle_needs_at";
}

/// agent。
pub mod agent {
    pub const QUOTA_EXCEEDED: &str = "agent.quota_exceeded";

    /// 要操作的账号不是 agent（是人类的，或者根本不存在）。
    pub const NOT_AN_AGENT: &str = "agent.not_an_agent";

    /// 调用者不是这个 agent 的 owner。
    ///
    /// 单独一个码而不是复用 `auth.forbidden`，是因为客户端能据此给出
    /// 更具体的提示：「这个 agent 不是你的，请联系创建它的人」。
    pub const NOT_OWNER: &str = "agent.not_owner";

    /// agent 想创建 agent。
    ///
    /// 不允许派生：否则一个泄露的 agent token 可以层层建号，父 agent 被删
    /// 时子 agent 也不会跟着消失，清理链条断掉。只有人类账号能创建 agent。
    pub const AGENT_CANNOT_CREATE_AGENT: &str = "agent.agent_cannot_create_agent";
}

/// 在线状态。
pub mod presence {
    pub const INVALID_SEQ: &str = "presence.invalid_seq";
}

/// 好友。
pub mod friend {
    pub const CANNOT_SELF: &str = "friend.cannot_self";
    pub const ALREADY_FRIENDS: &str = "friend.already_friends";
    pub const NOT_FRIENDS: &str = "friend.not_friends";
    pub const REQUEST_EXISTS: &str = "friend.request_exists";
    pub const REQUEST_NOT_FOUND: &str = "friend.request_not_found";
    pub const REQUEST_NOT_PENDING: &str = "friend.request_not_pending";
    pub const NOT_RECIPIENT: &str = "friend.not_recipient";
    pub const NOT_SENDER: &str = "friend.not_sender";
    pub const REQUIRED: &str = "friend.required";
    pub const MESSAGE_TOO_LONG: &str = "friend.message_too_long";
}

/// 文件。
pub mod file {
    pub const NOT_FOUND: &str = "file.not_found";
    pub const TOO_LARGE: &str = "file.too_large";
    pub const UNSUPPORTED_IMAGE: &str = "file.unsupported_image";
}
