# 架构与冗余审查（2026-12-06）

## 执行进度（第 1-3 批已完成）

| 批次 | 状态 | 结果 |
|---|---|---|
| 第 1 批：零风险删除 | **已完成** | Rust 净减约 240 行 + 12 条依赖 + 1 表 2 列；Android 减 521 行 + 1 个依赖 |
| 第 2 批：收敛重复 | **已完成** | R2 `as_str` 17 处、R3 序列化复用、R7 构造器、R8 文件名清洗；R1 只做 5 处（见「有意不做」） |
| 第 3 批：Android 组件化 | **已完成** | 对话框替换 10 个、状态块 6 页统一、`isAuthFailureCode` 统一、`ErrorText.friendly()` 合并三份、`runApi` 迁移 22 处中的 21 处（只剩登录页，见「有意不做」） |
| 第 4 批：结构简化 | **暂不做** | 需先补「换实现」测试，否则删完无法证明那层有过价值 |

### 总账

| 仓库 | 提交数 | 文件 | 增 | 删 | 净 |
|---|---:|---:|---:|---:|---:|
| Rust（`e99499c..HEAD`） | 16 | 33 | 253 | 547 | **-294** |
| Android（`8a78a31..HEAD`） | 18 | 27 | 965 | 1502 | **-537** |
| 合计 | 34 | 60 | 1,218 | 2,049 | **-831 行** |

验证：`cargo test --workspace` 29 组全绿、无警告；Android 每轮改动后
`assembleRelease` 通过（共 10 次）；第 1 批另有 511 行纯删除。


第 1 批的提交：`4648870`（死 token 实现）、`1b6a84b`（8 个占位函数 + 2 个死工具）、
`8245935`（`update` / `update_role`）、`79b19ce`（死表/死列）、`c34ef4b`（3 个死字段 + 2 个环境变量）、
`48d1764`（8 条依赖）、`ad93140`（`AppDeps` 死字段 + 再导出）；
Android 仓库 `424df50`（511 行死文件 + navigation 依赖）。

---

对象（简化前基线）：Rust 后端 22,135 行（8 crate）、Android 12,996 行（42 文件）。
方法：脚本量化 → 三路并行人工审查（Rust 结构 / Rust 重复与死代码 / Android）→ 逐条复核。

**结论**：**层数合适，过重的是「接口层的实现数量比」和几类机械复制。**

- 领域层（4,004 行、199 个测试、不碰 I/O）是全仓库最值钱的部分，不要动。
- 过重的是：**15 个 capability trait，每个只有 1 份实现**（唯一替身是 `FakeStore`，13 个方法里 12 个返回 `Ok(())`）。
- 冗余集中在：**枚举→字符串手写 match（20 处）**、**权限前置（15 处）**、**序列化三份**、**Android 的 catch 阶梯（21 组）与对话框（18 个）**。
- 死代码约 200 行（含 4 个依赖、1 张表、2 个列），Android 侧另有 511 行死文件。

---

## 一、度量（本轮实测）

### Rust

| 指标 | 值 |
|---|---|
| crate 数 / 依赖方向 | 8 个；`common ← domain ← capability ← store/application ← http ← chatsrv` |
| capability trait 数 | **15** |
| 每个 trait 的实现数 | **全部 1 份**（+ `FakeStore` 1 个测试替身） |
| 应用层用例结构体 | **57**（含 `pub fn new` 48 个，构造器合计约 356 行） |
| `AppDeps` 字段 | **66**（`deps.rs` 114 行） |
| 组合根装配 | `chatsrv/lib.rs` 276 行，其中约 181 行是 `Arc::new(Xxx::new(...))` |
| `Arc<dyn ...>` 出现 | **255 次** |
| `#[async_trait]` | 27 处（66 个 async 方法 → 163 处调用点各一次堆分配） |
| routes | 1,476 行 / 49 个 handler；45 处结尾是同一句 `Err(e) => Err(into_response(e))` |

### Android

| 指标 | 值 |
|---|---|
| 文件 / 行数 | 42 / 12,996（注释 3,124 行，内嵌 JS/CSS 原始字符串 937 行，**真正 Kotlin 逻辑约 6,865 行**） |
| ViewModel | 12 个；`_state.update` 共 **199 次**；10 个 UiState 共 92 字段 |
| `@Composable` | 50 个（页面级 12 个，其中 `Diagnostics` 是死的） |
| 重复的 `catch` 阶梯 | 21 组（`isAuthError` 判断点 26 处、`onAuthFailed` 出现 47 次） |
| `AlertDialog` | 18 个，实际只有 2 种形状 |

---

## 二、结构判断：哪些必要、哪些过重

