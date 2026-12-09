# 扩展待办清单

本文记录**讨论过但暂未实现**的所有想法。

每项包含：是什么、为什么没做、怎么做、成本估算、优先级。

**优先级说明**：
- 🔴 高：影响核心体验或有安全风险
- 🟡 中：有明显收益，但不紧急
- 🟢 低：锦上添花

---

## 一、富消息

### 1.1 ✅ WebView 池化（`onReset`）—— **已完成**

**是什么**

`AndroidView` 默认**不复用** View。滑出屏幕的 WebView 被销毁，滑回来重新创建（约 50-100ms）。快速滑动会看到白屏。

加 `onReset` 参数可以让 `LazyColumn` 复用 WebView 实例。

**实现记录**

改动 `RichMessageView.kt`：

```
factory  → 只做和消息无关的初始化（configureForRichContent）
onReset  → 清理（stopLoading + about:blank + scrollTo(0,0) + tag=null），不 destroy
update   → 重绑 client + 内容变了才加载
```

**踩到的坑**（都在代码注释里写明了）：

1. **回调必须每次重绑**。`factory` 里绑的 `webChromeClient` 会捕获创建时的
   `onAction`，复用后会点到上一条消息的 handler 上。所以 client 全部移到
   `update` 里创建。
2. **`onRelease` 不能 destroy**，否则池化失效。
3. **tag 用「消息 id + HTML 哈希」**，只用其中任何一个都会漏加载。
4. **`onReset` 里要 `scrollTo(0,0)`**，否则表格的横向滚动位置会残留。

**实测效果**

30 条富消息，快速上下滑动 10 次：

```
回收进池: 14 次
加载内容: 15 次
→ 15 次加载里只有 1 次是首次创建

帧率（模拟器）：
  池化前 50 条  50th percentile 150ms / 掉帧 100%
  池化后 30 条  50th percentile 105ms / 掉帧 96.96%
```

**改善了 30%**，但模拟器本身慢（软件渲染），真机会好很多。

**为什么没做（历史记录）**

评估时认为「可见区域只有 5-10 个 WebView，短暂白屏不影响功能」。
后来还是做了——20 行代码换 30% 帧率提升，值得。

**怎么做**

```kotlin
AndroidView(
    factory = { ctx -> WebView(ctx) },
    // 关键：回收前清理，让实例可以被复用
    onReset = { wv ->
        wv.stopLoading()
        wv.loadUrl("about:blank")
        wv.tag = null
    },
    update = { wv ->
        val html = currentHtml
        if (wv.tag != html) {
            wv.tag = html
            wv.loadDataWithBaseURL(null, html, "text/html", "utf-8", null)
        }
    },
)
```

