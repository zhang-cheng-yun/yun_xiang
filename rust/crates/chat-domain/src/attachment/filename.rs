//! 文件名的清洗和编码。
//!
//! ## 为什么需要这个
//!
//! 用户上传时通过 `X-Filename` 头带文件名，这个字符串会：
//!
//! 1. 存进数据库
//! 2. 下载时拼进 HTTP 头 `Content-Disposition: inline; filename="..."`
//!
//! 第 2 步是危险的。HTTP 头不能含：
//!
//! - **控制字符**（`\r` `\n` `\0` 等）：`http::HeaderValue` 会拒绝构造，
//!   结果是**这个文件永远下载不了**（每次 500）。上传却能成功——用户
//!   不知道自己的文件坏了，等到别人点开才发现。
//! - **双引号**：`filename="a"b.png"` 的引号不配对，格式损坏。
//!
//! 所以上传时就要清洗，不能等到下载时才发现问题。
//!
//! ## 为什么还要在下载时再编码一次
//!
//! 已有的数据可能没经过清洗（老版本上传的）。下载时用 RFC 5987 的
//! `filename*=UTF-8''...` 形式，对中文和非 ASCII 也安全。
//!
//! 两层都要有：上传时清洗保证新数据干净，下载时编码保证老数据也能下。

/// 文件名的最大长度（字符数，不是字节数）。
///
/// 200 是个宽松的值：正常的文件名远低于这个数，而超长的名字在界面上
/// 也显示不全。
pub const MAX_FILENAME_CHARS: usize = 200;

/// 清洗上传时收到的文件名。
///
/// 做四件事：
///
/// 1. 去掉控制字符（`\0` 到 `\x1f`、`\x7f`）—— 这会让 HTTP 头构造失败
/// 2. 去掉路径分隔符和引号 —— `/` `\` `"` 会引起路径混淆和头格式损坏
/// 3. 折叠连续的空白
/// 4. 截断到 [`MAX_FILENAME_CHARS`]
///
/// 清洗后如果是空的，返回 `"file"`。
///
/// ## 例子
///
/// ```text
/// "a\r\nX-Injected: yes.png"  → "aX-Injected yes.png"
/// "a\"b.png"                  → "ab.png"
/// "../../etc/passwd"          → "....etcpasswd"
/// ""                          → "file"
/// ```
pub fn sanitize_filename(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_FILENAME_CHARS * 4));
    let mut last_was_space = false;

    for ch in raw.chars() {
        // 1 + 2：控制字符、路径分隔符、引号 → 直接丢掉
        if ch.is_control() || matches!(ch, '/' | '\\' | '"' | ';') {
            continue;
        }

        // 3：连续空白折叠成一个空格
        if ch.is_whitespace() {
            if !last_was_space && !out.is_empty() {
                out.push(' ');
                last_was_space = true;
            }
            continue;
        }
        last_was_space = false;

        // 4：截断
        if out.chars().count() >= MAX_FILENAME_CHARS {
            break;
        }
        out.push(ch);
    }

    let trimmed = out.trim().to_string();
    if trimmed.is_empty() {
        "file".to_string()
    } else {
        trimmed
    }
}

