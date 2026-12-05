//! 能力接口。
//!
//! 这一层只有 trait 定义，没有任何实现。应用层依赖这些 trait，具体用
//! SQLite 还是内存由组合根决定。
//!
//! ## 为什么用 `async-trait`
//!
//! Rust 1.75 起支持在 trait 里写 `async fn`，但**不支持 `dyn`**。而我们的
//! 组合根需要把实现存成 `Box<dyn UserStore>` 来注入，所以必须用
//! `async-trait` 宏——它把 `async fn` 展开成返回 `Pin<Box<dyn Future>>`，
//! 这种形式 `dyn` 可以用。
//!
//! 代价是每次调用有一次堆分配。相对于一次数据库往返，这个开销可以忽略。
//!
//! ## 错误类型
//!
//! 所有方法返回 `Result<T>`（`chat_common::errors::Result`）。存储层的
//! 底层错误（SQLite 错误、IO 错误）要在实现里转成 `AppError`，不能让它们
//! 泄漏到应用层——否则接入层又要认识一套新的错误类型。

pub mod clock;
pub mod conversation_hide_store;
pub mod conversation_store;
pub mod event_bus;
pub mod file_store;
pub mod friend_request_store;
pub mod friendship_store;
pub mod grant_store;
pub mod id_generator;
pub mod message_store;
pub mod preference_store;
pub mod read_store;
pub mod state_store;
pub mod token_store;
pub mod user_store;

pub use clock::Clock;
pub use conversation_hide_store::{ConversationHide, ConversationHideStore};
pub use conversation_store::ConversationStore;
pub use event_bus::{BroadcastEventBus, Event, EventBus, SharedEventBus};
pub use file_store::{FileStore, StoredFile};
pub use friend_request_store::FriendRequestStore;
pub use friendship_store::FriendshipStore;
pub use grant_store::GrantStore;
pub use id_generator::IdGenerator;
pub use message_store::MessageStore;
pub use preference_store::PreferenceStore;
pub use read_store::ReadStore;
pub use state_store::StateStore;
pub use token_store::{TokenRecord, TokenStore};
pub use user_store::UserStore;
