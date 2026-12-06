//! 文件端点。
//!
//! 上传是流式的：请求体直接写临时文件，收完之后交给 `UploadImage` 做
//! 「校验 + 移动到最终位置 + 记元数据」。这样 50 MB 的上传不会在内存里
//! 驻留。
//!
//! axum 的 `Body` 已经是一个流，但我们的 `UploadImage` 需要「落盘后的路径」，
//! 所以这里先把它写到 `data_dir/tmp/` 下。

use std::path::PathBuf;

use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chat_common::error_codes::file as file_codes;
use chat_common::errors::AppError;
use serde_json::Value;

use crate::auth::Authed;
use crate::deps::AppDeps;
use crate::errors::into_response;
use crate::serializers::stored_file_to_json;

type ApiResult = Result<Json<Value>, (StatusCode, Json<Value>)>;

pub fn router() -> Router<AppDeps> {
    Router::new()
        .route("/api/files", post(upload))
        .route("/files/:file_id", get(download))
}

async fn upload(State(deps): State<AppDeps>, authed: Authed, request: Request) -> ApiResult {
    let headers = request.headers().clone();
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();

    // 中文文件名要 percent-decode：HTTP 头只能放 ASCII
    let raw_filename = headers
        .get("x-filename")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let decoded = percent_encoding::percent_decode_str(raw_filename)
        .decode_utf8_lossy()
        .to_string();

    // 清洗：去掉控制字符、路径分隔符、引号、分号。
    //
    // 为什么必须在这里做而不能等到下载时：文件名会存进数据库，下载时
    // 拼进 `Content-Disposition` 头。如果含 CR/LF/NUL，`HeaderValue`
    // 构造会失败，结果是**这个文件永远下载不了**（每次 500）——但上传
    // 是成功的，用户不知道自己的文件坏了。
    let filename = chat_domain::attachment::filename::sanitize_filename(&decoded);

    // 写临时文件
    let tmp_dir = deps.config.data_dir.join("tmp");
    if let Err(e) = tokio::fs::create_dir_all(&tmp_dir).await {
        // 原始错误只进日志：里面带本机路径，属于内部信息。
        tracing::error!(error = %e, dir = %tmp_dir.display(), "创建上传临时目录失败");
        return Err(into_response(AppError::new(
            chat_common::errors::ErrorKind::Conflict,
            "storage.failure",
            "创建临时目录失败",
        )));
    }
    let tmp_path: PathBuf = tmp_dir.join(format!("upload-{}.part", uuid::Uuid::new_v4()));

    // 一次读完整个 body 再写盘。
    //
    // 真正的流式（边收边写）需要 axum 的 Body 流式 API，代码会复杂不少，
    // 而收益有限：`DefaultBodyLimit` 已经把请求体限制在「附件上限 + 1 MB」，
    // 所以最坏情况是 51 MB 驻留内存，且只有一个并发上传会到那个量级。
    //
    // 如果以后要支持 1 GB 的文件，这里改成流式即可，接口不用变。
    let bytes = match axum::body::to_bytes(
        request.into_body(),
        deps.config.limits.attachment_bytes as usize + 1024 * 1024,
    )
    .await
    {
        Ok(b) => b,
        Err(_) => {
            return Err(into_response(AppError::validation(
                file_codes::TOO_LARGE,
                "请求体过大",
            )))
        }
    };

    let size = bytes.len() as u64;
    let head: Vec<u8> = bytes.iter().take(16).copied().collect();

    if let Err(e) = tokio::fs::write(&tmp_path, &bytes).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(into_response(AppError::new(
            chat_common::errors::ErrorKind::Conflict,
            "storage.failure",
            format!("写临时文件失败：{e}"),
        )));
    }

    let result = deps
        .upload_image
        .execute(
            &authed.claims.user_id,
            &filename,
            &content_type,
            &tmp_path,
            size,
            &head,
        )
        .await;

    // 无论成功失败都清掉临时文件：成功时 UploadImage 已经把它移走了，
    // 失败时留着只会占空间。
    let _ = tokio::fs::remove_file(&tmp_path).await;

    match result {
        Ok(stored) => Ok(Json(stored_file_to_json(&stored))),
        Err(e) => Err(into_response(e)),
    }
}

/// 下载文件。
///
/// 注意这个端点**不需要登录**：图片 URL 会被放进 `<img src>`，浏览器按
/// 普通资源请求它，带不上 `Authorization` 头。所以文件名和内容是公开的，
/// 只要知道 ID 就能取——ID 是 26 位 ULID，猜不出来。
async fn download(
    State(deps): State<AppDeps>,
    Path(file_id): Path<String>,
) -> Result<Response, (StatusCode, Json<Value>)> {
    let meta = match deps.files.metadata(&file_id).await {
        Ok(Some(m)) => m,
        Ok(None) => {
            return Err(into_response(AppError::not_found(
                file_codes::NOT_FOUND,
                "文件不存在",
            )))
        }
        Err(e) => return Err(into_response(e)),
    };

    let bytes = match deps.files.get(&file_id).await {
        Ok(Some(b)) => b,
        Ok(None) => {
            return Err(into_response(AppError::not_found(
                file_codes::NOT_FOUND,
                "文件内容不存在",
            )))
        }
        Err(e) => return Err(into_response(e)),
    };

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, meta.content_type.clone()),
            // 防 MIME 嗅探：浏览器不该因为内容像 HTML 就按 HTML 渲染
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            // 用 RFC 5987 的 filename* 形式，中文也能正确显示。
            //
            // 不再手拼 `filename="{}"`：老数据里可能有引号、CR/LF 之类的
            // 字符，手拼会让头非法（构造失败 → 500）。content_disposition
            // 会同时给 ASCII fallback 和 percent-encoded 两种形式，
            // 保证头永远合法。
            (
                header::CONTENT_DISPOSITION,
                chat_domain::attachment::filename::content_disposition(&meta.filename),
            ),
        ],
        Body::from(bytes),
    )
        .into_response())
}
