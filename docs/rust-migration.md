# Rust 重构方案

> **这是一份历史记录。** 当时先用 Python 把协议跑通，再用 Rust 重写。
> 那份 Python 实现（`server/`）和当时的 Web 客户端（`web/`）**已经从仓库
> 移除**——它们不再运行，留着只会让「哪套是活的」变模糊。本文保留，是因为
> 「为什么这么分层、为什么 schema 长这样」的答案都在里面；文中提到的
> Python 文件路径现在只在 Git 历史里能查到。

Python 版已经跑通，协议冻结。现在用 Rust 重写，目标是**同一套行为、更小的部署体积、更好的并发**。

- 协议：[`protocol.md`](protocol.md)
- 接口：[`api.md`](api.md)

---

## 目标与非目标

**目标**

1. 行为和 Python 版**逐条对齐**——同一份 API、同一份 schema、同一套错误码
2. 单二进制部署（不需要 Python 运行时）
3. 前端和 agent **不用改一行**

**非目标**

- 不改协议。发现协议有问题就改 Python 版，两边一起动。
- 不追求性能数字。Rust 的优势是部署简单和内存占用，不是拿来跑分的。
- 不重写前端。

---

## 环境（已配好）

```powershell
# 执行策略拦脚本时用这个
powershell -ExecutionPolicy Bypass -File .\scripts\rust-env.ps1

# 或者在当前会话里点引用
. .\scripts\rust-env.ps1
```

脚本设了五样东西，都有具体原因：

| 设置 | 为什么 |
|---|---|
| `CARGO_HOME` / `RUSTUP_HOME` 指向 `.tools/` | 不污染用户目录，卸载时删一个目录就干净 |
| 用 `x86_64-pc-windows-gnu` 工具链 | 这台机器没有 Visual Studio 的 C++ 组件，只有 MinGW-w64 GCC 15.2 |
| `TMP` / `TEMP` 指向 `.tools/tmp` | `%TEMP%` 的 ACL 异常，gcc 链接器写临时文件会被拒 |
| `NO_PROXY=*` | 系统里残留着 `127.0.0.1:7897` 的代理设置（已禁用但 curl 会读），导致 cargo 连不上镜像 |
| `RUSTUP_DIST_SERVER` 指向阿里云 | 官方源 32 KB/s，阿里云 400 KB/s |

**已验证**：`axum 0.7.9` + `sqlx 0.8.6` + `tokio` 编译通过。

---

## 目录结构

用 Cargo workspace，crate 对应 Python 的层：

```
rust/
├── Cargo.toml                 # workspace
└── crates/
    ├── chat-common/           # 配置、错误码、序列化    ← common/
    ├── chat-domain/           # 纯规则，零外部依赖       ← domain/
    ├── chat-capability/       # trait 定义             ← capability/interfaces/
    ├── chat-store-sqlite/     # sqlx 实现              ← capability/implementations/
    ├── chat-application/      # 用例                   ← application/
    ├── chat-adapter-http/     # axum 路由 + WebSocket   ← adapter/human_http/ + adapter/websocket/
    ├── chat-adapter-cli/      # 命令行 + bridge 适配器   ← adapter/agent_cli/ + agent_bridge.py
    └── chatsrv/               # 二进制（组合根）        ← wiring.py + asgi.py
```

**实际是 8 个 crate，不是计划里的 11 个。** 有三处合并/取舍：

| 计划的 crate | 实际去处 | 为什么 |
|---|---|---|
| `chat-adapter-ws` | 并入 `chat-adapter-http/src/ws.rs` | WebSocket 和 HTTP 共享 `AppDeps`、`payloads`、`serializers`。拆开要么产生循环依赖，要么得再抽一个 shared crate——反而更复杂 |
| `chat-bridge` | 变成 `chat bridge` 子命令 | 和 `chat msg send` 共享 `ApiClient`；而且 `bridge_smoke.py` 本来就按 `chat bridge` 调用 |
| `chat-store-memory` | 不实现 | SQLite 临时库跑 29 个 store 测试只要 0.41 秒，已经够快。维护两套存储意味着「测试跑内存版、线上跑 SQLite 版」，行为可能分叉 |

