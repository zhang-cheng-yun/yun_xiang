//! 客户端适配器：把平台的消息转成 AI 直接可用的形状。
//!
//! ## 为什么要有这一层
//!
//! 平台的服务器只传「足够表达」的数据：富消息给 HTML，图片给 URL。这是
//! 对的——服务器不知道客户端要拿去做什么，硬塞 base64 会把带宽和延迟都
//! 推高。
//!
//! 但对 agent 来说，「拿到 HTML 再自己剥标签」「拿到 URL 再自己下载编码」
//! 是重复劳动，而且每个 agent 写得都不一样。
//!
//! 所以中间加一层适配器，**跑在 agent 那台机器上**：
//!
//! ```text
//! 服务器 --原始 JSON--> 适配器 --AI 友好 JSON--> agent
//! ```
//!
//! 它做三件事：
//! 1. 富消息的 HTML 剥成纯文本（服务器也会给 `text`，这里兜底）
//! 2. 图片下载下来转成 base64 data URL
//! 3. 补上发送者的名字，省得 agent 再查一次
//!
//! agent 只需要读 `text` 和 `images`。
//!
//! ## 为什么放在客户端而不是服务器
//!
//! 服务器要同时服务浏览器和 agent。浏览器需要 HTML 和 URL（它自己会渲染、
//! 自己会加载图片）；agent 需要纯文本和 base64。两者的需求不同，服务器
//! 不该为其中一方定制。
//!
//! 放在客户端之后，服务器保持轻量，而适配器可以按 agent 的需要调整——
//! 换一个 agent 框架，改适配器就行，不用动服务器。

use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Map, Value};
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::client::ApiClient;

/// 连上实时流，把消息转成 AI 友好的 JSON 打到 stdout。
pub async fn run(server: &str, token: &str, conversation: Option<String>, inline_images: bool) {
    let mut bridge = Bridge::new(server, token, conversation, inline_images);
    bridge.run().await;
}

struct Bridge {
    server: String,
    token: String,
    conversation_id: Option<String>,
    inline_images: bool,
    client: ApiClient,
    /// 会话成员缓存：conversation_id → (user_id → user)
    members: BTreeMap<String, BTreeMap<String, Value>>,
    /// 每个会话看到的最后一条 seq。断线重连后用它补拉。
    last_seq: BTreeMap<String, i64>,
    user_id: String,
}

impl Bridge {
    fn new(server: &str, token: &str, conversation: Option<String>, inline_images: bool) -> Self {
        let trimmed = server.trim_end_matches('/').to_string();
        Self {
            client: ApiClient::new(&trimmed, Some(token.to_string())),
            server: trimmed,
            token: token.to_string(),
            conversation_id: conversation.filter(|c| !c.is_empty()),
            inline_images,
            members: BTreeMap::new(),
            last_seq: BTreeMap::new(),
            user_id: String::new(),
        }
    }

    fn ws_url(&self) -> String {
        let base = self
            .server
            .replace("https://", "wss://")
            .replace("http://", "ws://");
        format!("{base}/api/ws")
    }

    /// 打印一行 JSON。`flush` 是必须的——agent 是边读边处理的，缓冲会让它
    /// 以为没消息。
    fn emit(value: &Value) {
        println!("{value}");
        use std::io::Write;
        let _ = std::io::stdout().flush();
    }

