# 分层架构

这份文档是架构的**唯一真值来源**。如果你发现代码和这里不一致，
以这里为准，代码要改。

---

## 一、一句话原则

每一层都是一个黑盒，只向上层暴露一组接口；上层通过接口调用，
不知道里面怎么实现。同一层内部拆成若干模块，模块之间弱耦合。

由此推出三条硬规则：

1. **单向调用**：上层调下层，下层绝不调上层。
2. **只认接口**：上层只 import 下层的接口，不 import 下层的实现。
3. **同层不互调**：同一层的模块之间不直接调用；需要协作时，由上一层编排。

---

## 二、四层

```
┌──────────────────────────────────────────────────────────┐
│  接入层  chatsrv.adapter                                   │
│  模块：human_http  agent_http  agent_cli  websocket        │
│  对外：HTTP 端点、WS 事件、CLI 命令                         │
│  向下：只调用应用层的用例                                   │
└───────────────────────┬──────────────────────────────────┘
                        │ 用例
┌───────────────────────▼──────────────────────────────────┐
│  应用层  chatsrv.application                               │
│  模块：identity conversation messaging richtext            │
│        interaction preference presence                     │
│  对外：用例（原子业务操作）                                 │
│  向下：领域层规则 + 能力层接口                              │
└──────────┬─────────────────────────┬─────────────────────┘
           │ 规则                     │ 存储 / 事件 / 时间
┌──────────▼──────────┐  ┌───────────▼──────────────────────┐
│  领域层  chatsrv.domain │  │  能力层  chatsrv.capability       │
│  模块：identity         │  │   interfaces/（只有 Protocol）    │
│        conversation     │  │   implementations/（具体技术）     │
│        messaging        │  │                                  │
│        richtext         │  │                                  │
│        interaction      │  │                                  │
│        preference       │  │                                  │
│        presence         │  │                                  │
│  纯逻辑，不调下层        │  │                                  │
└─────────────────────────┘  └──────────────────────────────────┘

横切：chatsrv.common（配置、日志、错误、序列化）
      所有层都可以用，但它不包含任何业务类型。
```

### 每层回答什么问题

| 层 | 它回答的问题 | 例子 |
|---|---|---|
| 接入层 | 外部世界怎么和系统说话？ | "收到一个 HTTP 请求，路径是 /api/messages" |
| 应用层 | 一次完整业务操作要做哪几步？ | "先查权限，再分配序号，再入库，再广播" |
| 领域层 | 业务规则本身是什么？ | "非成员不能发消息""序号必须递增" |
| 能力层 | 数据放在哪、事件怎么传？ | "这条记录写进 SQLite 的这张表" |

---

## 三、每层对外提供的接口

### 3.1 能力层 → 应用层

全部定义在 `rust/crates/chat-capability/src/`，只有 trait，没有实现。

| 接口 | 方法 | 说明 |
|---|---|---|
| `UserStore` | `get_by_id` / `get_by_handle` / `create` / `update` / `count_all` / `count_agents_owned_by` | 用户存取 |
| `ConversationStore` | `get` / `get_by_direct_key` / `create` / `list_for_user` / `get_membership` / `list_members` / `add_member` / `mark_left` / `update_role` / `dissolve` | 会话与成员 |
| `MessageStore` | `next_seq` / `append` / `get` / `list_history` | 消息与序号分配 |
| `StateStore` | `get` / `set` | 富消息交互状态 |
| `ReadStore` | `get` / `upsert` / `list_for_conversation` | 已读位置 |
| `PreferenceStore` | `get` / `set` / `list` / `delete` | 用户偏好 |
| `GrantStore` | `has` / `list_agents` / `add` / `remove` | 偏好授权 |
| `ProactiveStore` | `get` / `upsert` / `delete` | AI 主动发言策略 |
| `EventBus` | `publish` / `subscribe` | 事件分发 |
| `Clock` | `now` | 当前时间 |
| `IdGenerator` | `new` | 生成 ID |
| `TokenStore` | `issue` / `resolve` / `revoke` / `revoke_all` | token 存取 |
| `FileStore` | `put` / `get` / `delete` | 附件存取 |
| `ConnectionRegistry` | `register` / `unregister` / `send_to_users` / `online_users` | 实时连接 |

应用层拿到这些接口，**不知道背后是 SQLite、内存字典还是别的东西**。

### 3.2 领域层 → 应用层

| 模块 | 提供 |
|---|---|
| `domain.identity` | `User`、`TokenScope`、`TokenClaims`、密码哈希规则、token 过期判定 |
| `domain.conversation` | `Conversation`、`Membership`、`MemberRole`、六个 `can_*` 权限判定 |
| `domain.messaging` | `Message`、`MessageDraft`、`MessageSegment`、分段校验、序号规则、历史窗口、冻结判定 |
| `domain.richtext` | `sanitize_html`、`filter_css`、`validate_actions`，产出 `RichContent` |
| `domain.interaction` | `MessageState`、`ActionEvent`、`apply_action` |
| `domain.preference` | `PreferenceKey` 校验、默认值 |
| `domain.presence` | `ReadPosition`、`TypingEvent` |
| `domain.shared` | `UserId`、`ConversationId`、`MessageId`、`TokenId`、`Timestamp`、`RichContent`、`ActionSpec` |

