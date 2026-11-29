//! 好友模块的数据形状。

use serde::{Deserialize, Serialize};

use crate::shared::{Timestamp, UserId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestStatus {
    Pending,
    Accepted,
    Rejected,
    /// 发起方撤回。
    ///
    /// 和 `Rejected` 分开记：被拒是「对方不同意」，撤回是「我自己收回」。
    /// 两者的通知方向也不同——撤回不发事件给任何人。
    Withdrawn,
}

impl RequestStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Withdrawn => "withdrawn",
        }
    }

    /// 只有待处理的申请能被同意、拒绝或撤回。
    pub fn is_pending(self) -> bool {
        matches!(self, Self::Pending)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendRequest {
    pub id: String,
    pub from_user_id: UserId,
    pub to_user_id: UserId,
    pub message: Option<String>,
    pub status: RequestStatus,
    pub created_at: Timestamp,
    /// 最后一次状态变化的时间。
    pub updated_at: Timestamp,
}

/// 一条好友关系。
///
/// 存成「一个用户指向另一个用户」的单向记录，查询时两个方向都查，得到的
/// 就是「互为好友」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Friendship {
    pub user_id: UserId,
    pub friend_id: UserId,
    pub created_at: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_serializes_as_snake_case() {
        assert_eq!(
            serde_json::to_string(&RequestStatus::Pending).unwrap(),
            "\"pending\""
        );
        assert_eq!(RequestStatus::Withdrawn.as_str(), "withdrawn");
    }

    #[test]
    fn only_pending_can_be_resolved() {
        assert!(RequestStatus::Pending.is_pending());
        for other in [
            RequestStatus::Accepted,
            RequestStatus::Rejected,
            RequestStatus::Withdrawn,
        ] {
            assert!(!other.is_pending());
        }
    }
}