### 2.1 capability 层：15 个 trait / 15 份实现 / 0 个替身

`layers.md` 的理论是「上层只依赖接口，换存储上层不动」。但事实是：

- `docs/rust-migration.md:74` 明确写了**不实现内存版**（怕两套行为分叉）；
- `layers.md` 的验收判据（「换成内存实现测试照样过」）文档自己承认没验证过；
- 唯一的替身 `FakeStore`（`chat-application/src/shared.rs:107`）服务的 4 个测试只测 `shared.rs` 里 4 个辅助函数，13 个方法里 12 个直接 `Ok(())`；
- `Clock` / `IdGenerator` 的文档说「为了测试能控制时间」，但全仓库**没有 `FakeClock`，没有 `FakeIdGenerator`**。

**判断**：12 个 store trait 是纯间接层，删掉可省 **约 560 行**，而 **163 个调用点一行不用改**（`self.users.get_by_id(&id)` 在具体类型上照样编译）。

### 2.2 应用层「一个用例一个结构体」：一半值、一半是税

57 个用例里约 38 个有真实编排（`ListConversations` 90 行聚合、`DispatchAction` 120 行），9 个是纯转发（`ListPreferences` / `Logout` / `WhoAmI` / `PrepareRichMessage` 等，每个 3-6 行）。

**判断**：**保留有编排的，删掉纯转发的**；构造器 356 行 + `AppDeps` 66 字段 + 装配 181 行是「每加一个用例要改 4 处」的根源。整体简化为「一个 `Deps` 结构 + 自由函数」可省 **300~700 行**（区间取决于愿意损失多少「构造器里声明依赖」的可读性）。

### 2.3 crate 数量：8 → 7 有明显的，8 → 4 不值得

- **值得**：删 `chat-capability`（trait 走后，它只剩 `EventBus`，挪进 application；`BroadcastEventBus` 挪进 http——它本来就该在接入层）。
- **不值得**：合并 `chat-common` 进 `chat-domain`（省 0 行，但把 `env::var` / `fs` 带进「纯逻辑」crate，domain 的 199 个测试之所以是毫秒级就是因为里面没有 I/O）。
- **不值得**：继续拆 crate 强制「同层不互调」（会从 8 涨到 30+ 个编译单元）。

### 2.4 文档与代码不一致（顺手修的）

`layers.md` 自称唯一真值来源，但已有 6 处对不上：`ProactiveStore` 不存在、`ConnectionRegistry` 不是 trait、`EventBus` 实现在 capability 里、`chatsrv` 依赖漏写、`protocol.md` 列 25 个用例而代码 57 个、`PrepareRichMessage` 签名不符。

---

## 三、重复清单（按收益排序）

| # | 重复 | 位置 | 现状 | 净省 |
|---|---|---|---|---|
| R1 | **权限前置 15 处** | `conversation/services.rs` 9 处、`messaging/services.rs` 3 处、`presence`、`interaction` 2 处 | 每处都是「取 membership → 判 can_xxx → 403」。**收敛函数 `require_membership` 已经写好且再导出到 crate 根，但生产 0 调用** | ≈40 行；「你不在这个会话里」从 10 份变 1 份 |
| R2 | **枚举→字符串手写 match 20 处** | `MemberRole` 7 份、`Visibility`/`HistoryVisibility` 各 3 份、`MessageKind`/`StateScope`/`ConversationKind` 各 2 份 | `as_str()` 早就存在（`user_store.rs:129` 已在用），只是这些地方没跟上 | ≈80 行 |
| R3 | **序列化三份** | 好友申请：`serializers.rs:154` vs `payloads.rs:150`（手抄）；消息状态：三处、字段名还不一致（`data` vs `state`）；富消息 action：两处、`prepare` 少返回 `extra` | routes 里已有正确写法，`payloads.rs` 是没跟上的副本 | ≈25 行 + 消掉不一致 |
| R4 | **Android 的 catch 阶梯 21 组** | 8 个 ViewModel | 每组 3 个 catch + 一句 `if (e.isAuthError) onAuthFailed()`；`"连不上服务器：…"` 重复 13 次 | ≈75 行；认证失败判定从 2 套变 1 套 |
| R5 | **Android 对话框 18 个** | `GroupDetailScreen` 8 个、`AgentsScreen` 4 个、其余 6 个 | 只有「确认 / 提示」两种形状 | ≈135 行 |
| R6 | **Android 加载/错误/空态 6 套** | 6 个 Screen | 「错误 + 重试」5 处、空态 5 处（其中 2 处已各自写了本地组件，说明作者也认为该抽） | ≈130 行 |
| R7 | **构造器/字面量重复** | `Membership{…}` 7 份、`Conversation{…}` 2 份、`MessageView` 构建 2 份、注册/建 agent 的 5 步校验 2 份 | 缺 `Membership::active()` / `Conversation::group()` 之类的构造器 | ≈75 行 |
| R8 | **文件名清洗与图片魔数各 2 份** | `domain/attachment/filename.rs` vs `application/attachment/services.rs`（规则冲突：120 vs 200、`image` vs `file`）；`domain/attachment/rules.rs` vs `cli/bridge.rs` | CLI 已依赖 domain 却抄了一遍魔数 | ≈50 行 |
| R9 | **golden 测试 `load()` 10 份** | `chat-domain/tests/golden_*.rs` | 逐字相同，可进 `tests/common/mod.rs` | ≈100 行（仅测试） |