**依赖方向靠 Cargo 的 crate 依赖强制**：`chat-domain` 不依赖任何 crate，所以它物理上不可能调存储。这比 import-linter 更硬——编译期就过不去。

---

## 阶段划分

每个阶段都能独立编译、独立验证。**不要跳过验收标准**。

### R0：骨架（半天）

**做什么**

- workspace 和 12 个 crate 的空壳
- `chat-common`：`Config`（从环境变量读）、`AppError` + 全部错误码常量
- CI：`cargo fmt --check`、`cargo clippy -D warnings`、`cargo test`

**验收**

- `cargo build` 通过
- `cargo test` 通过（只有一两个占位测试）
- `cliipy` 无警告

---

### R1：领域层（2–3 天）

这是最值得先做的部分：纯函数、无 IO、可以逐条对照 Python 的单元测试。

**做什么**

按 Python 的模块顺序移植：

| Python 模块 | 内容 |
|---|---|
| `domain/shared` | `UserId` / `ConversationId` 等 newtype、`RichContent` |
| `domain/identity/rules` | 用户名/密码/显示名校验、保留名 |
| `domain/identity/passwords` | argon2id 哈希 |
| `domain/conversation/permissions` | `can_read` / `can_send` / `can_invite` / … |
| `domain/messaging/rules` | `normalize_draft`、分段校验、`history_window`、`is_frozen` |
| `domain/richtext/html_filter` | HTML 白名单净化 |
| `domain/richtext/css_filter` | CSS 过滤 |
| `domain/richtext/action_validator` | 动作校验 |
| `domain/richtext/plain_text` | HTML → 纯文本 |
| `domain/interaction/rules` | `apply_action`、`scope_key_for` |
| `domain/attachment/rules` | 图片魔数校验 |
| `domain/friendship/rules` | 好友申请校验 |
| `domain/preference/rules` | 偏好键值校验 |
| `domain/presence/rules` | 已读位置、typing 过期 |

**关键依赖**

| 用途 | crate |
|---|---|
| 密码哈希 | `argon2` |
| HTML 净化 | `ammonia`（比 bleach 更快，行为需要对照） |
| CSS 解析 | `lightningcss` 或 `cssparser` |
| ULID | `ulid` |
| 时间 | `std::time`（用 `u64` 毫秒） |

**验收：golden test**

把 Python 单元测试里的「输入 → 输出」对导出成 JSON，Rust 读同一份文件跑一遍。

```json
// tests/golden/sanitize_html.json
[
  {"input": "<div><script>alert(1)</script>安全</div>", "expected": "<div>安全</div>"},
  {"input": "<img src=x onerror=alert(1)>", "expected": ""},
  {"input": "<pf-chart kind='scatter'></pf-chart><p>ok</p>", "expected": "<p>ok</p>"}
]
```

```rust
#[test]
fn golden_sanitize_html() {
    let cases: Vec<Case> = load("tests/golden/sanitize_html.json");
    for c in cases {
        assert_eq!(sanitize_html(&c.input, &LIMITS), c.expected, "input: {}", c.input);
    }
}
```

**生成 golden 文件的脚本**（Python 侧，一次性）：

```python
# scripts/export_golden.py
import json
from chatsrv.domain.richtext import sanitize_html
cases = [...]  # 从测试里收集
json.dump([{"input": i, "expected": sanitize_html(i, LIMITS)} for i in cases],
          open("rust/tests/golden/sanitize_html.json", "w"), ensure_ascii=False, indent=2)
```

这样 Python 是"参考实现"，Rust 用它的输出当标准答案。**两边行为不一致时，是 Rust 错了**——除非有明确理由改协议。

---

### R2：存储层（3–4 天）

**做什么**

