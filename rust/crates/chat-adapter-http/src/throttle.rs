//! 登录失败限速。
//!
//! ## 为什么需要
//!
//! 之前没有任何限流：连续错误的密码可以无限次尝试。argon2id 的慢哈希
//! （每次约 240ms / 64MiB）确实把爆破速度压到每秒几次，但代价是**每次尝试
//! 都真的烧掉一个 CPU 核 240ms**——不限速时它反而成了攻击者消耗服务器
//! 的手段。所以「慢哈希」和「限速」必须一起用。
//!
//! ## 为什么放在进程内存里
//!
//! 部署是单进程 + SQLite（几十人规模），不需要额外的表、也不需要清理任务。
//! 进程重启会丢计数——但重启不是攻击者能触发的，丢计数对他没有好处。
//!
//! ## 为什么按用户名而不是 IP
//!
//! 拿真实 IP 依赖反向代理正确设置 `X-Forwarded-For`，而部署文档没有强制
//! 这一点。按用户名限速能挡住「猜某个账号的密码」这个主要威胁；换用户名
//! 广撒网则被 argon2 的慢哈希拖住。

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 连续失败多少次之后锁定。
const MAX_FAILURES: u32 = 5;

/// 锁多久。
const LOCK_FOR: Duration = Duration::from_secs(60);

/// 最后一次失败之后多久没再失败，就把计数清零。
///
/// 不清零的话，一个用户一天里零散打错几次密码，攒够 5 次就再也登不进来。
const RESET_AFTER: Duration = Duration::from_secs(600);

#[derive(Default)]
struct Entry {
    failures: u32,
    last_failure: Option<Instant>,
    locked_until: Option<Instant>,
}

/// 按用户名记录登录失败次数。
#[derive(Default)]
pub struct LoginThrottle {
    entries: Mutex<HashMap<String, Entry>>,
}

impl LoginThrottle {
    pub fn new() -> Self {
        Self::default()
    }

    /// 还要等多久才能再试。`None` 表示现在就可以试。
    pub fn retry_after(&self, key: &str) -> Option<Duration> {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let entry = entries.get_mut(key)?;
        let now = Instant::now();

        if let Some(until) = entry.locked_until {
            if until > now {
                return Some(until - now);
            }
            // 锁已过期：清零重来
            entry.locked_until = None;
            entry.failures = 0;
        }

        // 太久没失败过，也清零
        if let Some(last) = entry.last_failure {
            if now.duration_since(last) > RESET_AFTER {
                entries.remove(key);
            }
        }

        None
    }

    /// 记一次失败。返回「这次失败之后是不是被锁上了」。
    pub fn record_failure(&self, key: &str) -> bool {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let entry = entries.entry(key.to_string()).or_default();

        entry.failures = entry.failures.saturating_add(1);
        entry.last_failure = Some(now);

        if entry.failures >= MAX_FAILURES {
            entry.locked_until = Some(now + LOCK_FOR);
            entry.failures = 0;
            return true;
        }
        false
    }

    /// 登录成功：把这个用户名的失败记录清掉。
    pub fn record_success(&self, key: &str) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_after_max_failures() {
        let throttle = LoginThrottle::new();
        for _ in 0..MAX_FAILURES - 1 {
            assert!(!throttle.record_failure("alice"));
            assert!(throttle.retry_after("alice").is_none());
        }
        assert!(throttle.record_failure("alice"));
        assert!(throttle.retry_after("alice").is_some());
    }

    #[test]
    fn success_clears_history() {
        let throttle = LoginThrottle::new();
        for _ in 0..MAX_FAILURES - 1 {
            throttle.record_failure("alice");
        }
        throttle.record_success("alice");
        // 清零之后再失败 4 次，不应该被锁
        for _ in 0..MAX_FAILURES - 1 {
            assert!(!throttle.record_failure("alice"));
        }
        assert!(throttle.retry_after("alice").is_none());
    }

    #[test]
    fn other_users_are_not_affected() {
        let throttle = LoginThrottle::new();
        for _ in 0..MAX_FAILURES {
            throttle.record_failure("alice");
        }
        assert!(throttle.retry_after("bob").is_none());
    }
}