/// 生成 `Content-Disposition` 头。
///
/// 同时给两种形式：
///
/// ```text
/// inline; filename="a.png"; filename*=UTF-8''%E4%B8%AD%E6%96%87.png
/// ```
///
/// - `filename=` 是老形式，只能放 ASCII。非 ASCII 字符会被替换成 `_`，
///   给不认 RFC 5987 的老客户端兜底。
/// - `filename*=` 是 RFC 5987 形式，能正确表示中文。现代浏览器和
///   OkHttp 都优先读这个。
///
/// **不直接拼引号**：如果文件名里还有引号（老数据），会被替换掉，
/// 保证头格式永远合法。
pub fn content_disposition(filename: &str) -> String {
    // ASCII fallback：非 ASCII 和特殊字符换成 _
    let ascii: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();

    // RFC 5987 编码：除了 unreserved 字符，其他都 percent-encode
    let encoded = percent_encode_rfc5987(filename);

    format!("inline; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

/// RFC 5987 的 percent-encode。
///
/// 保留 `attr-char`（字母数字和 `!#$&+-.^_`|~`），其他字节全部转成
/// `%XX`。这样中文会被转成 `%E4%B8%AD%E6%96%87`。
fn percent_encode_rfc5987(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for byte in s.as_bytes() {
        let b = *byte;
        let keep = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'!' | b'#' | b'$' | b'&' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|'
                    | b'~'
            );
        if keep {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_crlf() {
        // 这是最关键的：CRLF 会让 HTTP 头构造失败，文件永远下载不了
        assert_eq!(
            sanitize_filename("a\r\nX-Injected: yes.png"),
            "aX-Injected: yes.png"
        );
    }

    #[test]
    fn strips_nul() {
        assert_eq!(sanitize_filename("a\0b.png"), "ab.png");
    }

    #[test]
    fn strips_quotes() {
        assert_eq!(sanitize_filename("a\"b.png"), "ab.png");
    }

    #[test]
    fn strips_path_separators() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "....etcpasswd");
        assert_eq!(sanitize_filename("..\\..\\windows"), "....windows");
    }

    #[test]
    fn strips_semicolon() {
        // 分号在 Content-Disposition 里是参数分隔符
        assert_eq!(sanitize_filename("a;b.png"), "ab.png");
    }

    #[test]
    fn collapses_whitespace() {
        assert_eq!(sanitize_filename("a    b.png"), "a b.png");
    }

    #[test]
    fn empty_becomes_file() {
        assert_eq!(sanitize_filename(""), "file");
        assert_eq!(sanitize_filename("   "), "file");
        assert_eq!(sanitize_filename("\r\n\0"), "file");
    }

    #[test]
    fn keeps_chinese() {
        assert_eq!(sanitize_filename("截图.png"), "截图.png");
    }

    #[test]
    fn truncates_long_names() {
        let long = "a".repeat(500) + ".png";
        let out = sanitize_filename(&long);
        assert_eq!(out.chars().count(), MAX_FILENAME_CHARS);
    }

    #[test]
    fn keeps_normal_name() {
        assert_eq!(sanitize_filename("photo-1234.png"), "photo-1234.png");
    }

    #[test]
    fn disposition_has_both_forms() {
        let d = content_disposition("a.png");
        assert!(d.contains("filename=\"a.png\""), "{d}");
        assert!(d.contains("filename*=UTF-8''a.png"), "{d}");
    }

    #[test]
    fn disposition_encodes_chinese() {
        let d = content_disposition("中文.png");
        // ASCII fallback 里非 ASCII 变 _
        assert!(d.contains("filename=\"__.png\""), "{d}");
        // RFC 5987 里是 percent-encoded
        assert!(d.contains("filename*=UTF-8''%E4%B8%AD%E6%96%87.png"), "{d}");
    }

    #[test]
    fn disposition_is_always_valid_header() {
        // 用各种恶意文件名，结果都必须只含 HTTP 头允许的 ASCII 字符。
        //
        // HTTP 头允许的是可见 ASCII（0x20-0x7E）加水平制表符，
        // 不允许 CR / LF / NUL / 其他控制字符。这里直接检查。
        for evil in [
            "a\r\nX: y.png",
            "a\0b.png",
            "a\"b.png",
            "a;b.png",
            "\r\n\r\n",
            "中文\r\n注入.png",
        ] {
            let clean = sanitize_filename(evil);
            let header = content_disposition(&clean);
            for b in header.bytes() {
                assert!(
                    (0x20..=0x7E).contains(&b),
                    "文件名 {evil:?} 清洗后是 {clean:?}，头 {header:?} 含非法字节 {b:#04x}"
                );
            }
        }
    }
}