- 复用 Python 的 SQL schema，**一字不改**（见 `capability/implementations/sqlite/database.py` 的 `SCHEMA`）
- `chat-capability` 定义 trait：`UserStore`、`ConversationStore`、`MessageStore`、`StateStore`、`ReadStore`、`PreferenceStore`、`GrantStore`、`FriendshipStore`、`FriendRequestStore`、`FileStore`、`TokenStore`、`EventBus`、`Clock`、`IdGenerator`
- `chat-store-sqlite` 用 `sqlx` 实现
- ~~`chat-store-memory`~~ 不实现（见「目录结构」里的取舍说明）

**关键点**

1. **`BEGIN IMMEDIATE`**：消息序号分配依赖它。`sqlx` 用 `pool.begin()` 加 `PRAGMA` 或直接 `Connection::execute("BEGIN IMMEDIATE")`。
2. **WAL 模式**：`PRAGMA journal_mode = WAL`，和 Python 版一致。
3. **迁移**：Python 版有 `_migrate()` 给 `messages` 加 `file_id`。Rust 版也要有，否则老库打不开。

**验收**

- 用一个**由 Python 版创建的数据库文件**，Rust 版能读能写，Python 版再读回来，数据一致
- 这个测试很重要：它证明两个实现共享同一个 schema 约定

```rust
#[test]
fn reads_python_created_database() {
    let db = Database::open("tests/fixtures/python-created.db").unwrap();
    let user = db.user_store().get_by_handle("test").unwrap().unwrap();
    assert_eq!(user.display_name, "TEST1");
}
```

---

### R3：应用层（2–3 天）

**做什么**

把 `application/` 下的用例逐个搬过来。每个用例是一个 struct，持有所需的 trait 对象。

```rust
pub struct SendMessage<S, M, F, I, C, E> {
    convs: S,      // ConversationStore
    msgs: M,       // MessageStore
    files: F,      // FileStore
    ids: I,        // IdGenerator
    clock: C,      // Clock
    events: E,     // EventBus
    limits: Limits,
}
```

**注意顺序**：`SendMessage` 里"先查权限、再校验、再分配序号、再落库、最后发事件"的顺序不能变，Python 版的注释解释了原因（权限在分配序号之前，否则没权限的人也能消耗序号）。

**验收**

- 每个用例有单元测试，用内存实现注入
- 用例的输入输出形状和 Python 版一致

---

### R4：HTTP 层（2–3 天）

**做什么**

用 `axum` 实现全部 42 个端点。路由、请求体、响应体、错误码全部对齐 `api.md`。

**关键点**

1. **错误映射**：`AppError` → HTTP 状态码的映射表要和 `adapter/shared/errors.py` 一致。照抄那张表。
2. **`optional_claims`**：注册接口的可选认证，管理员带 token 能开账号。
3. **`X-Filename` 的 percent-decode**。
4. **静态文件**：`tower_http::services::ServeDir` 托管 `web/`。
5. **`nosniff`**：文件下载响应头。

**验收：端到端脚本对两个实现打分**

这是**最强的等价性证据**。

```powershell
# Python 版
$env:CHAT_DATA_DIR = ".test-data/py"; python -m uvicorn chatsrv.asgi:app --port 8000
python scripts/ai_smoke.py --server http://127.0.0.1:8000

# Rust 版
$env:CHAT_DATA_DIR = ".test-data/rs"; ./target/debug/chatsrv --port 8001
python scripts/ai_smoke.py --server http://127.0.0.1:8001
```

**两边的「通过 N 项」必须相同**。

脚本是纯 HTTP 的，不关心后端是什么语言——这正是它作为等价性证据的价值。

---

### R5：WebSocket（1–2 天）

**做什么**

- `axum::extract::ws`
- 事件广播：Python 版用 `call_soon_threadsafe` + `asyncio.Queue` 把同步 `publish` 接到异步发送。Rust 版用 `tokio::sync::broadcast` + 每个连接一个 `mpsc`，天然没有这个问题。
- `EventBus` 的 trait 要重新设计：Python 是同步回调，Rust 用 `tokio::sync::broadcast::Sender<Event>`。

**注意**：这是唯一一处**行为可能变化**的地方。`EventBus` 的同步/异步语义不同，但对外表现（谁收到什么事件）必须一致。

**验收**

