//! HTTP 客户端。
//!
//! 所有命令共用它，保证错误输出格式和退出码一致——这是 Python 版
//! `_call` 的对应物。

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{Map, Value};

use crate::output::{exit_code_for, EXIT_GENERIC};

/// 命令失败。
///
/// 带上 `exit_code` 而不是让调用方自己算：退出码的规则只在
/// `output::exit_code_for` 里定义一次。
#[derive(Debug)]
pub struct CliError {
    pub exit_code: i32,
    pub payload: Map<String, Value>,
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // 优先显示 message，其次 error，最后退回 code
        let message = self
            .payload
            .get("message")
            .or_else(|| self.payload.get("error"))
            .or_else(|| self.payload.get("code"))
            .and_then(|v| v.as_str())
            .unwrap_or("未知错误");
        write!(f, "{message}")
    }
}

impl std::error::Error for CliError {}

impl CliError {
    /// 网络层失败（连不上、超时）。这类错误没有服务端的 `code`。
    pub fn network(message: impl Into<String>, detail: impl Into<String>) -> Self {
        let mut payload = Map::new();
        payload.insert("code".to_string(), Value::from("http.request_failed"));
        payload.insert("error".to_string(), Value::from(message.into()));
        payload.insert("detail".to_string(), Value::from(detail.into()));
        Self {
            exit_code: EXIT_GENERIC,
            payload,
        }
    }

    /// 服务端返回了 4xx/5xx。按 `code` 决定退出码。
    pub fn from_payload(payload: Map<String, Value>) -> Self {
        let code = payload
            .get("code")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        Self {
            exit_code: exit_code_for(&code),
            payload,
        }
    }

    /// 响应不是 JSON（比如反向代理返回的 HTML 错误页）。
    pub fn bad_response(status: u16, text: impl Into<String>) -> Self {
        let mut payload = Map::new();
        payload.insert("code".to_string(), Value::from("http.bad_response"));
        payload.insert("status".to_string(), Value::from(status));
        payload.insert("message".to_string(), Value::from(text.into()));
        Self {
            exit_code: EXIT_GENERIC,
            payload,
        }
    }
}

/// 一个配置好的 HTTP 客户端。
#[derive(Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    pub server: String,
    pub token: Option<String>,
}

impl ApiClient {
    pub fn new(server: &str, token: Option<String>) -> Self {
        // **禁用代理**。
        //
        // reqwest 默认读 `HTTP_PROXY` / `ALL_PROXY` 等环境变量。如果开发机
        // 上设了代理，连 `127.0.0.1` 的请求也会被发给代理，结果是 502 或
        // 连接失败——而且报错完全看不出原因（Python 版的 CLI 就踩过这个）。
        //
        // 对「连本机或局域网服务」的工具来说，走代理永远是错的。
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            http,
            server: server.trim_end_matches('/').to_string(),
            token,
        }
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") {
            path.to_string()
        } else if path.starts_with('/') {
            format!("{}{}", self.server, path)
        } else {
            format!("{}/{}", self.server, path)
        }
    }

    fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        token: Option<&str>,
    ) -> reqwest::RequestBuilder {
        let mut builder = self.http.request(method, self.url(path));
        let token = token.or(self.token.as_deref());
        if let Some(token) = token.filter(|t| !t.is_empty()) {
            builder = builder.bearer_auth(token);
        }
        builder
    }

    /// 发一次 JSON 请求。
    pub async fn call(
        &self,
        method: reqwest::Method,
        path: &str,
        token: Option<&str>,
        body: Option<&Value>,
    ) -> Result<Value, CliError> {
        let mut builder = self.request(method, path, token);
        if let Some(body) = body {
            builder = builder.json(body);
        }

        let response = builder.send().await.map_err(|e| {
            CliError::network(
                format!("连不上 {}", self.server),
                format!("{e}（检查服务器是否在跑，地址是否正确）"),
            )
        })?;

        decode(response).await
    }

    /// 上传原始字节。
    ///
    /// 不走通用 `call`，因为上传要的是「请求体就是文件内容」，不是 JSON。
    /// `X-Filename` 需要 percent-encoding：HTTP 头只能放 ASCII，中文文件名
    /// 直接塞进去会被拒。
    pub async fn upload(
        &self,
        path: &str,
        data: Vec<u8>,
        content_type: &str,
        filename: &str,
        token: Option<&str>,
    ) -> Result<Value, CliError> {
        let encoded: String = utf8_percent_encode(filename, NON_ALPHANUMERIC).collect();
        let builder = self
            .request(reqwest::Method::POST, path, token)
            .header("Content-Type", content_type)
            .header("X-Filename", encoded)
            .body(data);

        let response = builder
            .send()
            .await
            .map_err(|e| CliError::network(format!("连不上 {}", self.server), format!("{e}")))?;

        decode(response).await
    }

    /// 下载原始字节（`chat file download` 这类命令用）。
    pub async fn download(&self, path: &str) -> Result<Vec<u8>, CliError> {
        let response = self
            .request(reqwest::Method::GET, path, None)
            .send()
            .await
            .map_err(|e| CliError::network("下载失败", format!("{e}")))?;

        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(CliError::bad_response(status.as_u16(), text));
        }

        response
            .bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| CliError::network("读取响应失败", format!("{e}")))
    }
}

