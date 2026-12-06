//! 交叉验证：Rust 版读取 **Python 版创建的数据库**。
//!
//! 这是 R2 的核心验收。如果不通，切换实现时就要导数据，「逐层替换」
//! 的方案就不成立了。
//!
//! fixture 由 `server/scripts/make_fixture.py` 生成，含：
//!
//! - 3 个用户（人类 A、人类 B、A 名下的 agent）
//! - 1 个群 + 3 个成员
//! - 3 条消息（文本 / 分段 / 富消息）
//! - 交互状态、已读位置、偏好、授权、好友申请各 1 条
//!
//! ## 为什么这个测试不能省略
//!
//! 单元测试都是「Rust 写、Rust 读」，两边用同一套映射代码，所以哪怕
//! 字段顺序、类型转换全错，测试也会通过。只有拿另一个实现写出来的库
//! 去读，才能证明「schema 约定真的对上了」。

use std::collections::BTreeMap;
use std::path::PathBuf;

use chat_capability::{
    ConversationStore, FileStore, FriendRequestStore, FriendshipStore, GrantStore, MessageStore,
    PreferenceStore, ReadStore, StateStore, UserStore,
};
use chat_domain::conversation::{ConversationKind, MemberRole};
use chat_domain::identity::{OwnerType, UserKind};
use chat_domain::messaging::MessageKind;
use chat_domain::shared::{ConversationId, MessageId, UserId};
use chat_store_sqlite::conversation_store::SqliteConversationStore;
use chat_store_sqlite::database::Database;
use chat_store_sqlite::friend_request_store::SqliteFriendRequestStore;
use chat_store_sqlite::friendship_store::SqliteFriendshipStore;
use chat_store_sqlite::grant_store::SqliteGrantStore;
use chat_store_sqlite::message_store::SqliteMessageStore;
use chat_store_sqlite::preference_store::SqlitePreferenceStore;
use chat_store_sqlite::read_store::SqliteReadStore;
use chat_store_sqlite::state_store::SqliteStateStore;
use chat_store_sqlite::user_store::SqliteUserStore;
use serde::Deserialize;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/fixtures")
}

#[derive(Deserialize)]
struct Ids {
    human_a: String,
    human_b: String,
    agent: String,
    conversation: String,
    m1: String,
    m2: String,
    m3: String,
}

fn load_ids() -> Ids {
    let path = fixture_dir().join("ids.json");
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "读不到 {}：{e}\n先跑 cd server && python scripts/make_fixture.py",
            path.display()
        )
    });
    serde_json::from_str(&raw).expect("ids.json 不是合法 JSON")
}

/// 复制一份 fixture 到临时目录再打开。
///
/// 直接打开原文件会让「有测试写入」和「有测试只读」互相污染——
/// `rust_can_write_into_python_database` 会往库里插第 4 条消息，另一个
/// 测试就数到了 4 条。每个测试用独立副本，互不影响。
async fn open() -> (tempfile::TempDir, Database) {
    let source = fixture_dir().join("python-created.db");
    assert!(
        source.exists(),
        "fixture 不存在：{}\n先跑 cd server && python scripts/make_fixture.py",
        source.display()
    );

    let dir = tempfile::tempdir().expect("建临时目录");
    let target = dir.path().join("chat.db");
    std::fs::copy(&source, &target).expect("复制 fixture");

    // WAL 文件如果存在也要一起复制，否则可能读到半截状态
    for suffix in ["-wal", "-shm"] {
        let from = source.with_file_name(format!(
            "{}{}",
            source.file_name().unwrap().to_string_lossy(),
            suffix
        ));
        if from.exists() {
            let to = target.with_file_name(format!("chat.db{suffix}"));
            let _ = std::fs::copy(&from, &to);
        }
    }

    let db = Database::open(&target)
        .await
        .expect("打开 Python 创建的数据库");
    (dir, db)
}

