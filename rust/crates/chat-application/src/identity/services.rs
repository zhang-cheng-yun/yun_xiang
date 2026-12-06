//! 身份相关的用例实现。

use std::sync::{Arc, OnceLock};

use chat_capability::{Clock, IdGenerator, TokenStore, UserStore};
use chat_common::error_codes::{agent as agent_codes, auth, user};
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

/// 算密码哈希，但丢进阻塞线程池。
///
/// ## 为什么必须 offload
///
/// argon2id 的参数是 m=64 MiB、t=3（见 `chat-domain/src/identity/passwords.rs`），
/// 一次大约 240ms 的**纯 CPU + 64MiB 内存**。直接在 async 任务里调用会占住
/// 一个 tokio worker 线程：默认 worker 数等于 CPU 核数，几个并发的登录请求
/// 就能让整个服务（包括 `/health`、消息收发）排队。
///
/// 所以统一丢给 `spawn_blocking` 的阻塞线程池。
async fn hash_password_blocking(password: String) -> String {
    tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .unwrap_or_default()
}

/// 校验密码，同样丢进阻塞线程池。见 [`hash_password_blocking`]。
///
/// 出错（任务被取消）时返回 `false`：校验失败比放行安全。
async fn verify_password_blocking(password: String, stored: String) -> bool {
    tokio::task::spawn_blocking(move || verify_password(&password, &stored))
        .await
        .unwrap_or(false)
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
            password_hash: Some(hash_password_blocking(password.to_string()).await),
            avatar_url: None,
            is_admin: is_first,
            created_at: self.clock.now(),
            deleted_at: None,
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
            // 账号不存在。仍然做一次哈希校验，让响应时间和「账号存在但密码错」
            // 一致，防止通过时间差枚举用户名。
            verify_password_blocking(password.to_string(), dummy_password_hash().to_string())
                .await;
            return Err(AppError::auth(
                auth::CREDENTIALS_INVALID,
                "用户名或密码不正确",
            ));
        };

        // **agent 不能用密码登录**，即使它有 password_hash。
        //
        // agent 的 password_hash 存的是「重置 token 用的密码」，不是登录密码。
        // 两者语义完全不同：
        //
        //   人类   密码 → /api/auth/login        → 拿到有期限的 token
        //   agent  密码 → /api/agents/{h}/reset-token → 拿到不过期的 token
        //
        // 如果允许 agent 登录，就会出现「一个 agent 在多个地方持有不同 token」
        // 的混乱状态，而且「重置密码」会变成「第二把登录密码」，语义重叠。
        //
        // 这里也做一次假校验，保持响应时间一致。
        if user.is_agent() {
            verify_password_blocking(password.to_string(), dummy_password_hash().to_string())
                .await;
            return Err(AppError::auth(
                auth::AGENT_CANNOT_LOGIN,
                "agent 账号不能用密码登录。请用它的 token，\
                 或让创建者重置 token",
            ));
        }

        // 已删除的账号不能登录。用和「密码错」一样的错误，不暴露账号状态。
        if user.is_deleted() {
            verify_password_blocking(password.to_string(), dummy_password_hash().to_string())
                .await;
            return Err(AppError::auth(
                auth::CREDENTIALS_INVALID,
                "用户名或密码不正确",
            ));
        }

        if !verify_password_blocking(password.to_string(), stored.clone()).await {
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
/// ```text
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
        // 两个字段都没给 → 报错而不是静默返回 200。
        //
        // 静默返回的话，调用方以为自己改了什么，实际什么都没变——
        // 这种「看起来成功的空操作」很难排查。明确报错能让 bug 立刻暴露：
        // 要么字段名拼错了，要么序列化时被丢掉了。
        if input.display_name.is_none() && input.avatar_url.is_none() {
            return Err(AppError::validation(
                auth::NOTHING_TO_UPDATE,
                "没有要修改的字段：请提供 display_name 或 avatar_url",
            ));
        }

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
            auth::INVALID_AVATAR_URL,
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
            auth::INVALID_AVATAR_URL,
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
            // 已删除的账号当作「不存在」。
            //
            // 不返回 404 以外的信息（比如「这个号删了」），因为那会泄露
            // 「这里曾经有个叫 xxx 的账号」。对调用方来说，删掉的号
            // 和从没存在过的号应该表现一致。
            Some(user) if user.is_deleted() => Err(AppError::not_found(
                user::NOT_FOUND,
                format!("没有找到 {raw}，请确认对方已经注册"),
            )),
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

/// 重置 agent 的 token。
///
/// ## 为什么需要它
///
/// agent 没有登录能力，token 是它唯一的身份凭据。token 丢了
/// （换机器、误删配置文件、硬盘坏了）如果只能删掉重建，重建之后是一个
/// **全新的 id**：
///
/// - 好友关系全断
/// - 历史消息全部归属到旧 id，新 agent 看不到
/// - 群成员列表里还是旧 id
///
/// 对「养了几个月、聊了几千条」的 agent 这是灾难。所以要有「换一把钥匙、
/// 门还是那扇门」的能力。
///
/// ## 两种验证方式，满足任一即可
///
/// **方式 A：owner 身份**
///
/// ```text
/// owner 密码 → /api/auth/login → owner token
///            → POST /api/agents/helper/reset-token
/// ```text
///
/// **方式 B：agent 的重置密码**
///
/// ```text
/// POST /api/agents/helper/reset-token  {"reset_password": "..."}
/// ```text
///
/// ## 为什么两种都要
///
/// - **A 是主路径**：你自己就能救，不用额外记一个密码。
/// - **B 是备用**：如果你把 agent 的运维交给别人（同事、外包、或者
///   一个自动部署脚本），对方不知道你的账号密码，也能救。
///
/// 两种方式的权限来源不同，但结果是同一个：**这个 agent 的所有旧 token
/// 作废，发一个新的**。
///
/// ## 重置密码 ≠ 登录密码
///
/// 即使 agent 有 `reset_password`，它**仍然不能登录**。`Login::execute`
/// 只接受 `kind == Human` 的账号。这是有意的：agent 的身份凭证是 token，
/// 不是「账号 + 密码」。如果允许 agent 用密码登录，就会出现「一个 agent
/// 在多个地方持有不同 token」的混乱状态。
///
/// ## 旧 token 会怎样
///
/// **立刻全部失效**。这是重置的核心语义——如果旧 token 还能用，
/// 「重置」就只是「多发一把钥匙」，而不是「换锁」。
///
/// 场景：你怀疑 token 泄露了（比如不小心提交到了 git），重置之后
/// 泄露的那个立刻作废。
pub struct ResetAgentToken {
    users: Arc<dyn UserStore>,
    tokens: Arc<dyn TokenStore>,
}

impl ResetAgentToken {
    pub fn new(users: Arc<dyn UserStore>, tokens: Arc<dyn TokenStore>) -> Self {
        Self { users, tokens }
    }

    /// 返回新的 token 明文。**这是它唯一一次出现**，和创建时一样。
    ///
    /// @param requester_id  调用者的用户 id（带了 token 调用时）
    /// @param agent_handle  agent 的 handle（带不带 @ 都行）
    /// @param reset_password agent 的重置密码（用方式 B 时传）
    pub async fn execute(
        &self,
        requester_id: Option<&UserId>,
        agent_handle: &str,
        reset_password: Option<&str>,
    ) -> Result<String> {
        let normalized = normalize_handle(agent_handle);

        // 未认证的调用方（只带重置密码那条路）：三种失败要回同一个错误。
        //
        // 否则 404（没这个账号）/ 400（不是 agent）/ 403（密码错）合起来就是一个
        // 免费的用户名枚举器——这个接口是唯一不需要登录就能查 handle 的。
        // 已认证的调用方是 owner 在调试，保留细分错误更有用。
        let anonymous = requester_id.is_none();
        let opaque = || {
            AppError::forbidden(
                agent_codes::NOT_OWNER,
                "无法重置这个 agent 的 token：handle 不存在、不是 agent，或者密码不对",
            )
        };

        let agent = match self.users.get_by_handle(&normalized).await? {
            Some(agent) => agent,
            None => {
                return Err(if anonymous {
                    opaque()
                } else {
                    AppError::not_found(user::NOT_FOUND, format!("没有找到 @{normalized}"))
                })
            }
        };

        if agent.kind != UserKind::Agent {
            return Err(if anonymous {
                opaque()
            } else {
                AppError::validation(
                    agent_codes::NOT_AN_AGENT,
                    format!(
                        "@{normalized} 不是 agent 账号。这个接口只能重置 agent 的 token，\
                         人类账号请用密码重新登录"
                    ),
                )
            });
        }

        if agent.is_deleted() {
            return Err(if anonymous {
                opaque()
            } else {
                AppError::not_found(
                    user::NOT_FOUND,
                    format!("@{normalized} 已被删除，不能再重置"),
                )
            });
        }

        // 方式 A：调用者就是这个 agent 的 owner
        let by_owner = requester_id
            .map(|id| agent.owner_id.as_ref() == Some(id))
            .unwrap_or(false);

        // 方式 B：重置密码匹配
        let by_password = match (reset_password, agent.password_hash.as_deref()) {
            (Some(input), Some(hash)) => {
                verify_password_blocking(input.to_string(), hash.to_string()).await
            }
            _ => false,
        };

        if !by_owner && !by_password {
            return Err(AppError::forbidden(
                agent_codes::NOT_OWNER,
                format!(
                    "不能重置 @{normalized} 的 token：你不是它的创建者，\
                     重置密码也不对"
                ),
            ));
        }

        // 先把所有旧 token 删掉。
        //
        // 一个 agent 可能有好几个有效 token（比如你在两台机器上都跑过），
        // 只删「你知道的那个」会留下隐患。重置的语义是「全部作废」。
        self.tokens.revoke_all_for_user(&agent.id).await?;

        // 新 token 和创建时一样：永不过期。
        self.tokens
            .issue(&agent.id, &TokenScope::default(), None)
            .await
    }
}

/// 列出我创建的 agent。
///
/// ## 为什么需要它
///
/// 没有这个接口，用户只能靠自己记「我建过哪些 agent」。时间久了必然忘。
/// 而且 token 丢了之后，连「这个 agent 叫什么」都想不起来，就没法重置了。
///
/// 列表**不含已删除的**——删掉的不该继续占位。
pub struct ListOwnedAgents {
    users: Arc<dyn UserStore>,
}

impl ListOwnedAgents {
    pub fn new(users: Arc<dyn UserStore>) -> Self {
        Self { users }
    }

    pub async fn execute(&self, owner_id: &UserId) -> Result<Vec<User>> {
        self.users.list_agents_owned_by(owner_id).await
    }
}

/// 软删除一个 agent。
///
/// ## 只有 owner 能删
///
/// ## 删除之后发生什么
///
/// 1. `users.deleted_at` 被填上（软删除，行还在）
/// 2. 该 agent 的所有 token 被撤销（否则删了还能继续用）
///
/// **历史消息不受影响**。这是软删除的核心价值——删掉一个 agent，
/// 会话里它发过的消息还在，只是头像和名字后面会显示「已删除」。
///
/// 硬删除会让 `memberships.user_id REFERENCES users(id)` 直接报错，
/// 或者（如果开了级联）把群成员记录一起删掉，导致会话的人数不对。
pub struct DeleteAgent {
    users: Arc<dyn UserStore>,
    tokens: Arc<dyn TokenStore>,
    clock: Arc<dyn Clock>,
}

impl DeleteAgent {
    pub fn new(users: Arc<dyn UserStore>, tokens: Arc<dyn TokenStore>, clock: Arc<dyn Clock>) -> Self {
        Self {
            users,
            tokens,
            clock,
        }
    }

    pub async fn execute(&self, requester_id: &UserId, agent_handle: &str) -> Result<()> {
        let normalized = normalize_handle(agent_handle);
        let agent = self
            .users
            .get_by_handle(&normalized)
            .await?
            .ok_or_else(|| {
                AppError::not_found(user::NOT_FOUND, format!("没有找到 @{normalized}"))
            })?;

        if agent.kind != UserKind::Agent {
            return Err(AppError::validation(
                agent_codes::NOT_AN_AGENT,
                format!("@{normalized} 不是 agent 账号"),
            ));
        }

        if agent.is_deleted() {
            // 幂等：重复删除不报错。用户点了两次，第二次说「已经删了」没有意义。
            return Ok(());
        }

        if agent.owner_id.as_ref() != Some(requester_id) {
            return Err(AppError::forbidden(
                agent_codes::NOT_OWNER,
                format!("你不是 @{normalized} 的创建者，不能删除它"),
            ));
        }

        // 先撤销 token，再标记删除。
        //
        // 顺序很重要：如果先标记删除、撤销 token 时失败了，
        // 会留下「账号已删除但 token 还能用」的状态。
        // 反过来最坏情况是「token 已撤销但账号还没标记删除」——
        // 那次删除没成功，用户重试一次即可，不会造成安全问题。
        self.tokens.revoke_all_for_user(&agent.id).await?;
        self.users
            .soft_delete(&agent.id, self.clock.now())
            .await
    }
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

    /// 创建一个 agent。
    ///
    /// `reset_password` 用来**换新 token**，**不能登录**。
    /// 走 `/api/auth/login` 会返回 `auth.credentials_invalid`——
    /// 因为那个接口只接受 `kind == Human` 的账号，见 `Login::execute`。
    pub async fn execute(
        &self,
        owner_id: &UserId,
        handle: &str,
        display_name: &str,
        reset_password: &str,
    ) -> Result<CreateAgentResult> {
        let owner = match self.users.get_by_id(owner_id).await? {
            Some(user) => user,
            None => return Err(AppError::not_found(user::NOT_FOUND, "用户不存在")),
        };

        // agent 不能再建 agent。
        //
        // 不管的话，一个泄露的 agent token 就能层层派生：每层配额是 10 个，
        // 十层就是 10^10 个账号；而且父 agent 被删时子 agent 不会跟着删，
        // 清理链条根本断不了。人类账号没有这个限制。
        if owner.is_agent() {
            return Err(AppError::forbidden(
                agent_codes::AGENT_CANNOT_CREATE_AGENT,
                "agent 不能再创建 agent。需要新 agent 请让它的所有者（人类）来建",
            ));
        }

        let normalized = normalize_handle(handle);
        validate_handle(&normalized)?;

        // 重置密码和登录密码用同一套规则（8 位以上）。
        // 不分两套的原因：多一条规则就多一处「这个密码为什么不行」的困惑，
        // 而且弱密码本身就是风险——即使它只能用来换 token。
        validate_password(reset_password)?;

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
                agent_codes::QUOTA_EXCEEDED,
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
            // 存的是重置密码的哈希。`kind == Agent` 决定了它不能用于登录。
            password_hash: Some(hash_password_blocking(reset_password.to_string()).await),
            avatar_url: None,
            is_admin: false,
            created_at: self.clock.now(),
            deleted_at: None,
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
