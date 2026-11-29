//! 已读位置存取的 SQLite 实现。

use async_trait::async_trait;
use chat_capability::read_store::ReadPosition;
use chat_capability::ReadStore;
use chat_common::errors::Result;
use chat_domain::shared::{ConversationId, Timestamp, UserId};
use sqlx::{Row, SqlitePool};

use crate::database::storage_error;

pub struct SqliteReadStore {
    pool: SqlitePool,
}

impl SqliteReadStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

fn row_to_position(row: &sqlx::sqlite::SqliteRow) -> ReadPosition {
    ReadPosition {
        user_id: UserId::new(row.get::<String, _>("user_id")),
        conversation_id: ConversationId::new(row.get::<String, _>("conversation_id")),
        last_read_seq: row.get("last_read_seq"),
        updated_at: Timestamp(row.get::<i64, _>("updated_at")),
    }
}

#[async_trait]
impl ReadStore for SqliteReadStore {
    async fn get(
        &self,
        user_id: &UserId,
        conversation_id: &ConversationId,
    ) -> Result<Option<ReadPosition>> {
        let row =
            sqlx::query("SELECT * FROM read_positions WHERE user_id = ? AND conversation_id = ?")
                .bind(user_id.as_str())
                .bind(conversation_id.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| storage_error("查已读位置", e))?;
        Ok(row.as_ref().map(row_to_position))
    }

    async fn upsert(&self, position: &ReadPosition) -> Result<ReadPosition> {
        // 「只前进不后退」用 SQL 表达：冲突时取两边的较大值。
        // 放在一条语句里是因为读-比较-写之间如果有并发，比较会基于过期值。
        sqlx::query(
            "INSERT INTO read_positions (user_id, conversation_id, last_read_seq, updated_at)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(user_id, conversation_id) DO UPDATE SET
                last_read_seq = MAX(read_positions.last_read_seq, excluded.last_read_seq),
                updated_at = CASE
                    WHEN excluded.last_read_seq > read_positions.last_read_seq
                    THEN excluded.updated_at
                    ELSE read_positions.updated_at
                END",
        )
        .bind(position.user_id.as_str())
        .bind(position.conversation_id.as_str())
        .bind(position.last_read_seq)
        .bind(position.updated_at.as_millis())
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error("写已读位置", e))?;

        // 返回实际存储的值：调用方需要知道「这次上报有没有推进已读」
        let stored = self
            .get(&position.user_id, &position.conversation_id)
            .await?
            .ok_or_else(|| storage_error("回读已读位置", "插入后读不到"))?;
        Ok(stored)
    }

    async fn list_for_conversation(
        &self,
        conversation_id: &ConversationId,
    ) -> Result<Vec<ReadPosition>> {
        let rows = sqlx::query("SELECT * FROM read_positions WHERE conversation_id = ?")
            .bind(conversation_id.as_str())
            .fetch_all(&self.pool)
            .await
            .map_err(|e| storage_error("查会话已读", e))?;
        Ok(rows.iter().map(row_to_position).collect())
    }
}