    async fn run(&mut self) {
        let url = self.ws_url();
        let mut attempt: u32 = 0;

        loop {
            match tokio_tungstenite::connect_async(&url).await {
                Ok((mut ws, _)) => {
                    // 第一条消息必须是认证
                    let auth = json!({"type": "auth", "token": self.token});
                    if ws.send(WsMessage::Text(auth.to_string())).await.is_err() {
                        attempt += 1;
                        Self::backoff(attempt).await;
                        continue;
                    }

                    // 等 ready
                    let ready = match ws.next().await {
                        Some(Ok(WsMessage::Text(text))) => {
                            serde_json::from_str::<Value>(&text).ok()
                        }
                        _ => None,
                    };

                    let Some(ready) = ready else {
                        attempt += 1;
                        Self::backoff(attempt).await;
                        continue;
                    };

                    if ready.get("type").and_then(|v| v.as_str()) != Some("ready") {
                        Self::emit(&json!({"type": "error", "detail": ready}));
                        return;
                    }

                    self.user_id = ready
                        .get("user_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();

                    let reconnected = attempt > 0;
                    attempt = 0;

                    Self::emit(&json!({
                        "type": "ready",
                        "user_id": self.user_id,
                        "reconnected": reconnected,
                    }));

                    // 重连后补拉断线期间的消息
                    if reconnected {
                        self.catch_up().await;
                    }

                    // 主循环
                    while let Some(frame) = ws.next().await {
                        match frame {
                            Ok(WsMessage::Text(text)) => {
                                let Ok(event) = serde_json::from_str::<Value>(&text) else {
                                    continue;
                                };
                                match self.handle_event(&event).await {
                                    Ok(Some(converted)) => Self::emit(&converted),
                                    Ok(None) => {}
                                    Err(e) => Self::emit(&json!({
                                        "type": "error",
                                        "detail": e.to_string(),
                                    })),
                                }
                            }
                            Ok(WsMessage::Close(_)) | Err(_) => break,
                            _ => {}
                        }
                    }
                }
                Err(e) => {
                    // 连不上也走退避重试
                    Self::emit(&json!({
                        "type": "error",
                        "detail": format!("连接失败：{e}"),
                    }));
                }
            }

            attempt += 1;
            let delay = Self::backoff(attempt).await;
            Self::emit(&json!({"type": "disconnected", "retry_in": delay}));
        }
    }

    /// 指数退避：2, 4, 8, 15, 15, ... 秒。
    async fn backoff(attempt: u32) -> u64 {
        let delay = 2u64.pow(attempt.min(4)).min(15);
        tokio::time::sleep(Duration::from_secs(delay)).await;
        delay
    }

    /// 断线重连后，把缺的消息补上。
    ///
    /// 服务端不补发断线期间的事件（broadcast 会丢），所以必须自己用
    /// `after_seq` 拉增量。
    async fn catch_up(&mut self) {
        let Ok(conversations) = self
            .client
            .call(reqwest::Method::GET, "/api/conversations", None, None)
            .await
        else {
            return;
        };

        let Some(list) = conversations
            .get("conversations")
            .and_then(|v| v.as_array())
        else {
            return;
        };

        for summary in list {
            let Some(conversation_id) = summary
                .get("conversation")
                .and_then(|c| c.get("id"))
                .and_then(|v| v.as_str())
            else {
                continue;
            };

            if let Some(filter) = &self.conversation_id {
                if conversation_id != filter {
                    continue;
                }
            }

            let after = self.last_seq.get(conversation_id).copied().unwrap_or(0);
            let path = format!(
                "/api/conversations/{conversation_id}/messages?after_seq={after}&limit=100"
            );
            let Ok(history) = self
                .client
                .call(reqwest::Method::GET, &path, None, None)
                .await
            else {
                continue;
            };

            let Some(messages) = history.get("messages").and_then(|v| v.as_array()) else {
                continue;
            };

            for message in messages {
                let seq = message.get("seq").and_then(|v| v.as_i64()).unwrap_or(0);
                self.last_seq.insert(conversation_id.to_string(), seq);

                // 自己发的消息不推：agent 知道自己说了什么
                if message.get("sender_id").and_then(|v| v.as_str()) == Some(self.user_id.as_str())
                {
                    continue;
                }

                if let Ok(converted) = self.convert_message(message).await {
                    Self::emit(&converted);
                }
            }
        }
    }

    async fn handle_event(&mut self, event: &Value) -> Result<Option<Value>, String> {
        if event.get("type").and_then(|v| v.as_str()) != Some("message.created") {
            // 其他事件原样透传，agent 自己决定要不要处理
            return Ok(Some(event.clone()));
        }

        let Some(message) = event.get("message") else {
            return Ok(None);
        };

        let conversation_id = message
            .get("conversation_id")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        if let Some(filter) = &self.conversation_id {
            if conversation_id != filter {
                return Ok(None);
            }
        }

        let seq = message.get("seq").and_then(|v| v.as_i64()).unwrap_or(0);
        self.last_seq.insert(conversation_id.to_string(), seq);

        self.convert_message(message)
            .await
            .map(Some)
            .map_err(|e| e.to_string())
    }

    /// 会话成员，按 user_id 索引。第一次用到时查，之后缓存。
    async fn members_of(
        &mut self,
        conversation_id: &str,
    ) -> Result<&BTreeMap<String, Value>, ApiClientError> {
        if !self.members.contains_key(conversation_id) {
            let path = format!("/api/conversations/{conversation_id}");
            let detail = self
                .client
                .call(reqwest::Method::GET, &path, None, None)
                .await?;

            let mut map = BTreeMap::new();
            if let Some(list) = detail.get("members").and_then(|v| v.as_array()) {
                for item in list {
                    if let Some(user) = item.get("user") {
                        if let Some(id) = user.get("id").and_then(|v| v.as_str()) {
                            map.insert(id.to_string(), user.clone());
                        }
                    }
                }
            }
            self.members.insert(conversation_id.to_string(), map);
        }
        Ok(self.members.get(conversation_id).unwrap())
    }

    /// 把图片下载下来，转成 data URL。
    async fn inline_image(&self, message: &Value) -> Vec<Value> {
        if !self.inline_images {
            return Vec::new();
        }
        if message.get("kind").and_then(|v| v.as_str()) != Some("image") {
            return Vec::new();
        }

        // 服务器可能已经内联了（小图），直接用。
        //
        // 服务端目前这个字段永远是 null（`event_to_payload(event, None)`），
        // 但保留这条分支，将来启用时不用改这里。
        if let Some(inline) = message.get("image_inline").and_then(|v| v.as_str()) {
            // inline 是一个完整的 data URL，形如
            // `data:image/png;base64,iVBOR...`。
            //
            // 从它里面取 MIME，而不是写死 `"image"`。原来的代码写的是
            // `"content_type": "image"`，那不是合法的 MIME 类型——
            // 消费方按它构造 `data:image;base64,...` 会被拒。
            let content_type = inline
                .strip_prefix("data:")
                .and_then(|rest| rest.split(';').next())
                .filter(|t| t.starts_with("image/"))
                .unwrap_or("image/png");

            return vec![json!({
                "content_type": content_type,
                "data_url": inline,
                "source": "server",
            })];
        }

        let Some(url) = message.get("image_url").and_then(|v| v.as_str()) else {
            return Vec::new();
        };

        let Ok(bytes) = self.client.download(url).await else {
            return Vec::new();
        };

        // **按字节判断类型，不能按 URL 猜。**
        //
        // `/files/<id>` 没有扩展名，URL 里没有任何类型信息。原来的实现
        // 写死返回 `image/png`，注释里假设「猜错不影响 agent，因为 bytes
        // 是真的图片」——这个假设是错的。
        //
        // 实际踩到的（2026-11-29）：
        //
        // ```text
        // 用户发了一张 JPEG（字节开头 ff d8 ff e1）
        // 桥标成 data:image/png;base64,...
        // 消费方（ACP）报错：
        //   Invalid params: Declared image type does not match its bytes.
        // ```
        //
        // 图片数据本身是对的，但**声明的 MIME 和实际字节不符**，在进入
        // 模型之前就被挡掉了。所以类型必须从字节本身读。
        let content_type = sniff_image_type(&bytes);
        let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);

        vec![json!({
            "content_type": content_type,
            "size": bytes.len(),
            "data_url": format!("data:{content_type};base64,{encoded}"),
            "source": "bridge",
        })]
    }