#[tokio::test]
async fn reads_users_written_by_python() {
    let (_dir, db) = open().await;
    let ids = load_ids();
    let users = SqliteUserStore::new(db.pool().clone());

    let a = users
        .get_by_id(&UserId::new(&ids.human_a))
        .await
        .unwrap()
        .expect("human_a 应该存在");
    assert_eq!(a.handle, "fixture_a");
    assert_eq!(a.display_name, "A 用户");
    assert_eq!(a.kind, UserKind::Human);
    assert_eq!(a.owner_type, OwnerType::User);
    assert!(a.is_admin, "fixture 里 A 是管理员");
    assert!(a.password_hash.is_some(), "人类账号应该有密码哈希");

    let agent = users
        .get_by_id(&UserId::new(&ids.agent))
        .await
        .unwrap()
        .expect("agent 应该存在");
    assert_eq!(agent.kind, UserKind::Agent);
    assert_eq!(
        agent.owner_id.as_ref().map(|id| id.as_str()),
        Some(ids.human_a.as_str()),
        "agent 的 owner 应该是 A"
    );
    assert!(agent.password_hash.is_none(), "agent 不应该有密码哈希");
}

#[tokio::test]
async fn verifies_password_hash_written_by_python() {
    // 这是最关键的一条：Python 用 argon2 生成的哈希，Rust 必须能验证。
    // 不通的话，切到 Rust 时所有用户都要重设密码。
    let (_dir, db) = open().await;
    let ids = load_ids();
    let users = SqliteUserStore::new(db.pool().clone());

    let a = users
        .get_by_id(&UserId::new(&ids.human_a))
        .await
        .unwrap()
        .unwrap();
    let hash = a.password_hash.expect("应该有哈希");

    assert!(
        chat_domain::identity::passwords::verify_password("password123", &hash),
        "Rust 无法验证 Python 生成的 argon2id 哈希"
    );
    assert!(
        !chat_domain::identity::passwords::verify_password("wrong", &hash),
        "错误密码不该通过"
    );
}

#[tokio::test]
async fn reads_conversation_and_members() {
    let (_dir, db) = open().await;
    let ids = load_ids();
    let convs = SqliteConversationStore::new(db.pool().clone());

    let conv = convs
        .get(&ConversationId::new(&ids.conversation))
        .await
        .unwrap()
        .expect("群应该存在");
    assert_eq!(conv.kind, ConversationKind::Group);
    assert_eq!(conv.title.as_deref(), Some("测试群"));
    assert!(!conv.is_dissolved());
    assert_eq!(conv.rich_freeze_after_seconds, 604_800);

    let members = convs.list_members(&conv.id, true).await.unwrap();
    assert_eq!(members.len(), 3, "群主 + 2 个成员");

    let owner = members
        .iter()
        .find(|m| m.role == MemberRole::Owner)
        .expect("应该有一个群主");
    assert_eq!(owner.user_id.as_str(), ids.human_a);

    // 三个用户都能看到这个群
    for uid in [&ids.human_a, &ids.human_b, &ids.agent] {
        let list = convs
            .list_for_user(&UserId::new(uid.as_str()))
            .await
            .unwrap();
        assert_eq!(list.len(), 1, "{uid} 应该能看到 1 个会话");
    }
}

