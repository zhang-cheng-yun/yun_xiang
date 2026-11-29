//! 时钟。

use std::time::{SystemTime, UNIX_EPOCH};

use chat_capability::Clock;
use chat_domain::shared::Timestamp;

/// 读系统时钟。
///
/// 抽成 trait 的实现在这里，而不是在 `chat-domain` 里：领域层不该知道
/// 「时间从哪来」，它只接收 `Timestamp`。
pub struct SystemClock;

impl SystemClock {
    pub fn new() -> Self {
        Self
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            // 时钟被调到 1970 之前时返回 0 而不是 panic
            .unwrap_or(0);
        Timestamp(millis)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn now_is_after_2020() {
        // 2020-01-01 的毫秒值
        let clock = SystemClock::new();
        assert!(clock.now().as_millis() > 1_577_836_800_000);
    }

    #[test]
    fn now_advances() {
        let clock = SystemClock::new();
        let a = clock.now();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let b = clock.now();
        assert!(b.as_millis() >= a.as_millis());
    }
}
