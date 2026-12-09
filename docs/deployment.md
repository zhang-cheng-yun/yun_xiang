# 部署与 HTTPS

本文记录部署现状、HTTPS 的进展和**待做的方案**。

> **本文用占位符代替真实地址和用户名**（`chat.example.com`、`192.168.1.x`、
> `2409:xxxx::1`、`pi`）。实际部署时换成你自己的。这样写是因为这份文件
> 会跟仓库一起公开。

---

## 当前部署

| 项 | 值 |
|---|---|
| 机器 | 树莓派（Raspberry Pi 5，Debian 13 trixie，aarch64） |
| 服务 | `chatsrv`（systemd 托管） |
| 端口 | 8001（双栈监听） |
| 数据 | `~/chat/data/chat.db`（SQLite） |
| IPv4 | `192.168.1.10`（eth0）/ `192.168.1.11`（wlan0） |
| IPv6 | `2409:xxxx:xxxx:xxxx:xxxx:xxxx:xxxx:xxxx` |
| 域名 | `chat.example.com`（AAAA → 树莓派） |

**访问方式**：

```
http://chat.example.com:8001     ← 推荐（IPv6 域名）
http://192.168.1.11:8001         ← 局域网
https://chat.example.com         ← 见下文，未完成
```

### 环境变量（全清单）

进程启动时读，都在 `rust/crates/chat-common/src/config.rs` 里。

| 变量 | 默认 | 说明 |
|---|---|---|
| `CHAT_HOST` | `127.0.0.1` | 监听地址。**要双栈必须显式设 `::`**——默认只监听回环 IPv4 |
| `CHAT_PORT` | `8000` | 端口 |
| `CHAT_DATA_DIR` | `./data` | 数据目录（SQLite 和上传的临时文件都在这里） |
| `CHAT_DATABASE_URL` | `sqlite://{data_dir}/chat.db` | 也可以直接给完整 URL |
| `CHAT_LOG_LEVEL` | `INFO` | `RUST_LOG` 优先级更高 |
| `CHAT_WEB_DIR` | 自动探测 | 静态前端目录。留空也可以，服务端就只提供 API |
| `CHAT_TOKEN_TTL_SECONDS` | `86400`（1 天） | 人类 token 有效期 |
| `CHAT_ALLOW_OPEN_REGISTRATION` | `true` | 关闭后只有空库或管理员（`X-Admin-Token`）能注册 |
| `CHAT_LIMIT_TEXT_BYTES` | 见代码 | 单条文本上限 |
| `CHAT_LIMIT_RICH_HTML_BYTES` | 64 KB | 富消息 HTML 上限 |
| `CHAT_LIMIT_RICH_CSS_BYTES` | 32 KB | 富消息 CSS 上限 |
| `CHAT_LIMIT_ATTACHMENT_BYTES` | 50 MB | 附件上限（也决定全局请求体上限） |
| `CHAT_LIMIT_SEGMENTS_MAX` | 见代码 | 分段条数上限 |
| `CHAT_LIMIT_SEGMENT_CHARS_MAX` | 见代码 | 单段字符上限 |
| `CHAT_LIMIT_AGENTS_PER_USER` | 见代码 | 每个用户能建多少 agent |

> 2026-12 删掉了两个「设了也不生效」的变量：`CHAT_AGENT_TOKEN_TTL_SECONDS`
> （agent token 永远不过期）和 `CHAT_LIMIT_INLINE_IMAGE_BYTES`
> （`image_inline` 恒为 null）。它们已经不在 `config.rs` 里，设了也没用。

### systemd 单元（示例）

```ini
[Unit]
Description=chat-platform chatsrv
After=network-online.target

[Service]
Type=simple
User=pi
WorkingDirectory=/home/pi/chat
# 双栈监听 + 8001 端口；数据放在 ~/chat/data
Environment=CHAT_HOST=::
Environment=CHAT_PORT=8001
Environment=CHAT_DATA_DIR=/home/pi/chat/data
Environment=CHAT_LOG_LEVEL=INFO
ExecStart=/home/pi/chat/chatsrv
Restart=on-failure
RestartSec=3

[Install]
WantedBy=multi-user.target
```

改完 `systemctl daemon-reload && systemctl restart chatsrv`。

---

## HTTPS：已完成的部分

**Caddy 已装好并配置**（`/etc/caddy/Caddyfile`）：

