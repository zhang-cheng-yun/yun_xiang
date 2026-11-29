//! 好友关系存取的 SQLite 实现。

use async_trait::async_trait;
use chat_capability::FriendshipStore;
use chat_common::errors::Result;
use chat_domain::friendship::Friendship;
use chat_domain::shared::{Timestamp, UserId};
use sqlx::{Row, SqlitePool};

use crate::database::storage_error;

pub struct SqliteFriendshipStore {
    pool: SqlitePool,
}

impl SqliteFriendshipStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl FriendshipStore for SqliteFriendshipStore {
    async fn are_friends(&self, first: &UserId, second: &UserId) -> Result<bool> {
        // 关系成立时有两行（A→B 和 B→A）。查其中一个方向就够，
        // 因为 add() 总是同时写两行。
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT 1 FROM friendships WHERE user_id = ? AND friend_id = ?")
                .bind(first.as_str())
                .bind(second.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| storage_error("查好友关系", e))?;
        Ok(row.is_some())
    }

    async fn list_friends(&self, user_id: &UserId) -> Result<Vec<Friendship>> {
        let rows = sqlx::query(
            "SELECT user_id, friend_id, created_at FROM friendships
             WHERE user_id = ? ORDER BY created_at DESC",
        )
        .bind(user_id.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| storage_error("列出好友", e))?;

        Ok(rows
            .iter()
            .map(|row| Friendship {
                user_id: UserId::new(row.get::<String, _>("user_id")),
                friend_id: UserId::new(row.get::<String, _>("friend_id")),
                created_at: Timestamp(row.get::<i64, _>("created_at")),
            })
            .collect())
    }

    async fn add(&self, first: &UserId, second: &UserId, at: Timestamp) -> Result<()> {
        // 两行必须同时写：只写一行会让「A 的好友列表有 B，但 B 的没有 A」。
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| storage_error("开启好友事务", e))?;

        for (a, b) in [(first, second), (second, first)] {
            sqlx::query(
                "INSERT INTO friendships (user_id, friend_id, created_at)
                 VALUES (?, ?, ?)
                 ON CONFLICT(user_id, friend_id) DO NOTHING",
            )
            .bind(a.as_str())
            .bind(b.as_str())
            .bind(at.as_millis())
            .execute(&mut *tx)
            .await
            .map_err(|e| storage_error("加好友", e))?;
        }

        tx.commit()
            .await
            .map_err(|e| storage_error("提交好友事务", e))?;
        Ok(())
    }

    async fn remove(&self, first: &UserId, second: &UserId) -> Result<()> {
        sqlx::query(
            "DELETE FROM friendships
             WHERE (user_id = ? AND friend_id = ?) OR (user_id = ? AND friend_id = ?)",
        )
        .bind(first.as_str())
        .bind(second.as_str())
        .bind(second.as_str())
        .bind(first.as_str())
        .execute(&self.pool)
        .await
        .map_err(|e| storage_error("删好友", e))?;
        Ok(())
    }
}
