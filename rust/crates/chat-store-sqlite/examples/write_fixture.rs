//! 往 fixture 数据库里写一条消息，供 Python 脚本读回验证。
//!
//! 这是交叉验证的反向一半：Python 写 → Rust 读（在 `tests/cross_implementation.rs`），
//! Rust 写 → Python 读（本程序 + `server/scripts/verify_rust_write.py`）。
//!
//! ```text
//! cd rust
//! cargo run -p chat-store-sqlite --example write_fixture
//! ```

use std::path::PathBuf;

use chat_capability::MessageStore;
use chat_domain::messaging::{Message, MessageKind, StateScope};
use chat_domain::shared::{ConversationId, MessageId, Timestamp, UserId};
use chat_store_sqlite::database::Database;
use chat_store_sqlite::message_store::SqliteMessageStore;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/fixtures");
    let source = fixtures.join("python-created.db");

    if !source.exists() {
        eprintln!(
            "fixture 不存在：{}\n先跑 cd server && python scripts/make_fixture.py",
            source.display()
        );
        std::process::exit(1);
    }

    // 写到独立副本，不污染 fixture：否则交叉测试会数到 4 条消息而失败。
    let path = fixtures.join("rust-written.db");
    std::fs::copy(&source, &path)?;
    let _ = std::fs::remove_file(fixtures.join("rust-written.db-wal"));
    let _ = std::fs::remove_file(fixtures.join("rust-written.db-shm"));

    let ids_raw = std::fs::read_to_string(path.with_file_name("ids.json"))?;
    let ids: serde_json::Value = serde_json::from_str(&ids_raw)?;
    let conversation_id = ids["conversation"].as_str().unwrap().to_string();
    let sender_id = ids["human_a"].as_str().unwrap().to_string();

    let db = Database::open(&path).await?;
    let msgs = SqliteMessageStore::new(db.pool().clone());

    let conv_id = ConversationId::new(&conversation_id);
    let seq = msgs.next_seq(&conv_id).await?;

    msgs.append(&Message {
        id: MessageId::new("rust-written-by-example"),
        conversation_id: conv_id,
        seq,
        sender_id: UserId::new(&sender_id),
        kind: MessageKind::Text,
        body: Some("这条消息由 Rust 写入".to_string()),
        segments: vec![chat_domain::messaging::MessageSegment {
            text: "这条消息由 Rust 写入".to_string(),
            delay_ms: 0,
        }],
        rich: None,
        file_id: None,
        state_scope: StateScope::PerUser,
        requested_by: None,
        origin: "human".to_string(),
        reply_to: None,
        created_at: Timestamp(1_700_000_000_000),
    })
    .await?;

    println!("已写入：id=rust-written-by-example seq={seq}");
    Ok(())
}
