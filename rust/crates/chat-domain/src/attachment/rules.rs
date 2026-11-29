//! 图片上传的校验。
//!
//! 为什么不能只信 Content-Type
//! ---------------------------
//! Content-Type 由客户端提供，可以随便填。一个 `.html` 文件只要标成
//! `image/png` 就能通过检查。如果服务端照着这个类型把内容发回去，
//! 浏览器可能按 HTML 解析——这就是存储型 XSS。
//!
//! 所以要看文件头的「魔数」：PNG 一定以 `\x89PNG` 开头，JPEG 一定以
//! `\xff\xd8\xff` 开头。类型和内容对不上就拒绝。
//!
//! 为什么只吃 head 和 size 而不是整个文件
//! --------------------------------------
//! 上传是流式的：边收边写磁盘，不把 50 MB 读进内存。所以校验也只看
//! 前 16 字节（足够判断所有支持的格式）和累计大小。
//!
//! 为什么只允许四种格式
//! --------------------
//! WebP/GIF/JPEG/PNG 覆盖了绝大多数实际使用。SVG 被排除，因为它本质是
//! XML，可以内嵌 `<script>`，处理起来要额外做 XML 净化。

use chat_common::error_codes::file;
use chat_common::errors::{AppError, Result};
use chat_common::Limits;

pub const ALLOWED_IMAGE_TYPES: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp"];

/// 判断格式需要的前缀长度。WebP 要看第 8-12 字节，是这里最长的。
pub const HEAD_BYTES: usize = 16;

/// 各格式的魔数。WebP 特殊，单独判断。
fn prefixes_of(content_type: &str) -> Option<&'static [&'static [u8]]> {
    match content_type {
        "image/png" => Some(&[b"\x89PNG\r\n\x1a\n"]),
        "image/jpeg" => Some(&[b"\xff\xd8\xff"]),
        "image/gif" => Some(&[b"GIF87a", b"GIF89a"]),
        _ => None,
    }
}

/// 文件头是否和声明的类型相符。
pub fn looks_like(content_type: &str, head: &[u8]) -> bool {
    if content_type == "image/webp" {
        // RIFF....WEBP：第 0-4 字节是 RIFF，8-12 字节是 WEBP。
        return head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP";
    }

    match prefixes_of(content_type) {
        None => false,
        Some(prefixes) => prefixes.iter().any(|p| head.starts_with(p)),
    }
}

/// 校验通过时返回规范化后的内容类型，否则返回错误。
///
/// `head` 是文件的前若干字节（至少 `HEAD_BYTES`，文件更短就全部），
/// `size` 是总字节数。
///
/// `filename` 目前不参与判断，保留它是为了将来可能按扩展名做提示（而不是
/// 拦截）。Python 版同样收下但不用。
pub fn validate_image(
    filename: &str,
    content_type: &str,
    head: &[u8],
    size: u64,
    limits: &Limits,
) -> Result<String> {
    let _ = filename;

    // `image/png; charset=utf-8` → `image/png`
    let cleaned = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase();

    if !ALLOWED_IMAGE_TYPES.contains(&cleaned.as_str()) {
        let shown = if cleaned.is_empty() {
            "未知类型".to_string()
        } else {
            cleaned.clone()
        };
        return Err(AppError::validation(
            file::UNSUPPORTED_IMAGE,
            format!("只支持 PNG、JPEG、GIF、WebP，收到的是 {shown}"),
        )
        .with_details("content_type", cleaned));
    }

    // 注意是 `>` 不是 `>=`：正好等于上限是允许的
    if size > limits.attachment_bytes {
        return Err(AppError::validation(
            file::TOO_LARGE,
            format!("图片超过 {} MB", limits.attachment_bytes / (1024 * 1024)),
        )
        .with_details("bytes", size)
        .with_details("max", limits.attachment_bytes));
    }

    if size == 0 {
        return Err(AppError::validation(file::UNSUPPORTED_IMAGE, "文件是空的"));
    }

    if !looks_like(&cleaned, head) {
        return Err(AppError::validation(
            file::UNSUPPORTED_IMAGE,
            "文件内容与声明的类型不符，可能不是图片",
        )
        .with_details("content_type", cleaned));
    }

    Ok(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x00\x00\x00\x00\x00";
    const JPEG: &[u8] = b"\xff\xd8\xff\xe0\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";
    const GIF89: &[u8] = b"GIF89a\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";
    const WEBP: &[u8] = b"RIFF\x00\x00\x00\x00WEBP\x00\x00\x00\x00";
    const HTML: &[u8] = b"<!DOCTYPE html>\x00\x00";

    fn limits() -> Limits {
        Limits::default()
    }

    #[test]
    fn accepts_matching_type_and_content() {
        for (ct, head) in [
            ("image/png", PNG),
            ("image/jpeg", JPEG),
            ("image/gif", GIF89),
            ("image/webp", WEBP),
        ] {
            let got = validate_image("a.bin", ct, head, 1024, &limits()).unwrap();
            assert_eq!(got, ct);
        }
    }

    #[test]
    fn normalizes_content_type() {
        for raw in ["image/png; charset=utf-8", "IMAGE/PNG", "  image/png  "] {
            let got = validate_image("a.png", raw, PNG, 1024, &limits()).unwrap();
            assert_eq!(got, "image/png", "raw = {raw:?}");
        }
    }

    #[test]
    fn rejects_types_outside_whitelist() {
        for ct in [
            "image/svg+xml",
            "text/html",
            "application/octet-stream",
            "",
            "   ",
        ] {
            let err = validate_image("a.bin", ct, PNG, 1024, &limits()).unwrap_err();
            assert_eq!(err.code, file::UNSUPPORTED_IMAGE, "ct = {ct:?}");
        }
    }

    #[test]
    fn rejects_content_not_matching_declared_type() {
        // 声明是 PNG，内容是 HTML
        let err = validate_image("fake.png", "image/png", HTML, 1024, &limits()).unwrap_err();
        assert_eq!(err.code, file::UNSUPPORTED_IMAGE);
    }

    #[test]
    fn rejects_truncated_head() {
        // 只有 4 字节，不够判断
        let err = validate_image("a.png", "image/png", b"\x89PNG", 1024, &limits()).unwrap_err();
        assert_eq!(err.code, file::UNSUPPORTED_IMAGE);
    }

    #[test]
    fn webp_needs_both_riff_and_webp() {
        // 有 RIFF 但缺 WEBP
        let head = b"RIFF\x00\x00\x00\x00\x00\x00\x00\x00";
        let err = validate_image("a.webp", "image/webp", head, 1024, &limits()).unwrap_err();
        assert_eq!(err.code, file::UNSUPPORTED_IMAGE);
    }

    #[test]
    fn rejects_empty_file() {
        let err = validate_image("e.png", "image/png", b"", 0, &limits()).unwrap_err();
        assert_eq!(err.code, file::UNSUPPORTED_IMAGE);
    }

    #[test]
    fn size_limit_is_inclusive() {
        let max = limits().attachment_bytes;
        assert!(validate_image("a.png", "image/png", PNG, max, &limits()).is_ok());
        let err = validate_image("a.png", "image/png", PNG, max + 1, &limits()).unwrap_err();
        assert_eq!(err.code, file::TOO_LARGE);
    }
}