```
chat.example.com {
	reverse_proxy 127.0.0.1:8001
	log { output file /var/log/caddy/chat.log; format json }
	header {
		X-Content-Type-Options nosniff
		X-Frame-Options DENY
		Referrer-Policy no-referrer
		Strict-Transport-Security "max-age=31536000"
		-Server
	}
}
```

- Caddy 2.6.2（Debian 仓库）
- 监听 80 / 443 / HTTP/3（UDP 443）
- nftables 已放行 `tcp dport { 80, 443 }`
- 自动 HTTP → HTTPS 重定向已生效（返回 308）

**唯一卡住的地方**：证书签不下来。

---

## 为什么签不下来

Let's Encrypt 报错：

```
Fetching http://chat.example.com/.well-known/acme-challenge/...:
Timeout during connect (likely firewall problem)
```

**根因**：运营商封禁入站的 80 / 443 端口。

**证据**：

1. 从树莓派同一局域网（Windows，IPv6 `2409:xxxx:...`，
   和树莓派**同一个 /64**）测 80 / 443 都能连上——但那是**内网直连**，
   不经过运营商。
2. Let's Encrypt 从公网访问同一个地址 → 超时。
3. 而 8001 端口从公网可达（手机 5G 能连），说明 IPv6 入站不是全封，
   只是运营商针对 80 / 443 做了拦截（国内运营商的标准做法，防止私服）。

**结论**：HTTP-01 验证这条路走不通。HTTP-01 必须让 Let's Encrypt 从公网
访问 80 端口，而这个端口被运营商挡住了。

---

## 三个可选方案（待做）

### 方案 A：DNS-01 验证（推荐）

**原理**：不验证 80 端口，而是在 DNS 里加一条 TXT 记录
（`_acme-challenge.chat.example.com`）证明「这个域名是你的」。
Let's Encrypt 查 DNS 看到这条记录就签发证书。

**需要**：

1. 阿里云 AccessKey（RAM 用户，权限 `AliyunDNSFullAccess`）
2. 装 `acme.sh`（支持阿里云 DNS 的 API）
3. 用 DNS-01 申请证书
4. Caddy 配置里改用申请到的证书文件
5. 配自动续期（acme.sh 自带 cron）

**优点**：不用开放 80 / 443，域名不用迁移，最终地址是标准的
`https://chat.example.com`（不带端口号）。

**缺点**：要配 AccessKey，多一个组件（acme.sh）。

**为什么推荐**：地址最干净，不依赖第三方，续期自动化。

### 方案 B：换端口（8443）

**做法**：Caddy 的站点地址写成 `chat.example.com:8443`，
Let's Encrypt 会改用 8443 做 HTTP-01 验证（因为不是标准的 443）。

**优点**：10 分钟能跑通，不用 AccessKey。

**缺点**：地址变成 `https://chat.example.com:8443`，端口号要写进
App 的服务器配置里。

**适合**：想快速验证 HTTPS 整条链路是否正常（Caddy + 证书 +
WebSocket 反代）。验证完再切方案 A。

### 方案 C：Cloudflare Tunnel

**做法**：把 `example.com` 的 NS 改成 Cloudflare，用 `cloudflared`
建立出站隧道，Cloudflare 从公网访问隧道再转发给树莓派。

**优点**：不用开放任何端口，顺带有 CDN 和抗 DDoS。

**缺点**：域名迁移要改 NS 记录（生效几小时），流量过 Cloudflare。

---

## 做 HTTPS 时还需要改的地方

**Android 端**（`AndroidManifest.xml`）：

```xml
android:usesCleartextTraffic="true"   ← 现在必须是 true（后端是 HTTP）
```

**上 HTTPS 后要改成**：删掉这一行（或者改成 false）。

否则 App 仍然允许明文连接，HTTPS 的保护就打了折扣。

**App 的服务器地址也要改**：从 `http://chat.example.com:8001`
改成 `https://chat.example.com`。

---

## 顺带记录：Caddy 的 WebSocket

Caddy 的 `reverse_proxy` **自动处理 WebSocket 升级**，不需要额外配置。

`/api/ws` 会正常工作。这一点在方案验证时要测。

---

## 现状总结

```
Caddy        已装、已配、已启动
80 / 443     已放行（nftables）
HTTP 重定向   已生效（308）
证书          没有（Let's Encrypt 被运营商挡在 80 端口外）
访问方式      仍是 http://chat.example.com:8001
```

**等以后有时间做方案 A。** 在那之前，服务继续用 HTTP 8001 端口。