领域层是纯逻辑：输入数据，输出结果，不查数据库、不发请求、不读环境变量。

### 3.3 应用层 → 接入层

每个用例一个结构体（用户已确认的默认选择）。构造时接收依赖，调用时只接收业务参数。

```rust
RegisterUser::new(users, ids, clock).execute(handle, password, display_name) -> User
Login::new(users, tokens, clock).execute(handle, password) -> TokenPair
SendMessage::new(convs, msgs, events, clock, ids)
    .execute(actor_id, conv_id, draft) -> Message
```

完整清单在 `docs/protocol.md` 的「应用层用例」一节。

### 3.4 接入层 → 外部客户端

| crate | 对外暴露 |
|---|---|
| `chat-adapter-http` | REST 端点 + WebSocket（`/api/ws`） |
| `chat-adapter-cli` | `chat` 命令，全部支持 `--json` |
| `chatsrv` | **组合根**：装配所有实现，启动进程 |

**注意 `chat-adapter-cli` 的依赖关系**（见它的 `Cargo.toml`）：

```
chat-adapter-cli → chat-common, chat-domain
```

**它不依赖 `chat-application`**。因为 CLI 是个 **HTTP 客户端**——
它不直接调用用例，而是发 HTTP 请求给服务端。所以它只需要领域层的
类型定义（用来序列化请求和解析响应）。

**WebSocket 在 `chat-adapter-http` 里**，不是一个独立的 crate。
理由是它和 HTTP 共享同一套认证、依赖装配、错误映射，拆开反而要
复制这些东西。

### 3.5 组合根的职责

`chatsrv` 是唯一 import 所有实现的 crate：

```rust
// crates/chatsrv/src/main.rs 大致结构
let store = SqliteStore::open(...)?;          // 能力层实现
let deps = AppDeps::new(store, event_bus);     // 组装
let app = chat_adapter_http::router(deps);     // 接入层
axum::serve(listener, app).await?;
```

**接入层不 import 组合根**（否则形成循环）。接入层自己声明它需要的
依赖（`AppDeps` 结构体），由组合根构造后传进去。

---

## 四、层的内部：模块化与弱耦合

### 4.1 模块怎么拆

每层内部按业务域拆，同名域在每层各有一个模块：

| 域 | 领域层 | 应用层 |
|---|---|---|
| identity | `chat_domain::identity` | `chat_application::identity` |
| friendship | `chat_domain::friendship` | `chat_application::friendship` |
| conversation | `chat_domain::conversation` | `chat_application::conversation` |
| messaging | `chat_domain::messaging` | `chat_application::messaging` |
| richtext | `chat_domain::richtext` | `chat_application::richtext` |
| interaction | `chat_domain::interaction` | `chat_application::interaction` |
| attachment | `chat_domain::attachment` | `chat_application::attachment` |
| preference | `chat_domain::preference` | `chat_application::preference` |
| presence | `chat_domain::presence` | `chat_application::presence` |

### 4.2 同层模块之间不互相调用

具体体现：

- `chat_domain::messaging` 不能 use `chat_domain::conversation`。
  它不知道「成员」是什么。
- 应用层的 `SendMessage` 同时用到两者：先调 `conversation.can_send`，
  再调 `messaging.validate_draft`，再调 `MessageStore::append`。
- 跨模块的协作**在上一层完成**，不在同层完成。

好处：改 `conversation` 的权限规则时，`messaging` 的测试完全不受影响。

**唯一例外：`chat_domain::shared`。** 它只放标识符和 `RichContent`，不放规则。

### 4.3 模块的对外接口是 `mod.rs` 的 `pub use`

模块外只能 use `mod.rs` 里 re-export 的名字，不能直接 use 内部文件：

```rust
// ✅ 可以
use chat_domain::richtext::HtmlFilter;

// ❌ 不可以（内部实现细节）
use chat_domain::richtext::html_filter::clean;
```

**这一条靠约定，没有工具强制**（Rust 没有 `import-linter` 的等价物）。
Code review 时要注意。

---

## 五、依赖规则

| 规则 | 内容 | 怎么保证 |
|---|---|---|
| R1 | 领域层不能依赖能力层、应用层、接入层 | **Cargo 强制** |
| R2 | 能力层（trait）不能依赖能力实现层、应用层、接入层 | **Cargo 强制** |
| R3 | 能力实现层不能依赖应用层、接入层 | **Cargo 强制** |
| R4 | 应用层不能依赖接入层 | **Cargo 强制** |
| R5 | 接入层不能依赖能力实现层 | **Cargo 强制** |
| R6 | 公共层不能依赖任何业务模块 | **Cargo 强制** |
| S1–S4 | 同层各模块互相独立 | ⚠️ **靠约定** |

### R1–R6 为什么是强制的

**Rust 的 crate 就是一个依赖单元**。`chat-domain` 的 `Cargo.toml` 里
没有 `chat-application`，那它就**物理上写不出** `use chat_application::...`——
编译器直接报错。