#[tokio::test]
async fn reads_three_kinds_of_messages() {
    let (_dir, db) = open().await;
    let ids = load_ids();
    let msgs = SqliteMessageStore::new(db.pool().clone());
    let conv_id = ConversationId::new(&ids.conversation);

    let history = msgs
        .list_history(&conv_id, 0, None, 0, 100, None, None)
        .await
        .unwrap();
    assert_eq!(history.len(), 3);

    // 按 seq 升序
    let seqs: Vec<i64> = history.iter().map(|m| m.seq).collect();
    assert_eq!(seqs, vec![1, 2, 3]);

    // 1. 文本
    //
    // 注意纯文本消息也有 segments：`normalize_draft` 会把它补成「一段」，
    // 这样客户端只实现「按段渲染」一套逻辑就够了，不用区分「纯文本」和
    // 「分段」两种形态。
    let text = &history[0];
    assert_eq!(text.id.as_str(), ids.m1);
    assert_eq!(text.kind, MessageKind::Text);
    assert_eq!(text.body.as_deref(), Some("第一条文本消息"));
    assert_eq!(text.segments.len(), 1, "纯文本会被补成单段");
    assert_eq!(text.segments[0].text, "第一条文本消息");
    assert_eq!(text.segments[0].delay_ms, 0);

    // 2. 分段
    let segmented = &history[1];
    assert_eq!(segmented.id.as_str(), ids.m2);
    assert_eq!(segmented.segments.len(), 2);
    assert_eq!(segmented.segments[0].text, "第一句。");
    assert_eq!(segmented.segments[0].delay_ms, 100);
    assert_eq!(segmented.segments[1].delay_ms, 200);
    assert_eq!(segmented.body.as_deref(), Some("第一句。第二句。"));

    // 3. 富消息
    let rich = &history[2];
    assert_eq!(rich.id.as_str(), ids.m3);
    assert_eq!(rich.kind, MessageKind::Rich);
    let content = rich.rich.as_ref().expect("富消息应该有 rich 字段");
    assert!(
        content.html.contains("<pf-checklist"),
        "实际：{}",
        content.html
    );
    assert!(content.html.contains("data-pf-id=\"t1\""));
    assert_eq!(content.css, ".card { padding: 8px; }");
    assert_eq!(content.actions.len(), 1);
    assert_eq!(
        content.actions[0].action_type,
        chat_domain::shared::ActionType::ToggleItem
    );
}

#[tokio::test]
async fn reads_last_message_and_counts() {
    let (_dir, db) = open().await;
    let ids = load_ids();
    let msgs = SqliteMessageStore::new(db.pool().clone());
    let conv_id = ConversationId::new(&ids.conversation);

    let last = msgs.last_message(&conv_id, None).await.unwrap().unwrap();
    assert_eq!(last.seq, 3);

    assert_eq!(msgs.count_after(&conv_id, 0).await.unwrap(), 3);
    assert_eq!(msgs.count_after(&conv_id, 1).await.unwrap(), 2);
    assert_eq!(msgs.count_after(&conv_id, 3).await.unwrap(), 0);
}

#[tokio::test]
async fn reads_interaction_state() {
    let (_dir, db) = open().await;
    let ids = load_ids();
    let states = SqliteStateStore::new(db.pool().clone());

    let state = states
        .get(&MessageId::new(&ids.m3), "shared")
        .await
        .unwrap()
        .expect("应该有交互状态");
    assert_eq!(state.values()["t1"], serde_json::json!(true));
}

#[tokio::test]
async fn reads_read_position() {
    let (_dir, db) = open().await;
    let ids = load_ids();
    let reads = SqliteReadStore::new(db.pool().clone());

    let pos = reads
        .get(
            &UserId::new(&ids.human_b),
            &ConversationId::new(&ids.conversation),
        )
        .await
        .unwrap()
        .expect("应该有已读位置");
    assert_eq!(pos.last_read_seq, 2, "B 读到了第 2 条");

    let all = reads
        .list_for_conversation(&ConversationId::new(&ids.conversation))
        .await
        .unwrap();
    assert_eq!(all.len(), 1);
}

#[tokio::test]
async fn reads_preference_and_grant() {
    let (_dir, db) = open().await;
    let ids = load_ids();

    let prefs = SqlitePreferenceStore::new(db.pool().clone());
    let value = prefs
        .get(&UserId::new(&ids.human_a), "style.pf_vars")
        .await
        .unwrap()
        .expect("应该有偏好");
    assert_eq!(value["--pf-accent"], serde_json::json!("#dc2626"));

    let all = prefs.list(&UserId::new(&ids.human_a)).await.unwrap();
    assert_eq!(all.len(), 1);
    assert!(all.contains_key("style.pf_vars"));

    let grants = SqliteGrantStore::new(db.pool().clone());
    assert!(
        grants
            .has(&UserId::new(&ids.human_a), &UserId::new(&ids.agent))
            .await
            .unwrap(),
        "A 应该授权了 agent"
    );
    assert!(!grants
        .has(&UserId::new(&ids.human_b), &UserId::new(&ids.agent))
        .await
        .unwrap());
}