    /// 转成 AI 友好的形状。
    ///
    /// 为什么叫 `convert_message` 而不是 `convert_message`：它需要 `&mut self`
    /// （第一次见到会话时要查并缓存成员表），而 clippy 约定 `to_*` 方法
    /// 取 `&self`。改名比加 `#[allow]` 更干净。
    async fn convert_message(&mut self, message: &Value) -> Result<Value, ApiClientError> {
        let conversation_id = message
            .get("conversation_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let sender_id = message
            .get("sender_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        // 先取完成员信息再做异步下载，避免同时借用 self
        let sender = self
            .members_of(&conversation_id)
            .await?
            .get(&sender_id)
            .cloned()
            .unwrap_or(Value::Null);

        let images = self.inline_image(message).await;

        let mut sender_map = Map::new();
        sender_map.insert("id".to_string(), Value::String(sender_id));
        for key in ["handle", "display_name", "kind"] {
            sender_map.insert(
                key.to_string(),
                sender.get(key).cloned().unwrap_or(Value::Null),
            );
        }

        let mut out = Map::new();
        out.insert("type".to_string(), Value::String("message".to_string()));
        out.insert(
            "conversation_id".to_string(),
            Value::String(conversation_id),
        );
        out.insert(
            "message_id".to_string(),
            message.get("id").cloned().unwrap_or(Value::Null),
        );
        out.insert(
            "seq".to_string(),
            message.get("seq").cloned().unwrap_or(Value::Null),
        );
        out.insert("sender".to_string(), Value::Object(sender_map));
        out.insert(
            "kind".to_string(),
            message.get("kind").cloned().unwrap_or(Value::Null),
        );
        // 纯文本：富消息在这里已经是剥好的文本，图片是 "[图片]"
        out.insert(
            "text".to_string(),
            message
                .get("text")
                .cloned()
                .unwrap_or_else(|| Value::String(String::new())),
        );
        out.insert("images".to_string(), Value::Array(images));
        out.insert(
            "state".to_string(),
            message.get("state").cloned().unwrap_or(Value::Null),
        );
        out.insert(
            "created_at".to_string(),
            message.get("created_at").cloned().unwrap_or(Value::Null),
        );

        Ok(Value::Object(out))
    }
}

type ApiClientError = crate::client::CliError;

/// 从图片字节判断 MIME 类型。
///
/// ## 为什么必须看字节
///
/// `/files/<id>` 这个 URL 没有扩展名，URL 里没有任何类型信息。而服务端
/// 允许四种格式（png / jpeg / gif / webp），光看 URL 分不出来。
///
/// ## 为什么不能用「默认 png」蒙混
///
/// 原来的实现写死返回 `image/png`，注释里说「服务端下载时校验过魔数，
/// 所以这里猜错也不影响 agent——它拿到的 bytes 是真的图片」。
///
/// 这个推理少了最后一环：**消费方也会校验**。ACP（以及大多数 LLM 的
/// 图片输入接口）会检查「声明的 MIME 是否匹配字节内容」，不匹配就拒绝，
/// 图片根本进不了模型。
///
/// 实际故障（2026-11-29）：
///
/// ```text
/// 用户发了一张 JPEG → 桥标成 image/png → 消费方拒绝
/// Invalid params: Declared image type does not match its bytes.
/// ```
///
/// 所以这里读魔数。四种格式的魔数：
///
/// ```text
/// PNG   89 50 4E 47 0D 0A 1A 0A
/// JPEG  FF D8 FF
/// GIF   "GIF87a" 或 "GIF89a"
/// WebP  "RIFF" ....(4 字节长度).... "WEBP"
/// ```
///
/// ## 认不出来时返回什么
///
/// 返回 `application/octet-stream`，**不猜一个图片类型**。
///
/// 猜错的后果是「消费方说声明不符，拒绝」；明确说「我不知道」的后果是
/// 「消费方知道这不是图片，可以自己决定怎么办」。后者至少有信息量。
///
/// 顺便：认不出来通常意味着服务端文件损坏，或者 `download` 拿到了一个
/// 错误页（比如反向代理返回的 404 HTML）。返回 octet-stream 能让这个
/// 问题浮出来，而不是伪装成一张坏图片。
fn sniff_image_type(bytes: &[u8]) -> &'static str {
    const PNG_MAGIC: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

    if bytes.starts_with(PNG_MAGIC) {
        return "image/png";
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "image/jpeg";
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return "image/gif";
    }
    // WebP 的魔数是 RIFF + 4 字节长度 + WEBP
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return "image/webp";
    }
    "application/octet-stream"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ws_url_converts_schemes() {
        let b = Bridge::new("http://127.0.0.1:8000/", "t", None, true);
        assert_eq!(b.ws_url(), "ws://127.0.0.1:8000/api/ws");

        let b = Bridge::new("https://example.com", "t", None, true);
        assert_eq!(b.ws_url(), "wss://example.com/api/ws");
    }

