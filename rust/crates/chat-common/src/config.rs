//! 配置加载。
//!
//! 为什么集中在一处
//! ----------------
//! 如果每个模块自己读环境变量，"消息最大 4KB"这条规则会散落在领域层校验、
//! 接入层解析、CLI 参数检查三处，改一次要改三处。所有可调参数在这里读一次，
//! 其他地方只接收值。
//!
//! 环境变量名和 Python 版**完全一致**，所以同一个部署脚本能启动两种实现。

use std::path::{Path, PathBuf};

fn env_str(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

fn env_int(name: &str, default: u64) -> u64 {
    match std::env::var(name) {
        Ok(raw) if !raw.is_empty() => raw
            .parse()
            .unwrap_or_else(|_| panic!("环境变量 {name} 必须是整数，实际是 {raw:?}")),
        _ => default,
    }
}

fn env_bool(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(raw) if !raw.is_empty() => matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        _ => default,
    }
}

/// 各类输入的硬上限。
///
/// 集中在一处的理由是：领域层校验要用它，接入层提前拒绝也要用它，两端必须
/// 看到同一组数字，否则会出现「接入层放行、领域层报错」的不一致体验。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub text_bytes: u64,
    pub rich_html_bytes: u64,
    pub rich_css_bytes: u64,
    pub attachment_bytes: u64,
    pub segments_max: usize,
    pub segment_chars_max: usize,
    pub segment_delay_ms_max: u64,
    pub messages_per_page_max: usize,
    pub agents_per_user: u64,
    /// 图片小于这个尺寸时，消息里直接带 base64。
    ///
    /// agent 拿到就能喂给多模态模型，不用再发一次请求下载。超过这个尺寸只给
    /// URL——把几 MB 塞进每条消息会明显拖慢列表和历史接口。
    pub inline_image_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            text_bytes: 4096,
            rich_html_bytes: 65_536,
            rich_css_bytes: 32_768,
            attachment_bytes: 50 * 1024 * 1024,
            segments_max: 50,
            segment_chars_max: 2_000,
            segment_delay_ms_max: 2_000,
            messages_per_page_max: 100,
            agents_per_user: 10,
            inline_image_bytes: 200_000,
        }
    }
}

impl Limits {
    pub fn from_env() -> Self {
        let d = Self::default();
        Self {
            text_bytes: env_int("CHAT_LIMIT_TEXT_BYTES", d.text_bytes),
            rich_html_bytes: env_int("CHAT_LIMIT_RICH_HTML_BYTES", d.rich_html_bytes),
            rich_css_bytes: env_int("CHAT_LIMIT_RICH_CSS_BYTES", d.rich_css_bytes),
            attachment_bytes: env_int("CHAT_LIMIT_ATTACHMENT_BYTES", d.attachment_bytes),
            segments_max: env_int("CHAT_LIMIT_SEGMENTS_MAX", d.segments_max as u64) as usize,
            segment_chars_max: env_int("CHAT_LIMIT_SEGMENT_CHARS_MAX", d.segment_chars_max as u64)
                as usize,
            segment_delay_ms_max: env_int(
                "CHAT_LIMIT_SEGMENT_DELAY_MS_MAX",
                d.segment_delay_ms_max,
            ),
            messages_per_page_max: env_int(
                "CHAT_LIMIT_MESSAGES_PER_PAGE_MAX",
                d.messages_per_page_max as u64,
            ) as usize,
            agents_per_user: env_int("CHAT_LIMIT_AGENTS_PER_USER", d.agents_per_user),
            inline_image_bytes: env_int("CHAT_LIMIT_INLINE_IMAGE_BYTES", d.inline_image_bytes),
        }
    }
}

/// 进程级配置。只在启动时构造一次。
#[derive(Debug, Clone)]
pub struct Config {
    pub data_dir: PathBuf,
    pub database_url: String,
    pub host: String,
    pub port: u16,
    pub log_level: String,
    pub token_ttl_seconds: u64,
    pub agent_token_ttl_seconds: u64,
    pub limits: Limits,
    pub allow_open_registration: bool,
    /// 前端静态文件目录。目录不存在时不挂载前端，只提供 API。
    pub web_dir: PathBuf,
}

