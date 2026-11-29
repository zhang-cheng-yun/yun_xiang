//! 上传文件的用例。
//!
//! 它只做两件事：校验，然后交给存储层。
//!
//! 为什么参数是「临时文件路径 + 大小 + 头部字节」而不是完整内容
//! ----------------------------------------------------------
//! 接入层已经把请求体流式写进了临时文件（这样才能在超限时立刻中止），
//! 所以这里拿到的是落盘后的路径。再要求把内容读成 bytes 传进来，就让流式
//! 上传失去意义了。

use std::path::Path;
use std::sync::Arc;

use chat_capability::{FileStore, StoredFile};
use chat_common::errors::Result;
use chat_common::Limits;
use chat_domain::attachment::rules::validate_image;
use chat_domain::shared::UserId;

pub struct UploadImage {
    store: Arc<dyn FileStore>,
    ids: Arc<dyn chat_capability::IdGenerator>,
    limits: Limits,
}

impl UploadImage {
    pub fn new(
        store: Arc<dyn FileStore>,
        ids: Arc<dyn chat_capability::IdGenerator>,
        limits: Limits,
    ) -> Self {
        Self { store, ids, limits }
    }

    pub async fn execute(
        &self,
        actor_id: &UserId,
        filename: &str,
        content_type: &str,
        source: &Path,
        size: u64,
        head: &[u8],
    ) -> Result<StoredFile> {
        let checked_type = validate_image(filename, content_type, head, size, &self.limits)?;

        // 文件名只保留末尾一段，防止客户端塞进路径分隔符。
        let safe_name = sanitize_filename(filename);
        let file_id = self.ids.generate();

        self.store
            .put_from_path(&safe_name, &checked_type, source, size, actor_id, &file_id)
            .await
    }
}

/// 只保留文件名的最后一段，并限制长度。
///
/// `../../etc/passwd` → `passwd`；`a\b\c.png` → `c.png`。
pub fn sanitize_filename(filename: &str) -> String {
    let last = filename
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_string();

    // 字符数截断，不是字节（避免切坏中文）
    let trimmed: String = last.chars().take(120).collect();
    if trimmed.is_empty() {
        "image".to_string()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_path_segments() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_filename("a\\b\\c.png"), "c.png");
        assert_eq!(sanitize_filename("a/b/c.png"), "c.png");
        assert_eq!(sanitize_filename("plain.png"), "plain.png");
    }

    #[test]
    fn empty_becomes_image() {
        assert_eq!(sanitize_filename(""), "image");
        assert_eq!(sanitize_filename("/"), "image");
        assert_eq!(sanitize_filename("a/"), "image");
    }

    #[test]
    fn truncates_by_chars_not_bytes() {
        let long = "中".repeat(200);
        let out = sanitize_filename(&long);
        assert_eq!(out.chars().count(), 120);
        // 每个汉字 3 字节，120 个 = 360 字节。按字节截断会切坏字符。
        assert_eq!(out.len(), 360);
    }
}
