//! 用户偏好存取的 SQLite 实现。

use std::collections::BTreeMap;

use async_trait::async_trait;
use chat_capability::PreferenceStore;
use chat_common::errors::Result;
use chat_domain::shared::{Timestamp, UserId};
use serde_json::Value;
use sqlx::{Row, SqlitePool};

use crate::database::storage_error;

pub struct SqlitePreferenceStore {
    pool: SqlitePool,
}

impl SqlitePreferenceStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

fn decode(raw: &str) -> BTreeMap<String, Value> {
    serde_json::from_str(raw).unwrap_or_default()
}

#[async_trait]
impl PreferenceStore for SqlitePreferenceStore {
    async fn get(&self, user_id: &UserId, key: &str) -> Result<Option<BTreeMap<String, Value>>> {
        let row =
            sqlx::query("SELECT value_json FROM user_preferences WHERE user_id = ? AND key = ?")
                .bind(user_id.as_str())
                .bind(key)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| storage_error("读偏好", e))?;
        Ok(row.map(|r| decode(&r.get::<String, _>("value_json"))))
    }

    async fn set(
        &self,
        user_id: &UserId,
        key: &str,
        value: &BTreeMap<String, Value>,
        at: Timestamp,
    ) -> Result<()> {
        let encoded = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
        sqlx::query(
            "INSERT INTO user_preferences (user_id, key, value_json, updated_at)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(user_id, key) DO UPDATE SET
                value_json = excluded.value_json,
                updated_at = excluded.updated_at",
        )
        .bind(user_id.as_str())
        .bind(key)
        .bind(&encoded)
        .bind(at.as_millis())
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error("写偏好", e))?;
        Ok(())
    }

    async fn list(&self, user_id: &UserId) -> Result<BTreeMap<String, BTreeMap<String, Value>>> {
        let rows = sqlx::query("SELECT key, value_json FROM user_preferences WHERE user_id = ?")
            .bind(user_id.as_str())
            .fetch_all(&self.pool)
            .await
            .map_err(|e| storage_error("列出偏好", e))?;

        let mut out = BTreeMap::new();
        for row in &rows {
            out.insert(
                row.get::<String, _>("key"),
                decode(&row.get::<String, _>("value_json")),
            );
        }
        Ok(out)
    }

    async fn delete(&self, user_id: &UserId, key: &str) -> Result<()> {
        sqlx::query("DELETE FROM user_preferences WHERE user_id = ? AND key = ?")
            .bind(user_id.as_str())
            .bind(key)
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("删偏好", e))?;
        Ok(())
    }
}
