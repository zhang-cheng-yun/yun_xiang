//! Golden test：会话权限矩阵必须和 Python 参考实现逐条一致。
//!
//! `conversation_permissions.json` 里每一条都同时给出七种判定结果，
//! 所以一条样本能覆盖七个函数。16 条样本 = 112 个断言点。
//!
//! 其中几条是产品里刻意设计的取舍，改实现时最容易破坏：
//!
//! - `admin` 不能踢 `admin`（只能踢 `member`）
//! - `owner` 不能踢自己
//! - 已解散的会话任何人都不能踢人、不能改角色
//! - 已退出的成员**能读**但**不能发**（保留只读历史）
//! - 管理员能配置「普通 agent」，但不能配置「管理员级 agent」

use chat_domain::conversation::models::{
    Conversation, ConversationKind, HistoryVisibility, MemberRole, Membership, Visibility,
};
use chat_domain::conversation::permissions::{
    can_configure_agent, can_dissolve, can_invite, can_kick, can_read, can_send, can_set_role,
    direct_key_for,
};
use chat_domain::shared::{ConversationId, Timestamp, UserId};
use serde::Deserialize;

fn load<T: for<'de> Deserialize<'de>>(name: &str) -> Vec<T> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden")
        .join(name);
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "读不到 {}：{e}\n先跑 python scripts/export_golden.py",
            path.display()
        )
    });
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{} 不是合法 JSON：{e}", path.display()))
}

#[derive(Deserialize)]
struct MemberJson {
    user_id: String,
    role: String,
    active: bool,
}

impl MemberJson {
    fn to_membership(&self) -> Membership {
        let role = match self.role.as_str() {
            "owner" => MemberRole::Owner,
            "admin" => MemberRole::Admin,
            "member" => MemberRole::Member,
            other => panic!("未知 role: {other}"),
        };
        Membership {
            conversation_id: ConversationId::new("c1"),
            user_id: UserId::new(&self.user_id),
            role,
            joined_at: Timestamp(0),
            left_at: if self.active {
                None
            } else {
                Some(Timestamp(500))
            },
        }
    }
}

#[derive(Deserialize)]
struct PermissionCase {
    actor_label: String,
    target_label: String,
    actor: Option<MemberJson>,
    target: Option<MemberJson>,
    dissolved: bool,
    can_read: bool,
    can_send: bool,
    can_invite: bool,
    can_kick: bool,
    can_set_role: bool,
    can_configure_agent: bool,
    can_dissolve: bool,
}

fn conversation(dissolved: bool) -> Conversation {
    Conversation {
        id: ConversationId::new("c1"),
        kind: ConversationKind::Group,
        title: Some("测试群".to_string()),
        created_by: UserId::new("u1"),
        direct_key: None,
        visibility: Visibility::Private,
        history_visibility: HistoryVisibility::AfterJoin,
        rich_freeze_after_seconds: 604_800,
        dissolved_at: if dissolved {
            Some(Timestamp(1000))
        } else {
            None
        },
        created_at: Timestamp(0),
    }
}

#[test]
fn permission_matrix_matches_python() {
    let cases: Vec<PermissionCase> = load("conversation_permissions.json");
    assert!(!cases.is_empty());

    let mut failures = Vec::new();

    for case in &cases {
        let conv = conversation(case.dissolved);
        let actor = case.actor.as_ref().map(MemberJson::to_membership);
        let target = case.target.as_ref().map(MemberJson::to_membership);

        let got = [
            ("can_read", can_read(actor.as_ref()), case.can_read),
            ("can_send", can_send(actor.as_ref(), &conv), case.can_send),
            (
                "can_invite",
                can_invite(actor.as_ref(), &conv),
                case.can_invite,
            ),
            (
                "can_kick",
                can_kick(actor.as_ref(), target.as_ref(), &conv),
                case.can_kick,
            ),
            (
                "can_set_role",
                can_set_role(actor.as_ref(), target.as_ref(), &conv),
                case.can_set_role,
            ),
            (
                "can_configure_agent",
                can_configure_agent(actor.as_ref(), target.as_ref(), &conv),
                case.can_configure_agent,
            ),
            (
                "can_dissolve",
                can_dissolve(actor.as_ref(), &conv),
                case.can_dissolve,
            ),
        ];

        for (name, actual, expected) in got {
            if actual != expected {
                failures.push(format!(
                    "  {} vs {}（dissolved={}）: {} 期望 {} 实际 {}",
                    case.actor_label, case.target_label, case.dissolved, name, expected, actual
                ));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "{} 处不一致：\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[derive(Deserialize)]
struct DirectKeyCase {
    first: String,
    second: String,
    expected: String,
}

#[test]
fn direct_key_matches_python() {
    let cases: Vec<DirectKeyCase> = load("conversation_direct_key.json");
    let mut failures = Vec::new();

    for case in &cases {
        let got = direct_key_for(&UserId::new(&case.first), &UserId::new(&case.second));
        if got != case.expected {
            failures.push(format!(
                "  ({}, {}) 期望 {:?} 实际 {:?}",
                case.first, case.second, case.expected, got
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "{} 处不一致：\n{}",
        failures.len(),
        failures.join("\n")
    );
}