#[tokio::test]
async fn reads_friendship_and_request() {
    let (_dir, db) = open().await;
    let ids = load_ids();

    let friends = SqliteFriendshipStore::new(db.pool().clone());
    assert!(friends
        .are_friends(&UserId::new(&ids.human_a), &UserId::new(&ids.human_b))
        .await
        .unwrap());
    // 双向
    assert!(friends
        .are_friends(&UserId::new(&ids.human_b), &UserId::new(&ids.human_a))
        .await
        .unwrap());

    let list = friends
        .list_friends(&UserId::new(&ids.human_a))
        .await
        .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].friend_id.as_str(), ids.human_b);

    let requests = SqliteFriendRequestStore::new(db.pool().clone());
    let incoming = requests
        .list_incoming(&UserId::new(&ids.agent))
        .await
        .unwrap();
    assert_eq!(incoming.len(), 1);
    assert_eq!(incoming[0].message.as_deref(), Some("你好机器人"));
    assert_eq!(incoming[0].from_user_id.as_str(), ids.human_b);
}

#[tokio::test]
async fn rust_can_write_into_python_database() {
    // 反向：Rust 写进去，后面由 Python 脚本读回验证。
    let (_dir, db) = open().await;
    let ids = load_ids();
    let msgs = SqliteMessageStore::new(db.pool().clone());
    let conv_id = ConversationId::new(&ids.conversation);

    let seq = msgs.next_seq(&conv_id).await.unwrap();
    assert_eq!(seq, 4, "Python 写了 3 条，下一个应该是 4");

    msgs.append(&chat_domain::messaging::Message {
        id: MessageId::new("rust-written-1"),
        conversation_id: conv_id.clone(),
        seq,
        sender_id: UserId::new(&ids.human_a),
        kind: MessageKind::Text,
        body: Some("这条是 Rust 写的".to_string()),
        segments: Vec::new(),
        rich: None,
        file_id: None,
        state_scope: chat_domain::messaging::StateScope::PerUser,
        requested_by: None,
        origin: "human".to_string(),
        reply_to: None,
        created_at: chat_domain::shared::Timestamp(1_700_000_000_000),
    })
    .await
    .unwrap();

    let read = msgs
        .get(&MessageId::new("rust-written-1"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(read.seq, 4);
    assert_eq!(read.body.as_deref(), Some("这条是 Rust 写的"));
}

/// 编译期确认：所有 store 都能构造出来（组合根要用）。
#[allow(dead_code)]
fn _all_stores_are_constructible(pool: sqlx::SqlitePool, dir: PathBuf) {
    let _users = SqliteUserStore::new(pool.clone());
    let _convs = SqliteConversationStore::new(pool.clone());
    let _msgs = SqliteMessageStore::new(pool.clone());
    let _states = SqliteStateStore::new(pool.clone());
    let _reads = SqliteReadStore::new(pool.clone());
    let _prefs = SqlitePreferenceStore::new(pool.clone());
    let _grants = SqliteGrantStore::new(pool.clone());
    let _friends = SqliteFriendshipStore::new(pool.clone());
    let _requests = SqliteFriendRequestStore::new(pool.clone());
    let _files = chat_store_sqlite::file_store::SqliteFileStore::new(pool, dir);
    let _: &dyn FileStore = &_files;
    let _: &dyn PreferenceStore = &_prefs;
    let _: BTreeMap<String, serde_json::Value> = BTreeMap::new();
}
