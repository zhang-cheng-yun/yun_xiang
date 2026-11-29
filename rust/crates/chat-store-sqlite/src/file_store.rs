//! 文件存取的 SQLite 实现。

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use chat_capability::{FileStore, StoredFile};
use chat_common::error_codes::file;
use chat_common::errors::{AppError, Result};
use chat_domain::shared::{Timestamp, UserId};
use sqlx::{Row, SqlitePool};

use crate::database::storage_error;

pub struct SqliteFileStore {
    pool: SqlitePool,
    /// 文件实际存放的目录。元数据进数据库，内容进磁盘。
    root: PathBuf,
}

impl SqliteFileStore {
    pub fn new(pool: SqlitePool, root: impl Into<PathBuf>) -> Self {
        Self {
            pool,
            root: root.into(),
        }
    }

    fn path_of(&self, file_id: &str) -> PathBuf {
        self.root.join(file_id)
    }
}

fn row_to_file(row: &sqlx::sqlite::SqliteRow) -> StoredFile {
    StoredFile {
        id: row.get("id"),
        filename: row.get("filename"),
        content_type: row.get("content_type"),
        size: row.get::<i64, _>("size") as u64,
        uploaded_by: UserId::new(row.get::<String, _>("uploaded_by")),
        created_at: Timestamp(row.get::<i64, _>("created_at")),
    }
}

#[async_trait]
impl FileStore for SqliteFileStore {
    async fn put_from_path(
        &self,
        filename: &str,
        content_type: &str,
        source: &Path,
        size: u64,
        owner_id: &UserId,
        id: &str,
    ) -> Result<StoredFile> {
        std::fs::create_dir_all(&self.root).map_err(|e| storage_error("创建附件目录", e))?;

        let target = self.path_of(id);
        // 用 rename 而不是复制：source 在同一文件系统时是原子的，且不占
        // 额外空间。跨文件系统会失败，这时退回复制。
        if std::fs::rename(source, &target).is_err() {
            std::fs::copy(source, &target).map_err(|e| storage_error("移动文件", e))?;
            let _ = std::fs::remove_file(source);
        }

        let now = Timestamp(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0),
        );

        let result = sqlx::query(
            "INSERT INTO files (id, filename, content_type, size, uploaded_by, created_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(filename)
        .bind(content_type)
        .bind(size as i64)
        .bind(owner_id.as_str())
        .bind(now.as_millis())
        .execute(&self.pool)
        .await;

        if let Err(e) = result {
            // 元数据写失败就把文件也删掉，否则会留下一个没人引用的孤儿文件
            let _ = std::fs::remove_file(&target);
            return Err(storage_error("记录文件元数据", e));
        }

        Ok(StoredFile {
            id: id.to_string(),
            filename: filename.to_string(),
            content_type: content_type.to_string(),
            size,
            uploaded_by: owner_id.clone(),
            created_at: now,
        })
    }

    async fn get(&self, file_id: &str) -> Result<Option<Vec<u8>>> {
        // 先确认元数据存在，避免读到磁盘上残留的孤儿文件
        if self.metadata(file_id).await?.is_none() {
            return Ok(None);
        }
        match std::fs::read(self.path_of(file_id)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(storage_error("读文件", e)),
        }
    }

    async fn metadata(&self, file_id: &str) -> Result<Option<StoredFile>> {
        let row = sqlx::query("SELECT * FROM files WHERE id = ?")
            .bind(file_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| storage_error("查文件元数据", e))?;
        Ok(row.as_ref().map(row_to_file))
    }

    async fn delete(&self, file_id: &str) -> Result<()> {
        let _ = std::fs::remove_file(self.path_of(file_id));
        sqlx::query("DELETE FROM files WHERE id = ?")
            .bind(file_id)
            .execute(&self.pool)
            .await
            .map_err(|e| storage_error("删文件元数据", e))?;
        Ok(())
    }
}

/// 文件不存在时用的错误。放在这里是因为它和存储实现无关，
/// 应用层和接入层都可能需要。
pub fn not_found() -> AppError {
    AppError::not_found(file::NOT_FOUND, "文件不存在")
}