impl Config {
    pub fn from_env() -> Self {
        let data_dir = PathBuf::from(env_str("CHAT_DATA_DIR", "./data"));
        let data_dir = std::fs::canonicalize(&data_dir).unwrap_or(data_dir);

        let database_url = env_str(
            "CHAT_DATABASE_URL",
            &format!("sqlite://{}", data_dir.join("chat.db").display()),
        );

        Self {
            web_dir: default_web_dir(),
            data_dir,
            database_url,
            host: env_str("CHAT_HOST", "127.0.0.1"),
            port: env_int("CHAT_PORT", 8000) as u16,
            log_level: env_str("CHAT_LOG_LEVEL", "INFO"),
            token_ttl_seconds: env_int("CHAT_TOKEN_TTL_SECONDS", 86_400),
            agent_token_ttl_seconds: env_int("CHAT_AGENT_TOKEN_TTL_SECONDS", 365 * 86_400),
            limits: Limits::from_env(),
            allow_open_registration: env_bool("CHAT_ALLOW_OPEN_REGISTRATION", true),
        }
    }

    /// 创建数据目录。启动时调用一次。
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(self.data_dir.join("files"))?;
        std::fs::create_dir_all(self.data_dir.join("tmp"))?;
        Ok(())
    }

    /// SQLite 文件路径（从 `database_url` 里取）。
    pub fn database_path(&self) -> PathBuf {
        let raw = self
            .database_url
            .strip_prefix("sqlite://")
            .unwrap_or(&self.database_url);
        PathBuf::from(raw)
    }
}

/// 前端静态文件目录。
///
/// 优先级：环境变量 → 可执行文件旁边 → 当前目录下的 `web/`。
///
/// 和 Python 版的差别：Python 用 `__file__` 往上推源码布局，Rust 编成二进制
/// 之后没有源码路径，所以改成「可执行文件旁边」。部署时把 `web/` 放在
/// 二进制同级目录即可。
fn default_web_dir() -> PathBuf {
    if let Ok(configured) = std::env::var("CHAT_WEB_DIR") {
        return Path::new(&configured).to_path_buf();
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("web");
            if candidate.is_dir() {
                return candidate;
            }
        }
    }

    PathBuf::from("web")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_limits_match_python() {
        let l = Limits::default();
        assert_eq!(l.text_bytes, 4096);
        assert_eq!(l.rich_html_bytes, 65_536);
        assert_eq!(l.rich_css_bytes, 32_768);
        assert_eq!(l.attachment_bytes, 50 * 1024 * 1024);
        assert_eq!(l.segments_max, 50);
        assert_eq!(l.segment_chars_max, 2_000);
        assert_eq!(l.segment_delay_ms_max, 2_000);
        assert_eq!(l.messages_per_page_max, 100);
        assert_eq!(l.agents_per_user, 10);
        assert_eq!(l.inline_image_bytes, 200_000);
    }

    #[test]
    fn env_int_falls_back_on_empty() {
        // 空字符串视为未设置，和 Python 版的 `if raw is None or raw == ""` 一致
        std::env::set_var("CHAT_TEST_EMPTY_INT", "");
        assert_eq!(env_int("CHAT_TEST_EMPTY_INT", 42), 42);
        std::env::remove_var("CHAT_TEST_EMPTY_INT");
    }

    #[test]
    fn env_bool_accepts_known_truthy_values() {
        for raw in ["1", "true", "TRUE", "yes", "on", " On "] {
            std::env::set_var("CHAT_TEST_BOOL", raw);
            assert!(env_bool("CHAT_TEST_BOOL", false), "raw = {raw:?}");
        }
        for raw in ["0", "false", "no", "off", "anything"] {
            std::env::set_var("CHAT_TEST_BOOL", raw);
            assert!(!env_bool("CHAT_TEST_BOOL", true), "raw = {raw:?}");
        }
        std::env::remove_var("CHAT_TEST_BOOL");
    }

    #[test]
    fn database_path_strips_sqlite_prefix() {
        let cfg = Config {
            data_dir: PathBuf::from("/tmp/x"),
            database_url: "sqlite:///tmp/x/chat.db".to_string(),
            host: "127.0.0.1".to_string(),
            port: 8000,
            log_level: "INFO".to_string(),
            token_ttl_seconds: 86_400,
            agent_token_ttl_seconds: 31_536_000,
            limits: Limits::default(),
            allow_open_registration: true,
            web_dir: PathBuf::from("web"),
        };
        assert_eq!(cfg.database_path(), PathBuf::from("/tmp/x/chat.db"));
    }
}