    #[test]
    fn conversation_filter_is_optional() {
        let b = Bridge::new("http://x", "t", Some(String::new()), true);
        assert!(b.conversation_id.is_none(), "空字符串等于不过滤");

        let b = Bridge::new("http://x", "t", Some("c1".to_string()), true);
        assert_eq!(b.conversation_id.as_deref(), Some("c1"));
    }

    #[test]
    fn backoff_caps_at_15() {
        // 只验证计算，不真的睡
        for attempt in [1u32, 2, 3, 4, 5, 10] {
            let delay = 2u64.pow(attempt.min(4)).min(15);
            assert!(delay <= 15, "attempt={attempt} delay={delay}");
        }
    }

    /// 四种允许的图片格式都要认出来。
    ///
    /// 这个测试是回归测试：原来 `infer_content_type` 不管输入是什么都返回
    /// `image/png`，导致 JPEG 被标错类型、消费方拒收。
    #[test]
    fn sniffs_four_image_types() {
        assert_eq!(
            sniff_image_type(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0]),
            "image/png",
            "PNG 魔数是 89 50 4E 47 0D 0A 1A 0A"
        );

        // ff d8 ff e1 是 JPEG 的 APP1 段开头（带 EXIF 的照片常见）
        assert_eq!(
            sniff_image_type(&[0xFF, 0xD8, 0xFF, 0xE1, 0, 0]),
            "image/jpeg",
            "JPEG 魔数是 FF D8 FF（后面那个字节随段类型变）"
        );
        assert_eq!(
            sniff_image_type(&[0xFF, 0xD8, 0xFF, 0xE0]),
            "image/jpeg",
            "JFIF 的 JPEG 用 FF D8 FF E0"
        );

