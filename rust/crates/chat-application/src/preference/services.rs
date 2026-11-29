//! 偏好用例。
//!
//! 这里有一个容易忽略的点：`GetUserPreferencesForAgent` 是 AI 读别人偏好的
//! 唯一入口，它**必须先查授权**。如果把这个检查放到接入层，CLI 和 HTTP 会
//! 各写一遍，以后加 MCP 通道再写一遍，漏一处就是隐私泄露。
//!
//! 所以检查放在用例里，所有通道共用。

use std::collections::BTreeMap;
use std::sync::Arc;

use chat_capability::{Clock, GrantStore, PreferenceStore, UserStore};
use chat_common::error_codes::{pref, user};
use chat_common::errors::{AppError, Result};
use chat_domain::identity::UserKind;
use chat_domain::preference::rules::{validate_key, validate_value};
use chat_domain::shared::UserId;
use serde_json::Value;

type PrefMap = BTreeMap<String, Value>;

pub struct ListPreferences {
    prefs: Arc<dyn PreferenceStore>,
}

impl ListPreferences {
    pub fn new(prefs: Arc<dyn PreferenceStore>) -> Self {
        Self { prefs }
    }

    pub async fn execute(&self, user_id: &UserId) -> Result<BTreeMap<String, PrefMap>> {
        self.prefs.list(user_id).await
    }
}

pub struct GetPreference {
    prefs: Arc<dyn PreferenceStore>,
}

impl GetPreference {
    pub fn new(prefs: Arc<dyn PreferenceStore>) -> Self {
        Self { prefs }
    }

    pub async fn execute(&self, user_id: &UserId, key: &str) -> Result<Option<PrefMap>> {
        let checked = validate_key(key)?;
        self.prefs.get(user_id, &checked).await
    }
}

pub struct SetPreference {
    prefs: Arc<dyn PreferenceStore>,
    clock: Arc<dyn Clock>,
}

impl SetPreference {
    pub fn new(prefs: Arc<dyn PreferenceStore>, clock: Arc<dyn Clock>) -> Self {
        Self { prefs, clock }
    }

    pub async fn execute(&self, user_id: &UserId, key: &str, value: &Value) -> Result<PrefMap> {
        let checked_key = validate_key(key)?;
        let checked_value = validate_value(value)?;
        self.prefs
            .set(user_id, &checked_key, &checked_value, self.clock.now())
            .await?;
        Ok(checked_value)
    }
}

pub struct DeletePreference {
    prefs: Arc<dyn PreferenceStore>,
}

impl DeletePreference {
    pub fn new(prefs: Arc<dyn PreferenceStore>) -> Self {
        Self { prefs }
    }

    pub async fn execute(&self, user_id: &UserId, key: &str) -> Result<()> {
        let checked = validate_key(key)?;
        self.prefs.delete(user_id, &checked).await
    }
}

pub struct ListGrants {
    grants: Arc<dyn GrantStore>,
}

impl ListGrants {
    pub fn new(grants: Arc<dyn GrantStore>) -> Self {
        Self { grants }
    }

    pub async fn execute(&self, user_id: &UserId) -> Result<Vec<UserId>> {
        self.grants.list_agents(user_id).await
    }
}

pub struct GrantPreference {
    grants: Arc<dyn GrantStore>,
    users: Arc<dyn UserStore>,
    clock: Arc<dyn Clock>,
}

impl GrantPreference {
    pub fn new(
        grants: Arc<dyn GrantStore>,
        users: Arc<dyn UserStore>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            grants,
            users,
            clock,
        }
    }

    pub async fn execute(&self, user_id: &UserId, agent_id: &UserId) -> Result<()> {
        let agent = match self.users.get_by_id(agent_id).await? {
            Some(a) => a,
            None => return Err(AppError::not_found(user::NOT_FOUND, "用户不存在")),
        };
        if agent.kind != UserKind::Agent {
            return Err(AppError::forbidden(
                pref::GRANT_TARGET_NOT_AGENT,
                "只能授权给 agent",
            ));
        }
        self.grants.add(user_id, agent_id, self.clock.now()).await
    }
}

pub struct RevokePreference {
    grants: Arc<dyn GrantStore>,
}

impl RevokePreference {
    pub fn new(grants: Arc<dyn GrantStore>) -> Self {
        Self { grants }
    }

    pub async fn execute(&self, user_id: &UserId, agent_id: &UserId) -> Result<()> {
        self.grants.remove(user_id, agent_id).await
    }
}

/// AI 读某个用户的偏好。必须先有授权。
pub struct GetUserPreferencesForAgent {
    prefs: Arc<dyn PreferenceStore>,
    grants: Arc<dyn GrantStore>,
}

impl GetUserPreferencesForAgent {
    pub fn new(prefs: Arc<dyn PreferenceStore>, grants: Arc<dyn GrantStore>) -> Self {
        Self { prefs, grants }
    }

    pub async fn execute(
        &self,
        agent_id: &UserId,
        target_user_id: &UserId,
    ) -> Result<BTreeMap<String, PrefMap>> {
        if !self.grants.has(target_user_id, agent_id).await? {
            return Err(
                AppError::forbidden(pref::NOT_GRANTED, "用户还没有授权你读取偏好")
                    .with_details("hint", "请用户到设置页勾选授权，然后再试")
                    .with_details("target_user_id", target_user_id.to_string()),
            );
        }
        self.prefs.list(target_user_id).await
    }
}
