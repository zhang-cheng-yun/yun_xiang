//! 标识符类型。
//!
//! 为什么用 newtype 而不是裸 `String`
//! ----------------------------------
//! 用 `struct UserId(pub String)` 之后，把会话 ID 传给要用户 ID 的参数会
//! **编译报错**：
//!
//! ```compile_fail
//! fn needs_user(id: UserId) {}
//! needs_user(ConversationId("x".into()));  // 类型不匹配，编译不过
//! ```
//!
//! 如果两个都是 `String`，编译器不会报错，只有运行时才会发现「查不到这个
//! 用户」——而且报的是「用户不存在」，不是「你传错参数了」。
//!
//! 运行时开销是零：`String` 外面包一层不占额外空间，编译后和裸 `String`
//! 一样。
//!
//! ID 的生成规则在能力层（`IdGenerator`），这里只定义类型。

use serde::{Deserialize, Serialize};

macro_rules! id_type {
    ($name:ident, $doc:expr) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_string())
            }
        }
    };
}

id_type!(UserId, "用户 ID（人类或 agent）。");
id_type!(ConversationId, "会话 ID。");
id_type!(MessageId, "消息 ID。");
id_type!(TokenId, "token ID。");

/// 毫秒 Unix 时间戳。
///
/// 所有时间字段统一用这个类型，避免有的地方存日期时间、有的地方存字符串。
/// 选毫秒而不是秒，是因为前端 JS 的 `Date` 用毫秒——用秒的话每次跨语言都
/// 要乘 1000，很容易漏。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(pub i64);

impl Timestamp {
    pub fn as_millis(self) -> i64 {
        self.0
    }
}

impl std::fmt::Display for Timestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_distinct_types() {
        let user = UserId::new("u1");
        assert_eq!(user.as_str(), "u1");
        assert_eq!(user.to_string(), "u1");
    }

    #[test]
    fn serde_is_transparent() {
        let id = UserId::new("abc");
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"abc\"");
    }

    #[test]
    fn timestamp_serializes_as_number() {
        let ts = Timestamp(1_795_338_952_000);
        assert_eq!(serde_json::to_string(&ts).unwrap(), "1795338952000");
    }
}
