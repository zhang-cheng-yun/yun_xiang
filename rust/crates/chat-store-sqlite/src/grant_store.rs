//! 偏好读授权的 SQLite 实现。

use async_trait::async_trait;
use chat_capability::GrantStore;
use chat_common::errors::Result;
use chat_domain::shared::{Timestamp, UserId};
use sqlx::SqlitePool;

use crate::database::storage_error;

pub struct SqliteGrantStore {
    pool: SqlitePool,
}

impl SqliteGrantStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl GrantStore for SqliteGrantStore {
    async fn has(&self, user_id: &UserId, agent_id: &UserId) -> Result<bool> {
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT 1 FROM preference_grants WHERE user_id = ? AND agent_id = ?")
                .bind(user_id.as_str())
                .bind(agent_id.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| storage_error("查授权", e))?;
        Ok(row.is_some())
    }

    async fn list_agents(&self, user_id: &UserId) -> Result<Vec<UserId>> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT agent_id FROM preference_grants WHERE user_id = ? ORDER BY granted_at",
        )
        .bind(user_id.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| storage_error("列出授权", e))?;
        Ok(rows.into_iter().map(|r| UserId::new(r.0)).collect())
    }

    async fn add(&self, user_id: &UserId, agent_id: &UserId, at: Timestamp) -> Result<()> {
        // 重复添加是幂等的：主键冲突时什么都不做
        sqlx::query(
            "INSERT INTO preference_grants (user_id, agent_id, granted_at)
             VALUES (?, ?, ?)
             ON CONFLICT(user_id, agent_id) DO NOTHING",
        )
        .bind(user_id.as_str())
        .bind(agent_id.as_str())
        .bind(at.as_millis())
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error("加授权", e))?;
        Ok(())
    }

    async fn remove(&self, user_id: &UserId, agent_id: &UserId) -> Result<()> {
        sqlx::query("DELETE FROM preference_grants WHERE user_id = ? AND agent_id = ?")
            .bind(user_id.as_str())
            .bind(agent_id.as_str())
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("删授权", e))?;
        Ok(())
    }
}