/// 解析响应：4xx/5xx 转成 `CliError`，2xx 返回 JSON。
async fn decode(response: reqwest::Response) -> Result<Value, CliError> {
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| CliError::network("读取响应失败", format!("{e}")))?;

    let parsed: Result<Value, _> = serde_json::from_str(&text);

    if !status.is_success() {
        return Err(match parsed {
            Ok(Value::Object(map)) => CliError::from_payload(map),
            Ok(other) => {
                let mut map = Map::new();
                map.insert("code".to_string(), Value::from("http.bad_response"));
                map.insert("value".to_string(), other);
                CliError::from_payload(map)
            }
            Err(_) => CliError::bad_response(status.as_u16(), text),
        });
    }

    match parsed {
        Ok(value) => Ok(value),
        Err(_) => Err(CliError::bad_response(status.as_u16(), text)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_join_handles_slashes() {
        let client = ApiClient::new("http://127.0.0.1:8000/", None);
        assert_eq!(client.url("/api/me"), "http://127.0.0.1:8000/api/me");
        assert_eq!(client.url("api/me"), "http://127.0.0.1:8000/api/me");
        assert_eq!(
            client.url("https://other/x"),
            "https://other/x",
            "绝对地址原样返回"
        );
    }

    #[test]
    fn network_error_has_code_and_exit_1() {
        let e = CliError::network("连不上", "拒绝连接");
        assert_eq!(e.exit_code, EXIT_GENERIC);
        assert_eq!(e.payload["code"], "http.request_failed");
    }

    #[test]
    fn service_error_uses_code_for_exit() {
        let mut map = Map::new();
        map.insert("code".to_string(), Value::from("auth.token_invalid"));
        let e = CliError::from_payload(map);
        assert_eq!(e.exit_code, crate::output::EXIT_AUTH);
    }

    #[test]
    fn bad_response_is_generic() {
        let e = CliError::bad_response(502, "<html>bad gateway</html>");
        assert_eq!(e.exit_code, EXIT_GENERIC);
        assert_eq!(e.payload["code"], "http.bad_response");
        assert_eq!(e.payload["status"], 502);
    }

    #[test]
    fn filename_is_percent_encoded() {
        let encoded: String = utf8_percent_encode("截图.png", NON_ALPHANUMERIC).collect();
        // 全部非字母数字都被编码，包括点
        assert!(!encoded.contains('截'));
        assert!(encoded.starts_with("%E6%88%AA"));
    }
}
