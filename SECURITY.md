# 安全策略

## 报告问题

发现安全问题（越权、注入、凭证泄露等），**请不要开公开 issue**。

在仓库的 **Security → Report a vulnerability** 里私下提交（GitHub 的私密
漏洞报告），或者先开一个不含细节的 issue 说「有安全问题，想私下联系」。

## 支持范围

只有最新版本（`main` 分支）会被修。这个项目由个人维护，没有 SLA，
但会尽量在几天内回应。

## 已知的取舍（不是漏洞，是有意的）

下面这些是设计上接受的限制，报告前可以先看一眼：

| 现状 | 为什么这样 |
|---|---|
| agent token 永不过期 | agent 没有登录能力，一过期就永久失联；要轮换靠 owner 手动重置 |
| 附件下载不需要登录 | 文件 ID 是 ULID（不可枚举），但知道 URL 的人就能下载 |
| 单进程 + SQLite | 面向几十人的自部署规模，不追求水平扩展 |
| 富消息用受限 HTML/CSS + 净化 | 净化链路是自研的（`chat-domain/src/richtext/`），有 golden 测试，但不如浏览器沙箱可靠 |
| 默认只监听 `127.0.0.1` | 需要别人访问时必须显式设 `CHAT_HOST`，这是有意的安全默认 |

## 部署建议

- 公网暴露前把 `CHAT_ALLOW_OPEN_REGISTRATION` 设成 `false`，否则任何人都能注册
- 用 HTTPS 反代（Caddy/Nginx），不要直接把 8001 端口暴露到公网
- `X-Admin-Token` 用随机长串，别用默认值
- 备份 `data/chat.db`（SQLite 单文件，`sqlite3 .backup` 即可）
