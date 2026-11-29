//! 身份相关的用例实现。

use std::sync::{Arc, OnceLock};

use chat_capability::{Clock, IdGenerator, TokenStore, UserStore};
use chat_common::error_codes::{agent, auth, user};
use chat_common::errors::{AppError, Result};
use chat_common::Limits;
use chat_domain::identity::passwords::{hash_password, verify_password};
use chat_domain::identity::tokens::is_expired;
use chat_domain::identity::{
    normalize_handle, validate_display_name, validate_handle, validate_password, OwnerType,
    TokenClaims, TokenScope, User, UserKind,
};
use chat_domain::shared::{Timestamp, TokenId, UserId};

/// 用户不存在时也要跑一次密码校验，让响应时间不泄露「这个账号是否存在」。
///
/// 这个哈希在第一次用到时算一次，之后复用。
///
/// 代价：第一次登录失败会多花几十毫秒（argon2 本身就是几十毫秒）。
/// 可以接受——正常路径不受影响，只有「账号不存在」这一条冷路径会慢一次。
fn dummy_password_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| hash_password("dummy-password-used-only-for-timing"))
}

/// 注册一个人类账号。
///
/// 第一个注册的用户成为管理员。
///
/// **自助注册可以关闭**（`CHAT_ALLOW_OPEN_REGISTRATION=false`）。关闭后：
///
/// - 数据库为空时仍然允许（否则没人能创建第一个管理员，系统就锁死了）
/// - 管理员带自己的 token 调这个接口，可以继续给别人开账号
/// - 其他人一律被拒（`auth.registration_closed`）
///
/// 已知的竞态：两个请求同时到达时可能都读到 `count_all() == 0`，于是都成为
/// 管理员。自托管、几十人的场景下概率极低，不处理。
pub struct RegisterUser {
    users: Arc<dyn UserStore>,
    ids: Arc<dyn IdGenerator>,
    clock: Arc<dyn Clock>,
    allow_open_registration: bool,
}

impl RegisterUser {
    pub fn new(
        users: Arc<dyn UserStore>,
        ids: Arc<dyn IdGenerator>,
        clock: Arc<dyn Clock>,
        allow_open_registration: bool,
    ) -> Self {
        Self {
            users,
            ids,
            clock,
            allow_open_registration,
        }
    }

    pub async fn execute(
        &self,
        handle: &str,
        password: &str,
        display_name: &str,
        acting_as: Option<&UserId>,
    ) -> Result<User> {
        let is_first = self.users.count_all().await? == 0;

        if !is_first && !self.allow_open_registration {
            self.require_admin(acting_as).await?;
        }

        let normalized = normalize_handle(handle);
        validate_handle(&normalized)?;
        validate_password(password)?;

        let display = if display_name.trim().is_empty() {
            normalized.clone()
        } else {
            display_name.trim().to_string()
        };
        validate_display_name(&display)?;

        if self.users.get_by_handle(&normalized).await?.is_some() {
            return Err(AppError::conflict(auth::HANDLE_TAKEN, "用户名已被占用")
                .with_details("handle", normalized));
        }

        let user = User {
            id: UserId::new(self.ids.generate()),
            handle: normalized,
            display_name: display,
            kind: UserKind::Human,
            owner_type: OwnerType::User,
            owner_id: None,
            password_hash: Some(hash_password(password)),
            avatar_url: None,
            is_admin: is_first,
            created_at: self.clock.now(),
        };
        self.users.create(&user).await?;
        Ok(user)
    }

