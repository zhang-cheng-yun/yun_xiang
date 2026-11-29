//! 二进制入口。

use std::net::SocketAddr;

use chat_adapter_http::create_app;
use chat_common::Config;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env();

    // 日志级别从配置读。默认 INFO，可用 RUST_LOG 覆盖。
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(config.log_level.to_lowercase()));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let container = chatsrv::build(config.clone()).await?;
    let app = create_app(container.deps);

    // `CHAT_HOST="::"` 表示「IPv4 和 IPv6 都要」。
    if config.host == "::" {
        serve_dual_stack(app, config.port, &config.data_dir).await?;
    } else {
        let addr = parse_listen_addr(&config.host, config.port)?;
        let listener = tokio::net::TcpListener::bind(addr).await?;

        tracing::info!(
            "chatsrv {} 监听 http://{}，数据目录 {}",
            chat_adapter_http::VERSION,
            addr,
            config.data_dir.display()
        );

        axum::serve(listener, app).await?;
    }

    Ok(())
}

/// 同时提供 IPv4 和 IPv6 服务。
///
/// ## 为什么不能简单地「绑两个地址」
///
/// 不同操作系统对「绑定 `[::]`」的默认行为不一样：
///
/// | 系统 | `[::]` 的行为 | 绑 `0.0.0.0` 的结果 |
/// |---|---|---|
/// | Windows | 只接受 IPv6（`IPV6_V6ONLY=1`） | 成功，两个地址各管一种协议 |
/// | Linux | 同时接受 IPv4 和 IPv6（`IPV6_V6ONLY=0`） | **`AddrInUse` 失败** |
///
/// 这是操作系统默认值的差异，不是 bug。`IPV6_V6ONLY` 这个 socket 选项
/// 在 Linux 上默认是 0（关闭），在 Windows 上默认是 1（开启）。
///
/// ## 做法：绑定 `[::]`，再试绑 `0.0.0.0`，失败就跳过
///
/// ```text
/// 绑 [::]:8001   → 成功（两种系统都成功）
/// 绑 0.0.0.0:8001 → Windows 成功 / Linux 报 AddrInUse
/// ```text
///
/// 拿到 `AddrInUse` 就说明 `[::]` 已经是双栈了，不需要第二个 listener。
/// 这样一份代码在两种系统上都对，也不用 `#[cfg]` 写两套。
async fn serve_dual_stack(
    app: axum::Router,
    port: u16,
    data_dir: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let v6: SocketAddr = format!("[::]:{port}").parse()?;
    let listener6 = tokio::net::TcpListener::bind(v6).await?;

    let v4: SocketAddr = format!("0.0.0.0:{port}").parse()?;
    match tokio::net::TcpListener::bind(v4).await {
        Ok(listener4) => {
            tracing::info!(
                "chatsrv {} 监听 http://{} 和 http://{}（IPv6 + IPv4 分离），数据目录 {}",
                chat_adapter_http::VERSION,
                v6,
                v4,
                data_dir.display()
            );
            // 两个 listener 共用一个 Router。Router 内部是 Arc，不复制状态。
            tokio::try_join!(
                axum::serve(listener6, app.clone()),
                axum::serve(listener4, app),
            )?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            // Linux（和大多数 Unix）：[::] 已经是双栈，占了 IPv4 的端口。
            // 只跑一个 listener 就能同时服务两种协议。
            tracing::info!(
                "chatsrv {} 监听 http://{}（IPv6 双栈，同时接受 IPv4），数据目录 {}",
                chat_adapter_http::VERSION,
                v6,
                data_dir.display()
            );
            axum::serve(listener6, app).await?;
        }
        Err(e) => return Err(e.into()),
    }

    Ok(())
}

/// 把 `host:port` 拼成一个可解析的监听地址。
///
/// ## 为什么不能直接 `format!("{}:{}", host, port)`
///
/// IPv6 地址本身含冒号（比如 `::` 或 `2001:db8::1`），直接拼会变成
/// `:::8001`，`SocketAddr::from_str` 解析失败，报 `AddrParseError`。
///
/// 正确的写法是给 IPv6 地址加方括号：
///
/// ```text
/// ::           → [::]:8001
/// 0.0.0.0      → 0.0.0.0:8001
/// 2001:db8::1 → [2001:db8::1]:8001
/// ```text
///
/// 这和浏览器里输入 IPv6 网址的规则一样（`http://[::1]:8000/`）。
fn parse_listen_addr(host: &str, port: u16) -> Result<SocketAddr, Box<dyn std::error::Error>> {
    let text = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };

    Ok(text.parse::<SocketAddr>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv4_loopback() {
        let addr = parse_listen_addr("127.0.0.1", 8001).unwrap();
        assert_eq!(addr.to_string(), "127.0.0.1:8001");
    }

    #[test]
    fn ipv4_any() {
        let addr = parse_listen_addr("0.0.0.0", 8001).unwrap();
        assert_eq!(addr.to_string(), "0.0.0.0:8001");
    }

    #[test]
    fn ipv6_any() {
        // 曾经启动失败的场景：format!("{}:{}", "::", 8001) → ":::8001"
        let addr = parse_listen_addr("::", 8001).unwrap();
        assert_eq!(addr.to_string(), "[::]:8001");
    }

    #[test]
    fn ipv6_full() {
        let addr = parse_listen_addr("2409:xxxx:xxxx:xxxx:xxxx:xxxx:xxxx:xxxx", 8001).unwrap();
        assert_eq!(
            addr.to_string(),
            "[2409:xxxx:xxxx:xxxx:xxxx:xxxx:xxxx:xxxx]:8001"
        );
    }

    #[test]
    fn already_bracketed() {
        let addr = parse_listen_addr("[::1]", 8001).unwrap();
        assert_eq!(addr.to_string(), "[::1]:8001");
    }

    #[test]
    fn dual_stack_v6() {
        let v6: SocketAddr = format!("[::]:{}", 8001).parse().unwrap();
        assert_eq!(v6.to_string(), "[::]:8001");
    }

    #[test]
    fn dual_stack_v4() {
        let v4: SocketAddr = format!("0.0.0.0:{}", 8001).parse().unwrap();
        assert_eq!(v4.to_string(), "0.0.0.0:8001");
    }
}
