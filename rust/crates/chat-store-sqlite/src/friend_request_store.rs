//! 好友申请存取的 SQLite 实现。

use async_trait::async_trait;
use chat_capability::FriendRequestStore;
use chat_common::errors::{AppError, Result};
use chat_domain::friendship::{FriendRequest, RequestStatus};
use chat_domain::shared::{Timestamp, UserId};
use sqlx::{Row, SqlitePool};

use crate::database::storage_error;

pub struct SqliteFriendRequestStore {
    pool: SqlitePool,
}

impl SqliteFriendRequestStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

fn row_to_request(row: &sqlx::sqlite::SqliteRow) -> FriendRequest {
    let status = match row.get::<String, _>("status").as_str() {
        "accepted" => RequestStatus::Accepted,
        "rejected" => RequestStatus::Rejected,
        "withdrawn" => RequestStatus::Withdrawn,
        _ => RequestStatus::Pending,
    };
    FriendRequest {
        id: row.get("id"),
        from_user_id: UserId::new(row.get::<String, _>("from_user_id")),
        to_user_id: UserId::new(row.get::<String, _>("to_user_id")),
        message: row.get("message"),
        status,
        created_at: Timestamp(row.get::<i64, _>("created_at")),
        updated_at: Timestamp(row.get::<i64, _>("updated_at")),
    }
}

#[async_trait]
impl FriendRequestStore for SqliteFriendRequestStore {
    async fn get(&self, request_id: &str) -> Result<Option<FriendRequest>> {
        let row = sqlx::query("SELECT * FROM friend_requests WHERE id = ?")
            .bind(request_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| storage_error("查好友申请", e))?;
        Ok(row.as_ref().map(row_to_request))
    }

    async fn find_between(
        &self,
        from_user_id: &UserId,
        to_user_id: &UserId,
    ) -> Result<Option<FriendRequest>> {
        let row =
            sqlx::query("SELECT * FROM friend_requests WHERE from_user_id = ? AND to_user_id = ?")
                .bind(from_user_id.as_str())
                .bind(to_user_id.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| storage_error("查好友申请", e))?;
        Ok(row.as_ref().map(row_to_request))
    }

    async fn list_incoming(&self, user_id: &UserId) -> Result<Vec<FriendRequest>> {
        let rows = sqlx::query(
            "SELECT * FROM friend_requests WHERE to_user_id = ? AND status = 'pending'
             ORDER BY created_at DESC",
        )
        .bind(user_id.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| storage_error("查收到的好友申请", e))?;
        Ok(rows.iter().map(row_to_request).collect())
    }

    async fn list_outgoing(&self, user_id: &UserId) -> Result<Vec<FriendRequest>> {
        let rows = sqlx::query(
            "SELECT * FROM friend_requests WHERE from_user_id = ? AND status = 'pending'
             ORDER BY created_at DESC",
        )
        .bind(user_id.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| storage_error("查发出的好友申请", e))?;
        Ok(rows.iter().map(row_to_request).collect())
    }

    async fn upsert(
        &self,
        request_id: &str,
        from_user_id: &UserId,
        to_user_id: &UserId,
        message: Option<&str>,
        at: Timestamp,
    ) -> Result<FriendRequest> {
        // 表上有 UNIQUE (from_user_id, to_user_id)，所以「重新申请」不能插
        // 第二行。冲突时把旧记录重置成 pending，并换用新的 request_id——
        // 客户端拿到的申请 id 永远是当前有效的那个。
        sqlx::query(
            "INSERT INTO friend_requests (
                id, from_user_id, to_user_id, message, status, created_at, updated_at
             ) VALUES (?, ?, ?, ?, 'pending', ?, ?)
             ON CONFLICT(from_user_id, to_user_id) DO UPDATE SET
                id = excluded.id,
                message = excluded.message,
                status = 'pending',
                created_at = excluded.created_at,
                updated_at = excluded.updated_at",
        )
        .bind(request_id)
        .bind(from_user_id.as_str())
        .bind(to_user_id.as_str())
        .bind(message)
        .bind(at.as_millis())
        .bind(at.as_millis())
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error("写好友申请", e))?;

        self.get(request_id)
            .await?
            .ok_or_else(|| AppError::conflict("storage.failure", "写入后读不到好友申请"))
    }

    async fn set_status(
        &self,
        request_id: &str,
        status: RequestStatus,
        at: Timestamp,
    ) -> Result<FriendRequest> {
        sqlx::query("UPDATE friend_requests SET status = ?, updated_at = ? WHERE id = ?")
            .bind(status.as_str())
            .bind(at.as_millis())
            .bind(request_id)
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("更新好友申请状态", e))?;

        self.get(request_id)
            .await?
            .ok_or_else(|| AppError::not_found("friend.request_not_found", "好友申请不存在"))
    }
}