    async fn require_admin(&self, acting_as: Option<&UserId>) -> Result<()> {
        let Some(actor_id) = acting_as else {
            return Err(AppError::forbidden(
                auth::REGISTRATION_CLOSED,
                "注册已关闭，请联系管理员开通账号",
            )
            .with_details("hint", "管理员可以带自己的 token 调这个接口来创建账号"));
        };

        let actor = self.users.get_by_id(actor_id).await?;
        match actor {
            Some(a) if a.is_admin => Ok(()),
            _ => Err(
                AppError::forbidden(auth::REGISTRATION_CLOSED, "只有管理员能创建新账号")
                    .with_details("hint", "带管理员账号的 token 再试"),
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoginResult {
    pub token: String,
    pub user: User,
    pub expires_at: Timestamp,
}

pub struct Login {
    users: Arc<dyn UserStore>,
    tokens: Arc<dyn TokenStore>,
    clock: Arc<dyn Clock>,
    token_ttl_seconds: u64,
}

impl Login {
    pub fn new(
        users: Arc<dyn UserStore>,
        tokens: Arc<dyn TokenStore>,
        clock: Arc<dyn Clock>,
        token_ttl_seconds: u64,
    ) -> Self {
        Self {
            users,
            tokens,
            clock,
            token_ttl_seconds,
        }
    }

    pub async fn execute(&self, handle: &str, password: &str) -> Result<LoginResult> {
        let user = self.users.get_by_handle(&normalize_handle(handle)).await?;
        let stored = user.as_ref().and_then(|u| u.password_hash.clone());

        let (Some(user), Some(stored)) = (user, stored) else {
            // 走到这里说明账号不存在或是 agent（agent 没有密码）。
            // 仍然做一次哈希校验，保持响应时间一致。
            verify_password(password, dummy_password_hash());
            return Err(AppError::auth(
                auth::CREDENTIALS_INVALID,
                "用户名或密码不正确",
            ));
        };

        if !verify_password(password, &stored) {
            return Err(AppError::auth(
                auth::CREDENTIALS_INVALID,
                "用户名或密码不正确",
            ));
        }

        let expires_at =
            Timestamp(self.clock.now().as_millis() + (self.token_ttl_seconds as i64) * 1000);
        let raw = self
            .tokens
            .issue(&user.id, &TokenScope::default(), Some(expires_at))
            .await?;

        Ok(LoginResult {
            token: raw,
            user,
            expires_at,
        })
    }
}

pub struct VerifyToken {
    tokens: Arc<dyn TokenStore>,
    clock: Arc<dyn Clock>,
}

impl VerifyToken {
    pub fn new(tokens: Arc<dyn TokenStore>, clock: Arc<dyn Clock>) -> Self {
        Self { tokens, clock }
    }

    pub async fn execute(&self, raw: &str) -> Result<TokenClaims> {
        let record = self.tokens.resolve(raw).await?;
        let Some(record) = record else {
            return Err(AppError::auth(auth::TOKEN_INVALID, "token 无效"));
        };
        if is_expired(record.expires_at, self.clock.now()) {
            return Err(AppError::auth(auth::TOKEN_EXPIRED, "token 已过期"));
        }
        Ok(TokenClaims {
            user_id: record.user_id,
            token_id: record.id,
            scope: record.scope,
            expires_at: record.expires_at,
        })
    }
}

pub struct Logout {
    tokens: Arc<dyn TokenStore>,
}

impl Logout {
    pub fn new(tokens: Arc<dyn TokenStore>) -> Self {
        Self { tokens }
    }

    pub async fn execute(&self, token_id: &TokenId) -> Result<()> {
        self.tokens.revoke(token_id).await
    }
}

pub struct WhoAmI {
    users: Arc<dyn UserStore>,
}

impl WhoAmI {
    pub fn new(users: Arc<dyn UserStore>) -> Self {
        Self { users }
    }

    pub async fn execute(&self, user_id: &UserId) -> Result<User> {
        match self.users.get_by_id(user_id).await? {
            Some(user) => Ok(user),
            None => Err(AppError::not_found(user::NOT_FOUND, "用户不存在")),
        }
    }
}

/// 修改自己的资料：显示名和头像。
///
/// ## 为什么用 `Option<Option<String>>` 表示头像
///
/// 这里要区分**三种**情况，不能只用 `Option<String>`：
///
/// ```json
/// {"display_name": "新名字"}          ← 只改名字，头像不动
/// {"avatar_url": "/files/abc"}        ← 设置头像
/// {"avatar_url": null}                ← 清空头像
/// ```
///
/// - `None`             请求里没提这个字段 → 不改
/// - `Some(None)`       请求里是 `null`      → 清空
/// - `Some(Some(url))`  请求里是字符串      → 设置
///
/// serde 的 `Option<Option<T>>` + `#[serde(default, deserialize_with = ...)]`
/// 能正确区分「字段缺失」和「字段是 null」。如果只用 `Option<String>`，
/// 两种情况都会变成 `None`，清空头像就没法表达了。
///
/// ## 为什么不改用户名（handle）
///
/// `handle` 是登录凭据，也是别人找你的唯一标识。改了会导致：
/// - 已经发出去的 `@旧名字` 全部失效
/// - 别人的好友列表、聊天记录里的引用对不上
/// - 登录方式变了，用户自己可能都记不住
///
/// 显示名可以随便改，因为它只是「显示用」，允许重复。
pub struct UpdateProfile {
    users: Arc<dyn UserStore>,
}

/// 修改资料时允许改的字段。全部可选，只改传了的那部分。
#[derive(Debug, Default, Clone)]
pub struct UpdateProfileInput {
    /// `None` = 不改；`Some(name)` = 改成 name
    pub display_name: Option<String>,

    /// `None` = 不改；`Some(None)` = 清空；`Some(Some(url))` = 设置
    pub avatar_url: Option<Option<String>>,
}

impl UpdateProfile {
    pub fn new(users: Arc<dyn UserStore>) -> Self {
        Self { users }
    }

    pub async fn execute(&self, user_id: &UserId, input: &UpdateProfileInput) -> Result<User> {
        let mut user = self
            .users
            .get_by_id(user_id)
            .await?
            .ok_or_else(|| AppError::not_found(user::NOT_FOUND, "用户不存在"))?;

        if let Some(name) = &input.display_name {
            let trimmed = name.trim();
            validate_display_name(trimmed)?;
            user.display_name = trimmed.to_string();
        }

        if let Some(avatar) = &input.avatar_url {
            match avatar {
                // 空字符串和 null 等价，都当作「清空」
                None => user.avatar_url = None,
                Some(url) if url.trim().is_empty() => user.avatar_url = None,
                Some(url) => {
                    let trimmed = url.trim();
                    validate_avatar_url(trimmed)?;
                    user.avatar_url = Some(trimmed.to_string());
                }
            }
        }

        self.users.update(&user).await?;
        Ok(user)
    }
}

/// 头像地址只能是这两种形式。
///
/// 1. **服务端自己的文件**：`/files/<file_id>`
///    客户端上传图片后拿到这个路径，再把它设成头像。
///
/// 2. **外部 URL**：`http://` 或 `https://` 开头
///    允许用户用 Gravatar 之类的外部头像。
///
/// **为什么不能是任意字符串**：`avatar_url` 会被客户端直接拿去加载图片。
/// 如果不校验，用户可以填 `javascript:alert(1)` 或者 `file:///etc/passwd`，
/// 轻则加载失败，重则（在网页版里）变成 XSS 载体。
fn validate_avatar_url(url: &str) -> Result<()> {
    if url.len() > 512 {
        return Err(AppError::validation(
            auth::INVALID_DISPLAY_NAME,
            "头像地址太长（最长 512 个字符）",
        ));
    }

    let ok = url.starts_with("/files/")
        || url.starts_with("http://")
        || url.starts_with("https://");

    if ok {
        Ok(())
    } else {
        Err(AppError::validation(
            auth::INVALID_DISPLAY_NAME,
            "头像地址格式不对：应该是 /files/<id> 或 http(s):// 开头",
        )
        .with_details("input", url))
    }
}

/// 按 `@用户名` 精确查人。
///
/// 为什么要求 @ 前缀
/// -----------------
/// 用户名（唯一、用来登录和找人）和显示名（可以重复、可以改）在纯文本里
/// 长得一样，用户会把显示名当成用户名来填。要求 @ 前缀之后，「@test」一定
/// 是用户名、「TEST1」一定是显示名，输入上就有区分。
///
/// @ 不进入存储：数据库里 handle 就是 `test`。
///
/// 不做模糊搜索：第一阶段没有用户目录，模糊搜索既慢又容易被用来枚举账号。
pub struct FindUserByHandle {
    users: Arc<dyn UserStore>,
}

impl FindUserByHandle {
    pub fn new(users: Arc<dyn UserStore>) -> Self {
        Self { users }
    }

    pub async fn execute(&self, query: &str) -> Result<User> {
        let raw = query.trim();
        let Some(rest) = raw.strip_prefix('@') else {
            let hint = if raw.is_empty() { "test" } else { raw };
            return Err(AppError::validation(
                user::HANDLE_NEEDS_AT,
                format!("用户名要以 @ 开头，比如 @{hint}"),
            )
            .with_details("input", raw));
        };

        let handle = normalize_handle(rest);
        match self.users.get_by_handle(&handle).await? {
            Some(user) => Ok(user),
            None => Err(AppError::not_found(
                user::NOT_FOUND,
                format!("没有找到 {raw}，请确认对方已经注册"),
            )
            .with_details("handle", handle)),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CreateAgentResult {
    pub user: User,
    pub token: String,
}

/// 用户创建自己的 agent。
///
/// 返回一个长期 token。agent 没有密码，不能走登录流程，所以 token 在创建时
/// 直接发出来——这也是它唯一一次以明文出现。
pub struct CreateAgent {
    users: Arc<dyn UserStore>,
    tokens: Arc<dyn TokenStore>,
    ids: Arc<dyn IdGenerator>,
    clock: Arc<dyn Clock>,
    limits: Limits,
}

impl CreateAgent {
    pub fn new(
        users: Arc<dyn UserStore>,
        tokens: Arc<dyn TokenStore>,
        ids: Arc<dyn IdGenerator>,
        clock: Arc<dyn Clock>,
        limits: Limits,
    ) -> Self {
        Self {
            users,
            tokens,
            ids,
            clock,
            limits,
        }
    }

    pub async fn execute(
        &self,
        owner_id: &UserId,
        handle: &str,
        display_name: &str,
    ) -> Result<CreateAgentResult> {
        if self.users.get_by_id(owner_id).await?.is_none() {
            return Err(AppError::not_found(user::NOT_FOUND, "用户不存在"));
        }

        let normalized = normalize_handle(handle);
        validate_handle(&normalized)?;

        let display = if display_name.trim().is_empty() {
            normalized.clone()
        } else {
            display_name.trim().to_string()
        };
        validate_display_name(&display)?;

        if self.users.get_by_handle(&normalized).await?.is_some() {
            return Err(AppError::conflict(auth::HANDLE_TAKEN, "用户名已被占用")
                .with_details("handle", normalized));
        }

        let owned = self.users.count_agents_owned_by(owner_id).await?;
        if owned as u64 >= self.limits.agents_per_user {
            return Err(AppError::conflict(
                agent::QUOTA_EXCEEDED,
                format!("每个用户最多创建 {} 个 agent", self.limits.agents_per_user),
            )
            .with_details("owned", owned as u64)
            .with_details("max", self.limits.agents_per_user));
        }

        let agent_user = User {
            id: UserId::new(self.ids.generate()),
            handle: normalized,
            display_name: display,
            kind: UserKind::Agent,
            owner_type: OwnerType::User,
            owner_id: Some(owner_id.clone()),
            password_hash: None,
            avatar_url: None,
            is_admin: false,
            created_at: self.clock.now(),
        };
        self.users.create(&agent_user).await?;

        // agent 的 token 不过期：它没有密码可以重新登录，过期了就永久失联。
        let token = self
            .tokens
            .issue(&agent_user.id, &TokenScope::default(), None)
            .await?;

        Ok(CreateAgentResult {
            user: agent_user,
            token,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dummy_hash_is_valid_argon2() {
        // 只是确认它确实是一个可验证的哈希，不是随便的字符串
        assert!(dummy_password_hash().starts_with("$argon2id$"));
        assert!(verify_password(
            "dummy-password-used-only-for-timing",
            dummy_password_hash()
        ));
    }
}