**坑**（[jerboa PR #2163](https://github.com/LemmyNet/jerboa/pull/2163) 的经验）：
- 所有逻辑必须放 `update`，放 `factory` 会导致回调是旧的（stale reference）
- 复用仍然重新解析 HTML，如果解析比创建 View 更贵，池化就没意义
- 需要长期测试才能确认没有微妙 bug

**成本**：约 20 行，半天测试

**收益**：消除滑动白屏，省掉 WebView 创建销毁开销

---

### 1.2 🟡 JSON 标准卡片（混合方案）

**是什么**

让 AI 对「标准卡片」（待办、表格、进度、按钮）发 **JSON 结构**，客户端用原生 Compose 渲染，**完全不创建 WebView**。

只有「自定义视图」（时间轴、复杂排版）才走 HTML。

```rust
enum RichContent {
    Json { blocks: Vec<Block> },        // 新增：标准卡片
    Html { html: String, css: String }, // 已有：自定义视图
}
```

**为什么没做**

需要重写一部分后端 + 写 Android 渲染器。当前 HTML 方案已经跑通，改造成本大于收益。

**为什么值得做**

1. **性能**：标准卡片走原生，内存接近 0（实测 WebView 约 400 KB/条）
2. **安全**：没有 HTML 就没有 XSS 面，后端 565 行 `css_filter.rs` 可删
3. **AI 更好写**：`{"type": "checklist", "items": [...]}` 比手写 HTML+CSS 简单
4. **解决历史消息占资源**：大部分历史富消息是标准卡片

**业界参考**

- Slack Block Kit
- Discord embeds
- Google Chat Cards V2
- [CopilotKit 生成式 UI](https://zread.ai/CopilotKit/OpenTag/9-generative-ui-components)

**怎么做**

后端（约 200 行）：
```
1. 定义 Block schema（header/section/divider/actions/checklist/progress/table/chart）
2. 校验：字段名白名单、长度限制、嵌套深度
3. plain_text 提取：遍历 blocks 收集文本
```

Android（约 400 行）：
```
1. RichNode 数据类（sealed class 或 type 字段 + when）
2. 每个 block 一个 Composable（3-5 行）
3. 交互回传复用现有的 onRichAction
```

**成本**：约 1.5 天

**收益**：常用卡片（估计占 80%）零 WebView

---

### 1.3 🟡 富消息分页加载

**是什么**

进群只拉最近 50 条。更早的历史现在看不到。

**已完成的部分**

服务端加了 `before_seq` 游标（取 seq 小于它的最后 N 条），
客户端首次进群用它拉最新一页：

```
GET /api/conversations/{id}/messages?before_seq=999999&limit=50
```

顺带修了一个更严重的问题：之前客户端只传 `limit`，`after_seq`
默认 0，服务端是 `ORDER BY seq ASC LIMIT ?`，所以拿到的是 **seq 最小的
那批**——最早的一页。会话超过 50 条时，最新消息从来没显示过。

**还没做的**

「滚到顶部自动加载更早的消息」。

现在拉到的是最近 50 条，往上翻到顶就断了。要做的话：

```kotlin
// ChatScreen 里监听列表滚到顶部
LaunchedEffect(listState.firstVisibleItemIndex) {
    if (listState.firstVisibleItemIndex == 0) {
        vm.loadOlder()   // 内部用 before_seq = 当前最早一条的 seq
    }
}
```

服务端已经支持了，只差客户端这一层。

**成本**：客户端 ~50 行（不需要再改服务端）

---

### 1.4 🟢 富消息「折叠/展开」

**是什么**

默认显示纯文本预览（服务端已经提取好的 `text` 字段），点击展开成完整卡片。

**为什么没做**

会牺牲「一眼看到卡片」的体验，和「会话即应用容器」的构想冲突。

**什么时候值得做**

如果消息量达到几千条、性能成为真实问题时。

**成本**：约 100 行

---

### 1.5 🟢 截图缓存

**是什么**

WebView 渲染一次后截成 Bitmap 缓存，后续显示图片。

**为什么没做**

**算下来不划算**：
```
WebView 渲染    约 400 KB/条
Bitmap 1080×600  约 2.6 MB/条
```

图片反而更费内存。而且文字模糊、不能选中。

**结论**：**不推荐**，除非以后做「导出聊天记录为图片」。

---

## 二、HTTPS / 部署

### 2.1 🔴 DNS-01 证书验证

**是什么**

现在 Caddy 配好了、80/443 放行了、HTTP→HTTPS 重定向生效了，**但证书签不下来**。

原因：运营商封了入站的 80/443，Let's Encrypt 的 HTTP-01 验证过不去。
证据：从同一局域网的 Windows（同 /64 网段）能连，从公网不行。
（详见 [`deployment.md`](deployment.md)）

**怎么做**

DNS-01 验证：在 DNS 里加一条 TXT 记录证明域名归属，不需要开放 80 端口。

```
1. 阿里云 AccessKey（RAM 用户，权限 AliyunDNSFullAccess）
2. 装 acme.sh（支持阿里云 DNS API）
3. acme.sh --issue --dns dns_ali -d chat.example.com
4. Caddy 配置里改用申请到的证书文件
5. 配自动续期（acme.sh 自带 cron）
```

**替代方案**

| 方案 | 优点 | 缺点 |
|---|---|---|
| 换端口 8443 | 10 分钟能跑通 | 地址带端口号 |
| Cloudflare Tunnel | 不用开放端口，顺带 CDN | 域名要迁 NS，生效几小时 |

**成本**：约 1 小时（有 AccessKey 的话）

**做完还要改**：
- Android 的 `usesCleartextTraffic` 改成 false
- App 的服务器地址改成 `https://`

---

### 2.2 🟡 速率限制

**是什么**

现在没有限流。实测：

```
登录爆破    连续 20 次错误密码全返回 401，没有锁定
消息刷屏    连续 50 条全成功，没有限制
注册刷号    连续 10 个账号全成功，没有限制
```

**为什么没做**

内网小规模使用可以接受。加限流需要令牌桶 + 状态存储，代码复杂度不小。

**什么时候必须做**

**公网开放前**。

**最小方案**

```
登录失败 5 次锁 1 分钟（按 handle + IP）
发消息每秒最多 5 条（按 user_id）
注册每小时最多 3 个（按 IP）
```

**成本**：约半天（包含状态存储和测试）

---

### 2.3 🟢 DDNS + IPv6 前缀监控

**是什么**

域名的 AAAA 记录指向 `2409:xxxx:...`。
这个前缀是运营商分配的，**可能会变**（重拨、维护、换小区）。

**为什么没做**

目前稳定。变了会失效，但手工改 DNS 记录就能恢复。

**怎么做**

树莓派上跑一个定时任务：
```
1. 每 10 分钟检查本机 IPv6
2. 和阿里云 DNS 记录比对
3. 不一致就调 API 更新
```

可以用现成的 [ddns-go](https://github.com/jeessy2/ddns-go)。

**成本**：约 30 分钟

---

### 2.4 🟢 WebSocket 连接数上限

**是什么**

现在可以无限制建立 WS 连接。握手一律返回 101，认证在第一条消息里做。

**为什么没做**

内网环境，连接数不会失控。

**怎么做**

用 `tokio::sync::Semaphore` 限制总连接数，超过就拒绝握手。

**成本**：约 1 小时

---

## 三、安全

### 3.1 🟡 合并 token 生成的两份实现

**是什么**

有两份实现：
- `chat-domain/src/identity/tokens.rs`：`getrandom` 直接生成 32 字节
- `chat-store-sqlite/src/token_store.rs`：两个 ULID 拼接后 sha256（**实际用的是这份**）

**为什么没做**

安全性没问题（160 位随机，不可暴力）。但两处都在，读者会困惑。

**怎么做**

删掉 `chat-domain` 那份（它是死代码），或者把 store 那份改成调用 domain 的。

**成本**：约 30 分钟

---

### 3.2 🟡 Android token 加密存储

**是什么**

token 明文存在 DataStore（应用私有目录，非 root 拿不到）。

**为什么没做**

真正的防线是 `allowBackup=false`（已做）和不 root 的手机。

**怎么做**

用 `androidx.security:security-crypto` 的 `EncryptedSharedPreferences`。

**成本**：约 1 小时（加依赖 + 改 SessionStore）

---

### 3.3 🟢 404 vs 403 的区分

**是什么**

```
不存在的会话          → 404 conv.not_found
存在但无权（A 不在群）→ 403 conv.not_member
```

理论上能枚举 ID 判断资源是否存在。

**为什么没做**

ID 是 ULID（26 字符，128 位随机），枚举不现实。只有从别处拿到 ID 时才能确认存在，那时信息价值也不大。

**成本**：改动小但影响面广（所有接口的错误码要统一），约半天

---

## 四、功能

### 4.1 🟡 消息搜索

**是什么**

全平台一直没做。群聊消息多了会不好找。

**怎么做**

```
服务端：SQLite FTS5 全文索引 + GET /api/search?q=xxx
客户端：搜索框 + 结果列表
```

**成本**：约 1 天

---

### 4.2 🟡 后台通知

**是什么**

App 被杀后收不到新消息。

**怎么做**

两条路：
1. **长连接 + 前台服务**（保活，耗电）
2. **FCM / 厂商推送**（需要 Google 服务或国内厂商通道）

**成本**：约 2 天（含测试）

---

### 4.3 ✅ 头像在设置页的授权列表 —— **已实现**

**是什么**

`GET /api/preferences/grants` 返回了被授权的 agent，设置页补齐了对应的 UI。

**实现记录**

`ui/settings/SettingsScreen.kt` 的「偏好授权」区：空态、已授权列表（含
handle / 显示名）、撤销按钮、输入 handle + 授权按钮；
`SettingsViewModel` 负责解析响应和调用 grant / revoke。

**还差一点**：列表里用首字母占位，没有去拉对方的头像图片（授权接口只返回
handle / display_name，要头像得再查一次用户）。这一点属于锦上添花。

---

### 4.4 🟢 消息撤回 / 编辑

**是什么**

`protocol.md` 明确写了「消息不可编辑、不可撤回、不可删除」，`deleted_at` 字段预留但永远为 null。

**为什么没做**

这是**设计决策**，不是遗漏。原因：
- 聊天记录是事实，改了会让人不信任
- AI 参与的场景下，编辑历史会让上下文混乱

**如果以后要加**，需要重新考虑这个决策。

---

## 五、代码质量

### 5.1 ✅ 删掉 Python 参考实现（`server/`，184 个文件）—— **已完成**

Rust 重写完成后它就不再运行了。2026-12 开源前删除：

- 依赖它的 `cross_implementation` 测试和 `write_fixture` 例子一起删了
  （它们读的 fixture 由 Python 脚本生成、不入库，留着会让新克隆的仓库跑不过测试）
- 迁移决策的对照记录仍在 `docs/rust-migration.md`，代码可以从 Git 历史里翻
- 删掉的决策记录在 `docs/rust-migration.md` 顶部

---

### 5.2 ✅ 删掉 `web/`（网页前端，19 个文件）—— **已完成**

换成 Android 后就不再用了；Android 的建群入口已经完成，网页版没有存在必要。
2026-12 开源前和 `server/` 一起删除。`.gitignore` 里对应的规则也清理掉了。

---

### 5.3 🟢 清理 `friend.not_friends` 死代码

**是什么**

`chat-common/src/codes.rs` 里定义了 `friend.not_friends`，但没有任何地方使用。

**为什么没删**

删了要动 trait，收益不大。

---

## 六、已知的「不做」

这些是**明确决定不做**的，不是遗漏：

| 项 | 原因 |
|---|---|
| 人类发富文本（粗体斜体编辑器） | 手机打一段话还要选字体，太重；AI 发卡片更有价值 |
| 消息编辑/撤回 | 聊天记录是事实，见 4.4 |
| 富消息用 Markdown | 没有交互概念，和「会话即应用容器」冲突 |
| 富消息截图缓存 | 内存比 WebView 更大，见 1.5 |

---

## 优先级汇总

**如果只做三件**：

1. 🔴 **HTTPS**（DNS-01）—— 现在 token 在局域网里明文传输
2. 🔴 **速率限制** —— 公网开放前必须
3. 🔴 **WebView 池化** —— 20 行，立刻见效

**如果做五件**，加：

4. 🟡 **JSON 标准卡片** —— 大幅减少 WebView 使用
5. 🟡 **消息搜索** —— 群聊消息多了会不好找