这比 Python 的 `import-linter` 更强：后者是事后检查，前者是编译期不可能。

**实际依赖图**（从各 crate 的 `Cargo.toml` 读出来的）：

```
chat-common          （无 chat-* 依赖）
chat-domain       →  chat-common
chat-capability   →  chat-common, chat-domain
chat-store-sqlite →  chat-common, chat-domain, chat-capability
chat-application  →  chat-common, chat-domain, chat-capability
chat-adapter-http →  chat-common, chat-domain, chat-capability, chat-application
chat-adapter-cli  →  chat-common, chat-domain            ← 只到领域层
chatsrv           →  chat-common, chat-domain, chat-capability, chat-application
```

**`chat-adapter-cli` 只依赖到领域层**，因为它是 HTTP 客户端，
不直接调用用例（见 3.4）。

### S1–S4 为什么只是约定

**同一个 crate 内部的 `mod` 之间，Rust 不阻止互相 `use`。**

Python 版有 `import-linter` 检查同层模块独立性（S1–S4），
Rust 版**没有等价工具**。

**现状**：

```
R1–R6  编译期强制，违反就编译不过
S1–S4  靠 code review 和开发者自觉
```

**如果以后要强制 S1–S4**，有两个选择：

1. 把每层拆成多个 crate（`chat-domain-identity`、`chat-domain-messaging`…）
   —— 强制力最强，但 crate 数量从 8 个涨到 30+ 个，编译变慢
2. 用 `cargo-deny` 或自定义的 lint 脚本扫 `use` 语句
   —— 轻量，但是事后检查

**当前选择「不强制」**：模块间的边界在文档里写清楚，靠 review 保证。
理由是这个项目的模块划分很清晰（按业务域），实际很少出现跨模块误用。

### 为什么接口层会 use 领域层

```rust
trait UserStore {
    fn create(&self, user: User) -> Result<()>;
    //                  ^^^^ 来自 chat_domain::identity
}
```

这是**类型引用**，不是逻辑依赖。领域层不依赖能力层，所以没有循环。

### 为什么接入层不依赖组合根

`chatsrv` 需要依赖所有实现来装配。如果接入层依赖它，就形成：

```
chat-adapter-http → chatsrv → chat-store-sqlite
```

这条链等于「接入层依赖能力实现」，违反 R5。

所以接入层自己声明它需要的依赖（`AppDeps` 结构体），
由组合根构造后传进去。**依赖方向反转了**。

---

## 六、怎么验证分层是对的

| 层 | 怎么测 | 需要什么 |
|---|---|---|
| 领域层 | 纯单元测试 | 什么都不需要 |
| 能力层（SQLite 实现） | 集成测试 | 临时数据库文件 |
| 应用层 | 单元测试（部分用例注入 FakeStore） | 不需要数据库、不需要网络 |
| 接入层 | 起进程 + 发真实 HTTP 请求 | 组装一个 `AppDeps` |
| 层间依赖 | **`cargo build` 会失败** | 无 |
| 同层模块 | 靠 review | — |

**判据**：把 SQLite 实现换成内存实现，应用层和接入层代码一行不改，
全部测试照样通过。做不到就说明接口没切干净。

**现状（2026-12）**：仓库里**只有 SQLite 一份实现**，没有
`chat-store-memory` crate（早期有过，重写后删了，只留在 `Cargo.toml` 的悬空
workspace 依赖里，已清理）。所以上面那条判据目前只在「领域层 + 应用层」范围内
做到了：

- 应用层的用例构造时接收 `Arc<dyn XxxStore>`，换实现不用改调用方
- 但「换掉之后测试全绿」这件事现在**验证不了**——因为没有第二份实现

`crates/chat-store-sqlite/tests/` 里原本还有一个 `cross_implementation` 测试，
验证「Rust 能读 Python 版建的数据库」——那是迁移期的兼容性验收。Python 实现
已经从仓库移除，这个测试也一起删了（它依赖一个由 Python 脚本生成、不入库的
二进制 fixture，留着只会让新克隆的仓库跑不过测试）。

**领域层的 golden tests**：`crates/chat-domain/tests/golden_*.rs`，
10 个文件，覆盖 HTML/CSS 净化、消息、会话、身份、附件、富消息等。
这些测试的输出和 Python 版逐字节对齐（迁移时的对照基准）。

---

## 七、常见错误

**在应用层写 SQL。** 应该新增一个能力层 trait，在能力层实现。

**在接入层算业务规则。** 比如在 HTTP 处理函数里判断「是不是群主」。
应该调到应用层用例，由领域层的 `can_*` 判定。

**两个领域模块互相 use。** 说明边界划错了。要么把共用部分放进
`chat_domain::shared`（如果只是数据形状），要么把协作提到应用层
（如果涉及规则）。

**为了「方便」让上层依赖下层实现。** Rust 会直接编译不过（R5），
不要试图通过加 `dev-dependencies` 绕过。

**往 `chat-common` 里放业务类型。** 只要出现「消息」「会话」这类词，
就是放错了。`chat-common` 只有配置、错误码、序列化工具。
