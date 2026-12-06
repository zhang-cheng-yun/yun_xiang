# 安全审计报告

本文记录一次完整的项目审计：**方法、发现、修复、未修的设计取舍**。

审计对象：后端 22,135 行 Rust（8 个 crate）+ Android 13,038 行 Kotlin。

> 这两个数字是**审计当时**的规模。2026-12-06 的简化（删死代码、合并重复）
> 之后是 21,719 行 Rust / 12,462 行 Kotlin，见
> [`simplification-review-2026-12-06.md`](simplification-review-2026-12-06.md)。
审计方式：**不是读代码猜测**，而是对运行中的服务实际发请求验证。

---

## 怎么审的

六个维度，每个维度都用脚本实测：

| 维度 | 问的问题 |
|---|---|
| 授权 | 用 A 的 token 能不能碰 B 的资源？ |
| 认证 | token 怎么生成、怎么存、注销后真的失效吗？ |
| 输入校验 | 超长/畸形输入会怎样？ |
| 并发 | 同时写会不会重复或丢数据？ |
| 资源耗尽 | 有没有限制上传大小、消息数量、请求频率？ |
| 数据泄露 | 错误信息会不会暴露内部细节？ |

**为什么不只读代码**：代码里 `can_read` 检查写得很清楚，但「A 能不能读到 B 的群」
只有实际发一次请求才知道。审计过程中就出现过两次「代码看起来没问题，
实际测试发现是测试脚本自己的 bug」——这也说明实测必要。

---

## 发现的问题

### 🔴 严重：文件名控制字符导致文件永久无法下载（已修复）

**现象**：上传一个文件名含 `\r\n` 的文件，上传成功（200），但**每次下载都 500**。

**原因**：上传时只做了 percent-decode，没有清洗文件名：

```rust
let filename = percent_decode_str(raw).decode_utf8_lossy().to_string();
```

下载时直接拼进 HTTP 头：

```rust
format!("inline; filename=\"{}\"", meta.filename)
```

`http::HeaderValue` 拒绝含 CR/LF/NUL 的值，构造失败 → 500。

**影响**：任何人可以上传一批这样的文件，让聊天记录里出现永远打不开的图片。
而且上传是成功的，用户不知道自己的文件坏了，等到别人点开才发现。

**修复**（两层）：

1. 上传时 `sanitize_filename()` 去掉控制字符、路径分隔符、引号、分号，
   折叠空白，截断到 200 字符
2. 下载时用 RFC 5987 编码 `filename*=UTF-8''...`，同时给 ASCII fallback

第二层让**老数据里已经存在的坏文件名也能下载**，不用改数据库。

**验证**：13 个单元测试 + 11 项端到端（8 种恶意文件名 + 3 个老数据）。

### 🟠 中：Android 允许备份带走 token（已修复）

`AndroidManifest.xml` 里 `android:allowBackup="true"`（默认值）。

DataStore 里存着明文 token，系统备份会把它一起带走。拿到备份文件的人
等于拿到了这个账号。

**修复**：`allowBackup="false"` + `fullBackupContent="false"`。

代价是换设备要重新登录一次——对聊天 App 来说很小。

### 🟡 低：群名长度限制与文档不一致（已修复）

代码 `TITLE_MAX = 64`，文档写「最长 50 个字符」。

**修复**：代码改成 50（64 字符的群名在手机上一行显示不全）。
改之前先清理了库里 4 个超长的测试群。

---

## 未修的：设计取舍

这些是**已知的、有意不做的**，不是遗漏。

### 1. 没有速率限制

| 场景 | 实测 |
|---|---|
| 登录爆破 | 连续 20 次错误密码全部返回 401，**没有锁定** |
| 消息刷屏 | 连续 50 条全部成功，**没有限制** |
| 注册刷号 | 连续 10 个账号全部成功，**没有限制** |

**为什么不修**：

- 部署在树莓派上，只有朋友用，不暴露给陌生人
- 密码爆破有 argon2 慢哈希扛（每次登录 ~240ms，20 次/秒）
- 加限流需要令牌桶 + 状态存储，代码复杂度不小
- 真正要防的是公网开放后——那是另一个阶段的事

**如果以后要加，最小方案**：

```
登录失败 5 次锁 1 分钟（按 handle + IP）
发消息每秒最多 5 条（按 user_id）
注册每小时最多 3 个（按 IP）
```

### 2. WebSocket 连接数没有上限

握手阶段一律返回 101（包括无 token），认证在第一条消息里做。
这是 WebSocket 的标准做法（握手时带不了 Authorization 头）。

**影响**：可以用大量空连接占服务器资源。

**为什么不修**：内网环境，连接数不会失控。要加的话用 `tokio::sync::Semaphore`。

### 3. 404 和 403 区分了「不存在」和「无权」

