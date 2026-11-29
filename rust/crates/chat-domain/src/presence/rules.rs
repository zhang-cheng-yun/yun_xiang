//! 已读位置与「正在输入」的规则。
//!
//! 已读位置为什么「只前进不后退」
//! ------------------------------
//! 用户可能同时开着两个窗口，一个在看最新消息、一个翻到了三天前。如果两个
//! 窗口都上报已读位置，后到的旧位置会把已读数推回去，未读数突然变多。
//! 取最大值可以避免这种抖动。
//!
//! 「正在输入」为什么不落库
//! ------------------------
//! 它只是一个瞬时提示，价值在于「现在」。存进数据库既浪费写入，又要在读取
//! 时判断过期。所以它只走 WebSocket：客户端节流发送，服务端广播，接收方
//! 5 秒没收到新事件就自动隐藏。

use std::cmp::max;

use chat_common::error_codes::presence;
use chat_common::errors::{AppError, Result};

use crate::shared::Timestamp;

pub const TYPING_TTL_SECONDS: i64 = 5;

pub fn validate_seq(seq: i64) -> Result<i64> {
    if seq < 0 {
        return Err(AppError::validation(
            presence::INVALID_SEQ,
            "已读序号不能是负数",
        ));
    }
    Ok(seq)
}

/// 已读位置只前进。接受旧的或重复的值，但结果不会变小。
pub fn advance(current: i64, incoming: i64) -> i64 {
    max(current, incoming)
}

/// 「正在输入」是否已过期。
///
/// 用 `>` 而不是 `>=`：正好等于 TTL 时还没过期，和 `is_frozen` 的边界
/// 处理保持一致。
pub fn is_typing_expired(at: Timestamp, now: Timestamp) -> bool {
    now.as_millis() - at.as_millis() > TYPING_TTL_SECONDS * 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seq_must_not_be_negative() {
        assert_eq!(validate_seq(0).unwrap(), 0);
        assert_eq!(validate_seq(42).unwrap(), 42);
        assert!(validate_seq(-1).is_err());
    }

    #[test]
    fn advance_only_moves_forward() {
        assert_eq!(advance(0, 5), 5);
        assert_eq!(advance(5, 5), 5);
        // 旧位置不该把已读推回去
        assert_eq!(advance(10, 3), 10);
    }

    #[test]
    fn typing_boundary_is_exclusive() {
        let at = Timestamp(1_000_000);
        assert!(!is_typing_expired(at, Timestamp(1_005_000))); // 正好 5 秒：未过期
        assert!(is_typing_expired(at, Timestamp(1_005_001))); // 多 1 毫秒：过期
        assert!(!is_typing_expired(at, Timestamp(1_000_000)));
    }
}
