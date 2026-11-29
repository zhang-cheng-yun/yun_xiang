//! 好友相关的校验规则。

use chat_common::error_codes::friend;
use chat_common::errors::{AppError, Result};

use crate::shared::UserId;

pub const MESSAGE_MAX: usize = 100;

pub fn validate_target(from_user_id: &UserId, to_user_id: &UserId) -> Result<()> {
    if from_user_id == to_user_id {
        return Err(AppError::validation(
            friend::CANNOT_SELF,
            "不能把自己加为好友",
        ));
    }
    Ok(())
}

/// 规整申请附言。
///
/// `None` 和「只有空白」都归一成 `None`——附言是可选的，前端可能传空
/// 字符串。长度按**字符**算，不是字节。
pub fn validate_message(message: Option<&str>) -> Result<Option<String>> {
    let Some(raw) = message else {
        return Ok(None);
    };
    let cleaned = raw.trim();
    if cleaned.is_empty() {
        return Ok(None);
    }
    if cleaned.chars().count() > MESSAGE_MAX {
        return Err(AppError::validation(
            friend::MESSAGE_TOO_LONG,
            format!("申请附言最多 {MESSAGE_MAX} 个字符"),
        )
        .with_details("max", MESSAGE_MAX));
    }
    Ok(Some(cleaned.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cannot_friend_self() {
        let a = UserId::new("u1");
        assert!(validate_target(&a, &a).is_err());
        assert!(validate_target(&a, &UserId::new("u2")).is_ok());
    }

    #[test]
    fn blank_message_becomes_none() {
        assert_eq!(validate_message(None).unwrap(), None);
        assert_eq!(validate_message(Some("")).unwrap(), None);
        assert_eq!(validate_message(Some("   ")).unwrap(), None);
        assert_eq!(validate_message(Some("\n\t")).unwrap(), None);
    }

    #[test]
    fn message_is_trimmed() {
        assert_eq!(
            validate_message(Some("  你好  ")).unwrap(),
            Some("你好".to_string())
        );
    }

    #[test]
    fn message_length_counts_chars() {
        // 100 个汉字 = 300 字节，但只有 100 个字符，应该通过
        let ok = "中".repeat(MESSAGE_MAX);
        assert!(validate_message(Some(&ok)).is_ok());

        let too_long = "中".repeat(MESSAGE_MAX + 1);
        let err = validate_message(Some(&too_long)).unwrap_err();
        assert_eq!(err.code, friend::MESSAGE_TOO_LONG);
    }
}
