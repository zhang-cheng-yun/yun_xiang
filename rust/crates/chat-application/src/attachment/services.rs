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

        // 文件名清洗只保留一份实现（domain 的 filename 模块）：去控制字符、
        // 去路径分隔符、去引号分号、折叠空白、按字符截断。
        //
        // 接入层在调用本用例之前已经清洗过一次，这里再调一次是幂等的
        // （清洗后的名字不含任何会被清洗掉的字符），留着是为了防止将来
        // 有新调用方绕过接入层直接传原始文件名。
        let safe_name = chat_domain::attachment::filename::sanitize_filename(filename);
        let file_id = self.ids.generate();

        self.store
            .put_from_path(&safe_name, &checked_type, source, size, actor_id, &file_id)
            .await
    }
}
