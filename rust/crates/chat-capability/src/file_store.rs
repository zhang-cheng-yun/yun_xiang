//! 文件存取。

use async_trait::async_trait;
use chat_common::errors::Result;
use chat_domain::shared::{Timestamp, UserId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredFile {
    pub id: String,
    pub filename: String,
    pub content_type: String,
    pub size: u64,
    pub uploaded_by: UserId,
    pub created_at: Timestamp,
}

#[async_trait]
pub trait FileStore: Send + Sync {
    /// 把一份**已经落盘**的文件收进存储。
    ///
    /// 参数是路径而不是字节流，因为上传是流式的：接入层边收边写到临时
    /// 文件，收完之后才调用这里做「移动 + 记元数据」。这样 50 MB 的上传
    /// 不会在内存里驻留。
    async fn put_from_path(
        &self,
        filename: &str,
        content_type: &str,
        source: &std::path::Path,
        size: u64,
        owner_id: &UserId,
        id: &str,
    ) -> Result<StoredFile>;

    /// 按 ID 读回内容。不存在返回 `None`。
    async fn get(&self, file_id: &str) -> Result<Option<Vec<u8>>>;

    /// 只读元数据，不读内容。下载时先看内容类型再流式读。
    async fn metadata(&self, file_id: &str) -> Result<Option<StoredFile>>;

    /// 删除。不存在时静默返回。
    async fn delete(&self, file_id: &str) -> Result<()>;
}