- `scripts/realtime_smoke.py` 对两个实现都通过
- `scripts/bridge_smoke.py` 对两个实现都通过

---

### R6：CLI 与适配器（1–2 天）

**做什么**

- `chat-adapter-cli`：`clap` 实现全部命令
- `chat bridge` 子命令：`tokio-tungstenite` 重写适配器（不单独建 crate）

**验收**

- `scripts/cli_smoke.py` 对两个实现都通过
- `scripts/bridge_reconnect_smoke.py` 对 Rust 版通过

---

### R7：切换（半天）

**做什么**

1. 用同一个数据库跑一遍：Python 版写入 → Rust 版读出 → 再写回 → Python 版读，数据一致
2. 前端指向 Rust 版的端口，手动点一遍：登录、私聊、发消息、发图片、富消息勾选
3. 确认 `agent_bridge.py`（Python 写的）能连 Rust 版服务器

**验收**

- 全部 smoke 脚本对 Rust 版通过
- 手动验证无异常

---

## 工作量估算

| 阶段 | 天数 | 累计 |
|---|---|---|
| R0 骨架 | 0.5 | 0.5 |
| R1 领域层 | 2–3 | 3.5 |
| R2 存储层 | 3–4 | 7.5 |
| R3 应用层 | 2–3 | 10.5 |
| R4 HTTP 层 | 2–3 | 13.5 |
| R5 WebSocket | 1–2 | 15.5 |
| R6 CLI + 适配器 | 1–2 | 17.5 |
| R7 切换 | 0.5 | 18 |

**约 18 个工作日**。Python 版 8459 行，Rust 版估计 12000–15000 行（类型更啰嗦，但更安全）。

---

## 风险

**1. HTML 净化行为不一致（最高风险）**

Python 用 `bleach`（基于 html5lib），Rust 用 `ammonia`（基于 html5ever）。两者的解析器不同，边界情况（比如畸形标签、嵌套、实体）输出可能不同。

**应对**：golden test 覆盖足够多的边界样本。如果发现差异，**以 Python 的行为为准**——因为协议已经冻结，而且现有安全测试是围绕 bleach 调过的。

**2. CSS 过滤语义差异**

同样，`tinycss2` 和 `lightningcss` 的 CSS 解析行为可能不同。

**应对**：golden test 覆盖至少 30 个 CSS 样本，包括 `@import`、`url()`、`position: fixed`、`z-index`。

**3. 异步模型不匹配**

Python 的 `EventBus.publish` 是同步的，Rust 用 `tokio::broadcast`。调用时序、背压行为可能不同（Python 版连接慢会影响发布方，Rust 的 broadcast 会丢消息）。

**应对**：Rust 版用 `broadcast` 时如果 receiver 落后太多会丢事件。要么加大容量，要么改成 per-connection mpsc + 背压处理。**这是唯一需要重新设计的部分**，其他都是照搬。

**4. sqlx 的编译期检查**

`sqlx::query!` 宏需要连接数据库或者在编译时提供 schema。用 `query()` 而不是 `query!()` 可以避免这个麻烦，代价是失去编译期 SQL 检查。

**建议**：先用 `query()` 跑通，稳定后再逐步换成 `query!()`。

---

## 第一条行动建议

从 **R1 的 `plain_text_of`** 开始。

理由：
- 它是最简单的领域函数（一个正则替换）
- 它有现成的 Python 测试
- 它能立刻验证「golden test」这套方法能不能跑通

如果 golden test 这条路走不通，越早发现越好——它是后面所有阶段的验收基础。

---

## 附：为什么不一次全重写

Rust 版和 Python 版**并行存在**，用同一份端到端脚本打分。这带来三个好处：

1. **每一步都有对照**。Rust 的 `sanitize_html` 和 Python 的比，不一致就是 Rust 错了。
2. **可以随时放弃**。如果 R3 发现工作量太大，停在那里，Python 版照常服务。
3. **切换是渐进的**。先让一个次要环境跑 Rust，观察一段时间再切主环境。

一次性重写的风险是老项目停更、新项目没完成，中间几个月不能发布。