---

## 四、死代码清单

| # | 对象 | 证据 | 可删 |
|---|---|---|---|
| X1 | `domain/identity/tokens.rs` 的 `new_raw_token` / `hash_token` | 生产 0 引用、只被自身测试用；活的是 `store-sqlite/token_store.rs` 那份。**连带 `chat-domain` 的 4 个依赖（getrandom/base64/hex/sha2）只为它存在** | 52 行 + 4 依赖 |
| X2 | `serializers.rs` 的 `message_state_to_json`、`ts()` | 生产 0、测试 0 | 12 行 |
| X3 | 4 处 `#[allow(dead_code)]` 占位函数 | `message.rs:318`、`identity.rs:346`、`commands.rs:771/775` | 20 行 |
| X4 | `app.rs:66` `test_config` | 生产 0、测试 0 | 16 行 |
| X5 | `database.rs` 的 `begin_immediate`、`not_found` | 生产 0、测试 0 | 14 行 |
| X6 | `ConversationStore::update`（0 引用）、`update_role`（只剩 1 个测试） | grep 确认 | 90 行（trait+impl+FakeStore） |
| X7 | 领域层无生产调用的函数：`can_configure_agent`(33 行)、`next_seq_value`、`effective_scope`、`is_forbidden_value`、`has_event_handler`、`ConversationHide::hides` | 只在测试/golden 里出现 | 约 55 行可直接删，65 行应「改成被调用」 |
| X8 | 死字段/配置：`TokenScope.all_conversations` / `conversation_ids`、`Config.agent_token_ttl_seconds`、`Limits.inline_image_bytes`、`TokenRecord.last_used_at`（只读不写） | 逐个 grep | 12 行 + 2 个环境变量 |
| X9 | 死表 `agent_proactive_policies`（只有 DDL + 测试表名清单，全仓 0 查询）、死列 `messages.deleted_at`、`tokens.last_used_at` | grep | 15 行 |
| X10 | 未使用依赖 12 条 | `chat-adapter-cli` 的 `chat-common`/`chat-domain`/`serde`；`chat-common` 的 `serde`/`tracing`；`chat-capability`/`chat-store-sqlite` 的 `serde`；`chat-application` 的 `tracing` | 12 行 Cargo + 依赖树 |
| X11 | `AppDeps.clock` / `AppDeps.ids`（0 读取）、`chat-adapter-http` 的 3 个 dev-dependencies（无 `tests/` 目录） | grep | 8 行 + 3 依赖 |
| X12 | Android `ui/diagnostics/` 两个文件 | `RootScreen`/`MainActivity` 均无引用 | **511 行** |
| X13 | Android `Models.kt:389` `asStringOrNull`、`ChatApi.kt:537` `imageUrl`、`navigation-compose` 依赖（0 使用）、`ConversationListScreen:259-275` 被否决方案的 KDoc | grep | 24 行 + 1 依赖 |

**总计可清理约 645 行 Rust（3%）+ 511 行 Android 死文件 + 565 行 Android 重构空间。**

---

## 五、建议执行的批次

### 第 1 批：零风险删除（约 1 人日）

X1–X6、X9–X13。全部有「生产 0 引用」证据，编译器可验证。
**收益**：Rust 约 200 行 + 12 条依赖 + 1 表 2 列；Android 511 行 + 2 个死函数 + 1 个死依赖。

### 第 2 批：收敛重复（Rust）

**已完成**：

| 项 | 提交 | 结果 |
|---|---|---|
| R1 权限前置（`can_read` 那 5 处） | `448f43d` | 改成调 `require_membership`，错误文案从 5 份变 1 份 |
| R2 枚举 → 字符串 | `ac840d0` | 17 处改 `as_str()`；给 `ConversationKind`/`Visibility`/`HistoryVisibility` 补了 `as_str` |
| R3 序列化复用 | `4e780ac` | `friend.request_received` 不再手抄字段；`prepare` 复用 `rich_to_json`（顺带补上漏掉的 `extra`） |
| R7 构造器 | `fe3c5df` | `Conversation::new_group/new_direct`、`Membership::active`，替换 2 + 7 处字面量 |
| R8 文件名清洗 | `e9cab22` | 删掉 application 那份实现（规则和 domain 版冲突），统一调 domain |