        assert_eq!(sniff_image_type(b"GIF89a......"), "image/gif");
        assert_eq!(sniff_image_type(b"GIF87a......"), "image/gif");

        // WebP: RIFF + 4 字节长度 + WEBP
        let mut webp = Vec::from(b"RIFF".as_slice());
        webp.extend_from_slice(&[0x20, 0x00, 0x00, 0x00]); // 长度
        webp.extend_from_slice(b"WEBPVP8 ");
        assert_eq!(sniff_image_type(&webp), "image/webp");
    }

    /// 认不出来的字节返回 octet-stream，**不猜一个图片类型**。
    ///
    /// 猜错会让消费方因为「声明和字节不符」拒收，比明确说「不知道」更糟。
    #[test]
    fn unknown_bytes_are_not_guessed_as_image() {
        assert_eq!(
            sniff_image_type(b"<html>404 not found</html>"),
            "application/octet-stream",
            "拿到错误页时不能伪装成图片"
        );
        assert_eq!(sniff_image_type(b""), "application/octet-stream");
        // RIFF 但不是 WEBP（比如 AVI 视频）
        assert_eq!(
            sniff_image_type(b"RIFF\x20\x00\x00\x00AVI LIST"),
            "application/octet-stream",
            "RIFF 开头不一定是 WebP"
        );
    }
}