```
不存在的会话          → 404 conv.not_found
存在但无权（A 不在群）→ 403 conv.not_member
```

理论上攻击者可以枚举 ID 判断哪些会话存在。

**为什么风险低**：ID 是 ULID（26 字符，128 位随机），枚举不现实。
只有从别处拿到 ID 时才能确认其存在，那时信息价值也不大。

### 4. token 生成有两份实现

- `chat-domain/src/identity/tokens.rs`：`new_raw_token()` 用 `getrandom` 直接生成 32 字节
- `chat-store-sqlite/src/token_store.rs`：又实现了一份，用两个 ULID 拼接后 sha256

实际使用的是第二份。**两处都在，读者会困惑**。

安全性没问题（160 位随机，不可暴力），但应该合并成一份。
留着没改是因为改动跨两个 crate，收益不大。

### 5. Android 的 token 是明文存储

DataStore 是应用私有目录，其他 App 读不到，但 root 设备能拿到。

改成 `EncryptedSharedPreferences` 需要加 `androidx.security:security-crypto`
依赖。对当前场景来说不值得——真正的防线是 `allowBackup=false` 和
不 root 的手机。

---

## 验证通过的

这些维度实测没有问题。

### 授权：15/15 全过

用 A 的 token 去碰 B 的资源（B 的群里有 B、C、D，**不含 A**）：

```
读群消息历史        403 conv.not_member
读群详情（成员列表） 403 conv.not_member
读单条消息          403 conv.not_member
读消息交互状态       403 conv.not_member
读已读位置          403 conv.not_member
往群里发消息        403 conv.cannot_send
标记已读（写）       403 conv.not_member
自己加进群          403 conv.cannot_send
把别人踢出群        403 conv.cannot_kick
改群名             403 conv.cannot_rename
改别人的角色        403 conv.not_owner
解散群             403 conv.cannot_dissolve
读别人的偏好        403 pref.not_granted
读别人的单个偏好     403 pref.not_granted
给人类账号授权       403 pref.grant_target_not_agent
```

**验证 B 的群没有被破坏**：标题、解散状态、活跃成员数都没变。

> 注：第一次审计时报告了 3 个「越权」，查代码发现是我的测试脚本 bug
> ——建群失败后 fallback 找的群恰好 A 也在里面。

### 并发：seq 无重复无空洞

20 个并发请求同时发消息：

```
成功 20 个，失败 0 个
seq 范围 1~20，去重后 20 个
历史接口返回 20 条，seq 也是 1~20 无重复
```

说明 seq 生成是原子的（SQLite 的 `INSERT ... RETURNING` 在事务里）。

### 文件上传：类型伪造被拒

```
HTML 伪装成 image/png    → 400 file.unsupported_image
SVG（可含脚本）          → 400 file.unsupported_image
```

校验的是**文件头的 magic number**，不是 Content-Type 头。
响应还带 `X-Content-Type-Options: nosniff`。

### 错误信息：没有内部细节泄露

11 种畸形输入（路径穿越、SQL 注入尝试、NUL、超长 ID、类型错误），
结果：

```
全部 4xx，没有 500
details 里只有用户自己提供的 id
没有出现 sqlite / SELECT / /home/ / panicked / .rs: 之类的字样
```

**2026-12 复查补记**：上面的结论只覆盖「客户端输入畸形」这一条路径。
**存储层内部错误**当时是例外：`storage_error` 会把原始 SQLite 错误串放进
`details.cause`，里面带表名和列名（如
`UNIQUE constraint failed: conversations.direct_key`），而且状态码落到 400。
已修：原始错误只进日志、`storage.` 前缀映射成 500、不再回显 `cause`。

### 认证：token 实现规范

（见上文「token 是怎么生成的」）

---

## 富消息的安全面

富消息允许 AI 提交 HTML + CSS，是**这个项目里最大的攻击面**。防护分三层。

### 第一层：HTML 白名单

用 `ammonia` 做白名单过滤，只保留 41 个标签和 2 个通用属性。

```
允许的标签   div span p h1-h6 ul ol li table tr td section article
             header footer figure figcaption strong em code pre
             blockquote br hr + 10 个 pf-* 组件
通用属性     class, data-pf-id
专属属性     每个 pf-* 组件有自己的（见 api.md）
```

**被剥掉的**：

| 剥掉什么 | 为什么 |
|---|---|
| `<script>` / `<style>` | 能执行代码 / 注入任意 CSS |
| `<iframe>` / `<object>` / `<embed>` | 能加载外部页面 |
| `<img>` / `<svg>` / `<canvas>` | 能加载外部资源 / SVG 可带脚本 |
| `on*` 事件属性 | 直接是 XSS |
| `href` / `src` 属性 | 能发请求 |
| `style` 属性 | 能绕过 CSS 过滤（见下） |

