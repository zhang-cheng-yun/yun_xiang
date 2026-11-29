//! 时钟。

use chat_domain::shared::Timestamp;

/// 当前 Unix 毫秒。
///
/// 抽成 trait 而不是直接调 `SystemTime::now()`，是为了让测试能控制时间：
/// 「富消息 7 天后冻结」这种规则如果没法把时钟拨到 8 天后，就只能靠等。
pub trait Clock: Send + Sync {
    fn now(&self) -> Timestamp;
}
