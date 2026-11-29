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

全部定义在 `src/chatsrv/capability/interfaces/`，只有 `Protocol`，没有实现。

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

每个用例一个类（用户已确认的默认选择）。构造时接收依赖，调用时只接收业务参数。

```
RegisterUser(users, ids, clock)   -> __call__(handle, password, display_name) -> User
Login(users, tokens, clock)       -> __call__(handle, password) -> TokenPair
SendMessage(convs, msgs, events, clock, ids)
                                  -> __call__(actor_id, conv_id, draft) -> Message
...
```

完整清单在 `docs/protocol.md` 的"应用层用例"一节。

### 3.4 接入层 → 外部客户端

| 模块 | 对外暴露 |
|---|---|
| `human_http` | 渲染友好的 REST 端点 |
| `agent_http` | 机器友好的 REST 端点 |
| `agent_cli` | `chat` 命令，全部支持 `--json` |
| `websocket` | WS 事件流 |
| `shared` | 各通道共用的依赖契约（`AppDeps`）、错误码映射、序列化 |
| `app` | **装配点**：把四个通道挂到同一个 FastAPI 实例上，并托管前端静态文件 |

#### 为什么要有 `shared` 和 `app`

四个通道之间必须互不依赖（S3 契约），但它们需要共同的东西：

- 都要拿到同一组依赖 → `AppDeps` 放 `shared/deps.py`
- 都要用同一种 JSON 形状 → 序列化放 `shared/serializers.py`
- 都要把错误码映射成状态码 → `shared/errors.py`

而"把它们装到一起"这件事本身必须有个地方做。如果放在 `human_http`
里，`human_http` 就要 import `websocket`，S3 立刻失败。

所以装配单独放在 `adapter/app.py`。它不在 S3 的检查列表里，是接入层
唯一允许"看到全部通道"的模块。这和组合根 `wiring.py` 是同一个思路：
装配点必须显式、唯一、名字就叫装配。

---

## 四、层的内部：模块化与弱耦合

### 4.1 模块怎么拆

每层内部按业务域拆，同名域在每层各有一个模块：

| 域 | 领域层 | 应用层 |
|---|---|---|
| identity | `domain/identity` | `application/identity` |
| conversation | `domain/conversation` | `application/conversation` |
| messaging | `domain/messaging` | `application/messaging` |
| richtext | `domain/richtext` | `application/richtext` |
| interaction | `domain/interaction` | `application/interaction` |
| preference | `domain/preference` | `application/preference` |
| presence | `domain/presence` | `application/presence` |

### 4.2 同层模块之间不互相调用

具体体现：

- `domain.messaging` 不能 import `domain.conversation`。它不知道"成员"是什么。
- 应用层的 `send_message` 同时用到两者：先调 `conversation.can_send`，再调
  `messaging.validate_draft`，再调 `MessageStore.append`。
- 跨模块的协作**在上一层完成**，不在同层完成。

好处：改 `conversation` 的权限规则时，`messaging` 的测试完全不受影响。

**唯一例外：`domain/shared`。** 它只放标识符和 `RichContent`，不放规则。

### 4.3 模块的对外接口是 `__init__.py`

模块外只能 import `__init__.py` 里导出的名字，不能
`from chatsrv.domain.richtext.html_filter import ...`。

---

## 五、依赖规则（由工具强制）

| 规则 | 内容 |
|---|---|
| R1 | 领域层不能 import 能力层、应用层、接入层 |
| R2 | 能力接口层不能 import 能力实现层、应用层、接入层 |
| R3 | 能力实现层不能 import 应用层、接入层 |
| R4 | 应用层不能 import 接入层、能力实现层 |
| R5 | 接入层不能 import 能力实现层 |
| R6 | 公共层不能 import 任何业务模块 |
| S1 | 领域层七个模块互相独立 |
| S2 | 应用层七个模块互相独立 |
| S3 | 接入层四个通道互相独立 |
| S4 | 能力层十四个接口互相独立 |

配置在 `server/pyproject.toml` 的 `[tool.importlinter]`，用 `lint-imports` 执行。
CI 和本地 `pytest` 都会跑，**违反即失败**。

### 为什么接口层会 import 领域层

`UserStore.create(user: User)` 里的 `User` 来自 `domain.identity`。这是
**类型引用**，不是逻辑依赖。领域层不 import 能力层，所以没有循环。

### 为什么接入层不 import 组合根

`chatsrv.wiring` 需要 import 所有实现来装配。如果接入层 import 它，
import-linter 会把 `adapter -> wiring -> capability.implementations`
这条传递链算成"接入层依赖能力层实现"，R5 失败。

所以接入层自己声明一个 `AppDeps` Protocol（`adapter/human_http/deps.py`），
组合根构造的对象在结构上满足它。

---

## 六、怎么验证分层是对的

| 层 | 怎么测 | 需要什么 |
|---|---|---|
| 领域层 | 纯单元测试 | 什么都不需要 |
| 能力层（内存实现） | 单元测试 | 无 |
| 能力层（SQLite 实现） | 集成测试 | 临时数据库文件 |
| 应用层 | 单元测试 + 注入内存实现 | 不需要数据库、不需要网络 |
| 接入层 | TestClient / subprocess | 组装一个 `AppDeps` |
| 架构 | `lint-imports` | 无 |

**判据**：把 SQLite 实现换成内存实现，应用层和接入层代码一行不改，
全部测试照样通过。做不到就说明接口没切干净。

---

## 七、常见错误

**在应用层写 SQL。** 应该新增一个能力层接口，在能力层实现。

**在接入层算业务规则。** 比如在 HTTP 处理函数里判断"是不是群主"。
应该调到应用层用例，由领域层的 `can_*` 判定。

**两个领域模块互相 import。** 说明边界划错了。要么把共用部分放进
`domain/shared`（如果只是数据形状），要么把协作提到应用层（如果涉及规则）。

**为了"方便"让上层 import 下层实现。** `import-linter` 会抓住，
不要绕过它。

**往 `common` 里放业务类型。** 只要出现"消息""会话"这类词，就是放错了。
