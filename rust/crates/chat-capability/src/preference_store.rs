//! 用户偏好存取。

use std::collections::BTreeMap;

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::shared::{Timestamp, UserId};
use serde_json::Value;

#[async_trait]
pub trait PreferenceStore: Send + Sync {
    async fn get(&self, user_id: &UserId, key: &str) -> Result<Option<BTreeMap<String, Value>>>;

    async fn set(
        &self,
        user_id: &UserId,
        key: &str,
        value: &BTreeMap<String, Value>,
        at: Timestamp,
    ) -> Result<()>;

    /// 某个用户的全部偏好，键是偏好名。
    async fn list(&self, user_id: &UserId) -> Result<BTreeMap<String, BTreeMap<String, Value>>>;

    async fn delete(&self, user_id: &UserId, key: &str) -> Result<()>;
}