**未做（有意）**：

- **R1 剩下的 10 处 `can_xxx`**：每处要带上自己的错误码和文案
  （`conv.cannot_invite` / `cannot_kick` / `cannot_dissolve` / `cannot_rename` /
  `cannot_set_role` / `cannot_send`），收敛函数的参数会比原来那段代码还长
  （实测帮手的签名是 6 个参数），净省行数为负。**结论：这 10 处保持原样，
  只把「同一句文案写两遍」的地方留给下一轮清理。**
- **R8 的 CLI 图片魔数**：CLI 判断图片类型用的是自己的 18 行魔数表。复用它需要
  给 CLI 重新加回 `chat-domain` 依赖——那会把整个领域层（含 ammonia、argon2）
  编进一个只发 HTTP 请求的客户端二进制。**结论：保留 CLI 自己那份，
  它只做「按字节猜 Content-Type」，和领域层的「校验声明类型与字节是否一致」
  是两件事，不算重复。**

### 第 3 批：Android 组件化（约 3 人日）

R4 `runApi`（先只改 3 个「无并发保护」的 ViewModel）、R5 对话框、R6 状态块、`SectionCard` 合并。
**收益**：约 400 行；把「token 失效怎么办」从 21 处收成 1 处。
**风险**：中。`ConversationListViewModel` 的 `refreshSeq` / `pendingHidden`、`ChatViewModel` 的发送路径**必须保留**，不能被 `runApi` 吞掉。

### 第 4 批：结构简化（可选，约 4 人日）

删 capability 的 12 个 store trait + 删 `chat-capability` crate（8→7）。
**收益**：约 690 行；每请求少一层间接。
**代价**：应用层可直接 `use sqlx`，R3 的编译期强制退化为 review。
**前置**：先补一个「换实现」测试（哪怕是 `InMemoryUserStore` 只实现 user 部分），否则删完之后就再也没法证明这层有过价值。

### 不建议做

- 合并 `chat-common` 进 `chat-domain`（省 0 行，破坏「无 I/O」性质）。
- 拆 Android Gradle 模块（歧义：`data` 已经依赖 `ui`；6,865 行的量级拆完更慢）。
- 引入 Navigation Compose（依赖已在但 0 使用，正确动作是删依赖；`ConversationSummary` 不可序列化）。
- 加 Repository / UseCase 层（`domain` 现在就是空的，加一层纯转发）。
- 把 `ChatApi` 换成 Retrofit（现在是 1-3 行/接口的路由表，换了会丢掉 `JsonObject` 的灵活性）。
- 删 `EventBus` trait（应用层不能知道 WebSocket 存在，这个 trait 是必要的）。
- 把 12 个 `SqliteXxxStore` 合并成一个大 store（会造出 2,900 行 god object）。

---

## 六、复核记录

本轮我逐条验证过的（其余来自三路审查，已标注证据）：

| 结论 | 验证方式 |
|---|---|
| 15 个 trait、每个 1 份实现 | 脚本统计 `impl X for Y`，每个 trait 命中 1 次 |
| `chat-adapter-http` 的 3 个 dev-dependencies 是死的 | 该 crate 无 `tests/` 目录、`src/` 内 0 处引用 |
| `ConversationStore::update` 零调用 | 全仓 grep `.update(&conversation)` 无命中 |
| `update_role` 只剩 1 个测试调用 | grep 仅 `conversation_store.rs:590` |
| `agent_proactive_policies` 只有 DDL | grep 仅 `database.rs:147,345` |
| domain 的 token 生成是死的 | grep：`new_raw_token`/`hash_token` 只在该文件测试里；`chat-domain/Cargo.toml` 确含 getrandom/base64/hex/sha2 |
| `TokenScope` 两个字段没人读 | grep 仅默认值 + 一个测试断言 |
| `require_membership` 生产 0 调用 | grep 仅 `shared.rs`（定义/内部）+ `lib.rs` 再导出 |
| Android `Diagnostics` 是死文件 | grep 只有自身引用 |
| `navigation-compose` 0 使用 | 依赖存在，代码里只有一句注释 |
| `ChatApi` 返回 `ui.server.TestResult` | 6 处全限定名引用（`ChatApi.kt:52,59,61,66,70,74`） |
