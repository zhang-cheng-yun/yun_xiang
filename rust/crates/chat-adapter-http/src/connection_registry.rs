//! 在线连接的注册表。
//!
//! 一个用户可以有多个连接（网页、多个标签页、CLI 适配器）。推送时按
//! `user_id` 找到所有连接，各自发一份。
//!
//! 为什么事件自带 `member_ids` 而不是维护「谁订阅了哪个会话」
//! ----------------------------------------------------------
//! 那需要一张订阅表，还要处理「加入会话时订阅、退出时退订」的时序问题。
//! 事件里已经带了「事件发生时会话里的活跃成员」，直接按它推就够了。
//!
//! 代价是：每个连接都会收到它所在**所有**会话的事件，客户端自己按
//! `conversation_id` 过滤。对这个规模（几十人）来说完全可以接受。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chat_domain::shared::UserId;
use serde_json::Value;
use tokio::sync::mpsc;

/// 一个连接的发件端。
///
/// 用 `mpsc` 而不是直接持有 WebSocket：HTTP handler 和事件推送任务不在
/// 同一个任务里，它们之间只能通过 channel 通信。
pub struct Connection {
    id: u64,
    sender: mpsc::UnboundedSender<Value>,
}

impl Connection {
    pub fn id(&self) -> u64 {
        self.id
    }

    /// 发一条消息。连接已关闭时返回 `false`。
    pub fn send(&self, payload: Value) -> bool {
        self.sender.send(payload).is_ok()
    }
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    by_user: HashMap<String, Vec<Arc<Connection>>>,
}

/// 连接注册表。
#[derive(Clone, Default)]
pub struct ConnectionRegistry {
    inner: Arc<Mutex<Inner>>,
}

impl ConnectionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册一个连接，返回它和接收端。
    pub fn register(&self, user_id: &UserId) -> (Arc<Connection>, mpsc::UnboundedReceiver<Value>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.next_id += 1;
        let connection = Arc::new(Connection {
            id: inner.next_id,
            sender,
        });
        inner
            .by_user
            .entry(user_id.as_str().to_string())
            .or_default()
            .push(connection.clone());
        (connection, receiver)
    }

    /// 注销。连接已经不在表里时什么也不做（重复注销是安全的）。
    pub fn unregister(&self, user_id: &UserId, connection: &Arc<Connection>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(list) = inner.by_user.get_mut(user_id.as_str()) {
            list.retain(|c| c.id != connection.id);
            if list.is_empty() {
                inner.by_user.remove(user_id.as_str());
            }
        }
    }

    /// 推给一批用户的全部连接。
    ///
    /// 发不出去的连接（对端已关闭）会被顺手清理掉，避免表里堆积死连接。
    pub fn send_to_users(&self, user_ids: &[UserId], payload: &Value) {
        let targets: Vec<Arc<Connection>> = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            user_ids
                .iter()
                .filter_map(|id| inner.by_user.get(id.as_str()))
                .flatten()
                .cloned()
                .collect()
        };

        let mut dead = Vec::new();
        for connection in &targets {
            if !connection.send(payload.clone()) {
                dead.push(connection.id);
            }
        }

        if !dead.is_empty() {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            for list in inner.by_user.values_mut() {
                list.retain(|c| !dead.contains(&c.id));
            }
            inner.by_user.retain(|_, list| !list.is_empty());
        }
    }

    /// 当前连接数。用于测试和诊断。
    pub fn connection_count(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.by_user.values().map(|list| list.len()).sum()
    }

    /// 某个用户当前有多少连接。
    pub fn count_for_user(&self, user_id: &UserId) -> usize {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner
            .by_user
            .get(user_id.as_str())
            .map(|list| list.len())
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn register_and_receive() {
        let registry = ConnectionRegistry::new();
        let user = UserId::new("u1");
        let (_conn, mut rx) = registry.register(&user);

        registry.send_to_users(
            std::slice::from_ref(&user),
            &serde_json::json!({"type": "x"}),
        );
        assert_eq!(rx.recv().await.unwrap()["type"], "x");
    }

    #[tokio::test]
    async fn multiple_connections_for_same_user_each_get_a_copy() {
        let registry = ConnectionRegistry::new();
        let user = UserId::new("u1");
        let (_a, mut rx_a) = registry.register(&user);
        let (_b, mut rx_b) = registry.register(&user);
        assert_eq!(registry.count_for_user(&user), 2);

        registry.send_to_users(std::slice::from_ref(&user), &serde_json::json!({"n": 1}));
        assert_eq!(rx_a.recv().await.unwrap()["n"], 1);
        assert_eq!(rx_b.recv().await.unwrap()["n"], 1);
    }

    #[tokio::test]
    async fn unregister_stops_delivery() {
        let registry = ConnectionRegistry::new();
        let user = UserId::new("u1");
        let (conn, mut rx) = registry.register(&user);
        registry.unregister(&user, &conn);
        assert_eq!(registry.count_for_user(&user), 0);

        registry.send_to_users(&[user], &serde_json::json!({"n": 1}));
        // 通道还活着，但没人往里发
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn double_unregister_is_safe() {
        let registry = ConnectionRegistry::new();
        let user = UserId::new("u1");
        let (conn, _rx) = registry.register(&user);
        registry.unregister(&user, &conn);
        registry.unregister(&user, &conn);
        assert_eq!(registry.connection_count(), 0);
    }

    #[tokio::test]
    async fn dead_connections_are_cleaned_up() {
        let registry = ConnectionRegistry::new();
        let user = UserId::new("u1");
        let (conn, rx) = registry.register(&user);
        drop(rx); // 模拟客户端断开

        registry.send_to_users(std::slice::from_ref(&user), &serde_json::json!({"n": 1}));

        // 死连接被清理了
        assert_eq!(registry.count_for_user(&user), 0);
        // 但 conn 本身还在（Arc 引用），只是不在表里了
        assert!(!conn.send(serde_json::json!({})));
    }

    #[tokio::test]
    async fn unknown_user_gets_nothing() {
        let registry = ConnectionRegistry::new();
        let (_conn, mut rx) = registry.register(&UserId::new("u1"));
        registry.send_to_users(&[UserId::new("nobody")], &serde_json::json!({"n": 1}));
        assert!(rx.try_recv().is_err());
    }
}
