//! 富消息交互状态存取的 SQLite 实现。

use async_trait::async_trait;
use chat_capability::StateStore;
use chat_common::errors::Result;
use chat_domain::interaction::MessageState;
use chat_domain::shared::{MessageId, Timestamp};
use sqlx::{Row, SqlitePool};

use crate::database::storage_error;

pub struct SqliteStateStore {
    pool: SqlitePool,
}

impl SqliteStateStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl StateStore for SqliteStateStore {
    async fn get(&self, message_id: &MessageId, scope_key: &str) -> Result<Option<MessageState>> {
        let row =
            sqlx::query("SELECT * FROM message_states WHERE message_id = ? AND scope_key = ?")
                .bind(message_id.as_str())
                .bind(scope_key)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| storage_error("查交互状态", e))?;

        let Some(row) = row else { return Ok(None) };
        let raw: String = row.get("state_json");
        let data = serde_json::from_str(&raw).unwrap_or(serde_json::json!({ "values": {} }));
        Ok(Some(MessageState {
            message_id: MessageId::new(row.get::<String, _>("message_id")),
            scope_key: row.get("scope_key"),
            data,
            updated_at: Timestamp(row.get::<i64, _>("updated_at")),
        }))
    }

    async fn set(&self, state: &MessageState) -> Result<()> {
        let encoded = serde_json::to_string(&state.data).unwrap_or_else(|_| "{}".to_string());
        sqlx::query(
            "INSERT INTO message_states (message_id, scope_key, state_json, updated_at)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(message_id, scope_key) DO UPDATE SET
                state_json = excluded.state_json,
                updated_at = excluded.updated_at",
        )
        .bind(state.message_id.as_str())
        .bind(&state.scope_key)
        .bind(&encoded)
        .bind(state.updated_at.as_millis())
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error("写交互状态", e))?;
        Ok(())
    }
}
