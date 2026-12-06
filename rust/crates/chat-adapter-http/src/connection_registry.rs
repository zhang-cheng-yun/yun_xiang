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

/// 单个连接的事件队列深度。
///
/// 客户端正常读取时队列几乎是空的。这个上限是给「连上但不读」的连接准备的：
/// 攒满就说明它已经跟不上（或者故意不读），直接判定为死连接断开，
/// 而不是让它把服务端内存吃光。
const QUEUE_DEPTH: usize = 256;

/// 一个用户最多同时开多少条连接。
///
/// 手机 + 网页 + CLI 适配器，8 条绰绰有余。限一下是为了防止「注册一个账号
/// 就开几千条连接」这种廉价占资源的方式。
const MAX_CONNECTIONS_PER_USER: usize = 8;

/// 一个连接的发件端。
///
/// 用 `mpsc` 而不是直接持有 WebSocket：HTTP handler 和事件推送任务不在
/// 同一个任务里，它们之间只能通过 channel 通信。
pub struct Connection {
    id: u64,
    sender: mpsc::Sender<Value>,
}

impl Connection {
    pub fn id(&self) -> u64 {
        self.id
    }

    /// 发一条消息。
    ///
    /// 返回 `false` 表示这条连接已经不可用：对端关了，或者队列攒满（说明
    /// 客户端读得太慢）。调用方应该把它从表里清掉——接收端随后会看到
    /// channel 关闭，WebSocket 任务随之退出。
    pub fn send(&self, payload: Value) -> bool {
        match self.sender.try_send(payload) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => false,
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        }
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
    ///
    /// 这个用户已经有 [`MAX_CONNECTIONS_PER_USER`] 条连接时返回 `None`，
    /// 由调用方拒绝新连接（返回错误并关闭 WebSocket）。
    pub fn register(
        &self,
        user_id: &UserId,
    ) -> Option<(Arc<Connection>, mpsc::Receiver<Value>)> {
        let (sender, receiver) = mpsc::channel(QUEUE_DEPTH);
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());

        // 先算 id 再借 `by_user`：两个都是 `inner` 的可变借用，不能同时活着。
        inner.next_id += 1;
        let id = inner.next_id;

        let list = inner
            .by_user
            .entry(user_id.as_str().to_string())
            .or_default();
        if list.len() >= MAX_CONNECTIONS_PER_USER {
            return None;
        }

        let connection = Arc::new(Connection { id, sender });
        list.push(connection.clone());
        Some((connection, receiver))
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
        let (_conn, mut rx) = registry.register(&user).expect("注册成功");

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
        let (_a, mut rx_a) = registry.register(&user).expect("注册成功");
        let (_b, mut rx_b) = registry.register(&user).expect("注册成功");
        assert_eq!(registry.count_for_user(&user), 2);

        registry.send_to_users(std::slice::from_ref(&user), &serde_json::json!({"n": 1}));
        assert_eq!(rx_a.recv().await.unwrap()["n"], 1);
        assert_eq!(rx_b.recv().await.unwrap()["n"], 1);
    }

    #[tokio::test]
    async fn unregister_stops_delivery() {
        let registry = ConnectionRegistry::new();
        let user = UserId::new("u1");
        let (conn, mut rx) = registry.register(&user).expect("注册成功");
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
        let (conn, _rx) = registry.register(&user).expect("注册成功");
        registry.unregister(&user, &conn);
        registry.unregister(&user, &conn);
        assert_eq!(registry.connection_count(), 0);
    }

    #[tokio::test]
    async fn dead_connections_are_cleaned_up() {
        let registry = ConnectionRegistry::new();
        let user = UserId::new("u1");
        let (conn, rx) = registry.register(&user).expect("注册成功");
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
        let (_conn, mut rx) = registry
            .register(&UserId::new("u1"))
            .expect("注册成功");
        registry.send_to_users(&[UserId::new("nobody")], &serde_json::json!({"n": 1}));
        assert!(rx.try_recv().is_err());
    }

    /// 连上但不读的客户端：队列攒满就断开，而不是无限缓冲。
    #[tokio::test]
    async fn slow_connection_is_dropped_instead_of_buffering_forever() {
        let registry = ConnectionRegistry::new();
        let user = UserId::new("u1");
        // 故意不读 `_rx`
        let (_conn, _rx) = registry.register(&user).expect("注册成功");

        for _ in 0..=QUEUE_DEPTH {
            registry.send_to_users(std::slice::from_ref(&user), &serde_json::json!({"n": 1}));
        }

        assert_eq!(
            registry.count_for_user(&user),
            0,
            "队列满之后应该被清出注册表"
        );
    }

    /// 单用户连接数有上限，超过就拒绝。
    #[tokio::test]
    async fn connection_count_per_user_is_capped() {
        let registry = ConnectionRegistry::new();
        let user = UserId::new("u1");

        for _ in 0..MAX_CONNECTIONS_PER_USER {
            assert!(registry.register(&user).is_some());
        }
        assert!(registry.register(&user).is_none());
        assert_eq!(registry.count_for_user(&user), MAX_CONNECTIONS_PER_USER);
    }
}