**`style` 属性必须禁**——它里面可以写 `background: url(https://evil.com/x)`
绕过整个 CSS 过滤链路。

### 第二层：CSS 过滤

词法级拆分后逐条声明检查（不用现成的 CSS 库，因为它会重写值的原始文本）。

| 禁 | 原因 |
|---|---|
| 所有 `@` 规则（`@import` / `@media` / `@font-face` / `@keyframes`） | `@import` 能加载外部 CSS |
| `url()` 外部地址（只允许 `data:`） | 发请求，泄露 IP / UA / referrer |
| `position: fixed` / `sticky` | 盖住整个界面，做点击劫持 |
| `z-index > 10` | 盖住其他 UI |
| `behavior` / `-moz-binding` | 老 IE / Firefox 的脚本执行面 |
| `expression()` / `javascript:` | 同上 |
| `animation-iteration-count: infinite` | 持续耗电 |

**其余 CSS 全部放行**，包括 `grid`、`flex`、`transform`、`filter`、
`clip-path`、`mix-blend-mode`、渐变、伪元素。实测 17 项高级特性全部可用。

### 第三层：客户端 WebView 配置

```kotlin
javaScriptEnabled = true      平台组件需要 JS 才能响应点击
blockNetworkLoads = true      关键：脚本不能外发数据
allowFileAccess = false       不能读本地文件
allowContentAccess = false    不能读 ContentProvider
domStorageEnabled = false     不需要持久化
```

**`blockNetworkLoads = true` 是第二道防线**：即使 HTML/CSS 过滤被绕过，
脚本也发不出任何网络请求。

### 审计中发现并修复的问题

#### 🟡 低：`loadsImagesAutomatically = false` 让 `data:` 图片也不显示（已修复）

**现象**：`pf-image` 组件无论用什么地址都是破图。

**原因**：WebView 的 `loadsImagesAutomatically = false` 是个纯开关，
**连内联的 `data:` URI 也一起禁掉了**（跟网络无关）。

**影响**：`pf-image` 组件文档上写着能用，实际完全不可用。
属于功能缺陷，不是安全漏洞。

**修复**：改成 `true`。`blockNetworkLoads` 仍然是 `true`，所以
外部图片依然加载不了，只有 `data:` URI 能显示。

#### 🟡 低：`data:` URI 可以被滥用（未修，接受）

**风险**：AI 可以在 HTML/CSS 里塞任意大的 base64 图片。

**当前限制**：

```
rich_html_bytes  64 KB
rich_css_bytes   32 KB
```

**所以最多能塞约 70 KB 的 base64**（约 50 KB 的原始图片）。

**为什么接受**：上限已经限制了滥用规模，而且这些数据只在本地渲染，
不会发出去。

#### 🟢 信息：`/files/` 的图片加载不了（当前行为，不是 bug）

后端允许 `pf-image` 引用 `/files/{id}`，但客户端 `blockNetworkLoads = true`
挡住了请求。

**要支持需要**：放开网络 + 用 `shouldInterceptRequest` 做白名单
（只放行自己服务器的 `/files/`）。见 [`roadmap.md`](roadmap.md)。

---

```
生成：32 字节 CSPRNG（getrandom），base64url 编码
存储：sha256 哈希，不是明文
过期：human token 有 expires_at（默认 1 天，CHAT_TOKEN_TTL_SECONDS），
      agent token 永不过期（agent 没有登录能力，过期即永久失联）
注销：logout 后该 token 401 auth.token_invalid，其他 token 不受影响
多次登录：每次生成不同 token（都有效，互不影响）
```

---

## 数据清理

审计过程中建了不少测试数据，清理了：

- 10 个 `spam*` 账号（测注册频率限制时建的）
- 4 个超长群名的测试群

清理后：59 个账号 / 27 个会话 / 236 条消息 / 48 个文件。

**还有大量测试数据没清**（`helper1`~`helper10`、`quotafill1`~`quotafill10`、
`probex1`、`uuuu...`、`pw100` 等）。这是一次单独的清理任务。

---

## 结论

**一个严重漏洞已修复**（文件名 DoS），**两个中低危问题已修复**（备份、长度不一致）。

**授权和并发没有问题**——这两个是最容易出大问题的地方，实测全过。

**没有速率限制**是当前最大的缺口，但它是**明确的取舍**而不是疏漏：
内网小规模使用可以接受，公网开放前必须补上。

---

## 建议的后续动作

按优先级：

1. **上 HTTPS**：现在是明文 HTTP，token 在局域网里裸奔
   - 用 Caddy 或 nginx 反代 + Let's Encrypt
   - 改完把 Android 的 `usesCleartextTraffic` 关掉
2. **加限流**：至少在登录和注册上
3. **清理测试数据**：59 个账号里大部分是测试残留
4. **合并 token 生成的两份实现**
