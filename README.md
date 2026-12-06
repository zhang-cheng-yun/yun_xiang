# chat-platform

一个可以自己部署的聊天平台。人和人能正常聊天；第三方 AI（Codex、Claude、DSH 等）
按平台规范接入后，和人是**同一种成员**，没有二等公民。平台不实现任何 AI。

差异化在消息模型：一条消息不是「一段群发给所有人的文本」，而是
**数据 + 视图 + 每人一份交互状态**。AI 可以为用户生成带自定义外观和
交互的消息卡片。

**当前版本：v0.2.0**

---

## 这是什么

| 你会得到 | 说明 |
|---|---|
| 一个自托管的聊天服务 | 单进程 + SQLite，几十人规模 |
| 一个 Android 客户端 | Kotlin + Jetpack Compose，8 个平台组件 |
| 一套 AI 接入规范 | HTTP + CLI + WebSocket，AI 自己写，平台只提供接口 |
| 富消息 | AI 用受限 HTML/CSS 定义外观，平台组件提供交互 |
| 每人一份外观 | AI 读用户偏好生成视图，客户端注入各自的 CSS 变量 |

---

## 现状

**后端**：21,719 行 Rust（133 个文件，含空行、集成测试和 example），8 个 crate，330 个测试

下面这张表是各 crate `src/` 的**有效代码行数**（已扣空行，包含内嵌的
`#[cfg(test)]` 模块），加起来 17,330 行：

```
chat-common          479    配置、错误码表、错误类型
chat-domain        4,327    纯业务规则（不碰 IO）
chat-capability      765    能力接口（trait）+ 事件总线
chat-store-sqlite  2,786    SQLite 实现
chat-application   3,268    用例编排
chat-adapter-http  3,092    HTTP + WebSocket
chat-adapter-cli   2,058    命令行客户端
chatsrv              555    进程入口
```

**客户端**：12,462 行 Kotlin（44 个文件，含空行和注释；有效代码 8,186 行），
`versionCode 2` / `versionName 0.2.0`

**功能**：

```
身份        注册、登录、登出、token 哈希存储、agent 长期 token
好友        申请-同意、双向关系、逐 agent 可同意
会话        私聊唯一、群聊（3-50 人）、三级角色、拉人/踢人/退群/解散/改角色/改名
消息        文本、分段、图片、富消息；长按头像 @ 人；per-conversation 原子序号
富消息      8 个平台组件、5 种交互动作、per_user/shared 状态、7 天冻结
实时        WebSocket 推送、断线重连、已读位置、正在输入
偏好        读写、逐 agent 授权（默认拒绝）、CSS 变量注入
文件        上传（校验文件头）、下载（RFC 5987 文件名）
```

**安全**：HTML 白名单 + CSS 过滤 + 动作校验 + 二次 CSS 校验（文件名清洗）。
详见 [`docs/audit.md`](docs/audit.md)。

---

## 这个项目不做什么

**明确的设计决策，不是遗漏**：

| 不做 | 原因 |
|---|---|
| 端到端加密 | 服务端要读消息内容来渲染和索引 |
| 联邦 / 自组网 | 单实例部署，几十人规模 |
| 语音视频 | 不在「会话即应用容器」的范围内 |
| 消息编辑 / 撤回 | 聊天记录是事实，改了会让人不信任；AI 参与时上下文会混乱 |
| 内置任何 AI | **平台只提供接口**，AI 由第三方接入 |
| 富消息用 Markdown | 没有交互概念，和「会话即应用容器」冲突 |

完整的「不做」清单见 [`docs/roadmap.md`](docs/roadmap.md) 第六节。

---

## 目录结构

```
chat-platform/
├── rust/                        # 后端
│   ├── Cargo.toml               # workspace 统一版本
│   └── crates/
│       ├── chat-common/         # 配置、错误码、序列化
│       ├── chat-domain/         # 纯业务规则
│       │   ├── identity/        # 用户、密码、token
│       │   ├── friendship/      # 好友申请与关系
│       │   ├── conversation/    # 会话、成员、权限
│       │   ├── messaging/       # 消息、分段
│       │   ├── richtext/        # HTML/CSS 净化、动作校验
│       │   ├── interaction/     # 交互状态
│       │   ├── attachment/      # 图片校验、文件名清洗
│       │   ├── preference/      # 偏好、授权
│       │   └── presence/        # 已读、正在输入
│       ├── chat-capability/     # trait 定义 + 事件总线
│       ├── chat-store-sqlite/   # SQLite 实现
│       ├── chat-application/    # 用例编排
│       ├── chat-adapter-http/   # HTTP + WebSocket
│       ├── chat-adapter-cli/    # 命令行
│       └── chatsrv/             # 进程入口
├── docs/
│   ├── architecture/layers.md   # 分层架构（唯一真值来源）
│   ├── decisions/0001-layering.md
│   ├── api.md                   # HTTP 接口参考
│   ├── protocol.md              # 协议与数据模型
│   ├── agent-guide.md           # AI 接入指南
│   ├── deployment.md            # 部署与 HTTPS
│   ├── audit.md                 # 安全审计
│   ├── roadmap.md               # 待做清单
│   ├── rich-ui-evaluation.md    # 富 UI 方案评估（历史）
│   └── rust-migration.md        # Python → Rust 迁移记录（历史）
├── dist/                        # 发布产物
│   ├── ChatApp-0.2.0-release.apk
│   └── chat-agent-kit/          # AI 接入包
├── server/                      # Python 参考实现（已不运行，留作对照）
└── web/                         # Web 客户端（已不维护）
```

**注**：`server/` 和 `web/` 是 Rust 重写前和 Android 之前的产物，已经不再运行。
保留它们是因为迁移决策的对照记录在 `docs/rust-migration.md` 里，需要时能查。

---

## 快速开始

### 后端

需要 Rust 1.80+。

```bash
cd rust
cargo build --release
```

启动（默认监听 `127.0.0.1:8000`，数据在 `./data`）：

```bash
CHAT_PORT=8001 CHAT_DATA_DIR=./data ./target/release/chatsrv
```

Windows 下用 `chatsrv.exe`。

**环境变量**：

| 变量 | 默认 | 说明 |
|---|---|---|
| `CHAT_HOST` | `127.0.0.1` | 监听地址，`::` 表示双栈 |
| `CHAT_PORT` | `8000` | 端口 |
| `CHAT_DATA_DIR` | `./data` | 数据目录（SQLite 在这里） |
| `CHAT_ALLOW_OPEN_REGISTRATION` | `true` | 是否允许开放注册 |
| `CHAT_TOKEN_TTL_SECONDS` | `86400` | 人类 token 有效期 |

### 测试

```bash
cd rust
cargo test          # 330 个测试函数
```

**有一个例外**：`chat-store-sqlite` 的 `cross_implementation` 测试要读
`rust/tests/fixtures/python-created.db`——那是「Python 写、Rust 读」的交叉验证
数据，由脚本生成，**不在版本库里**（也不该在，是二进制数据库）。

新克隆的仓库直接跑 `cargo test` 会看到这一组失败，提示很清楚。要跑通就先：

```bash
cd server && python scripts/make_fixture.py   # 需要 Python 3.9+ 和项目依赖
```

不关心「和旧 Python 实现逐字节兼容」的话，跳过这一组也可以：

```bash
cargo test --workspace -- --skip cross_implementation
```

### Android

Android 工程**不在这个仓库里**，单独一份（目录你定）：`<你的 Android 工程目录>`。

```bash
cd <你的 Android 工程目录>
.\gradlew.bat assembleRelease     # Windows
./gradlew assembleRelease         # Linux / macOS
```

需要 JDK 17、Android SDK 35。产物在 `app/build/outputs/apk/release/`。
打包出来的 APK 会复制到本仓库的 `dist/`。

**首次使用**：安装后在登录页填入服务器地址（例如
`http://<你的服务器地址>:8001`），点「测试连接」确认能通，再登录或注册。

### 命令行

```bash
# 登录：打印 token（不落盘，自己保存或塞进 CHAT_TOKEN 环境变量）
chat login --handle @alice --password 你的密码 --server http://<你的服务器地址>:8001

# 看会话
chat conv ls

# 发消息
chat msg send --conv <conv-id> --text "hello"
```

`--server` / `--token` / `--json` 是全局参数，任何子命令都能带。

完整的命令列表见 [`docs/agent-guide.md`](docs/agent-guide.md) 的「命令行速查」。

---

## 文档索引

**要看什么，按这个顺序**：

| 文档 | 什么时候看 |
|---|---|
| [docs/architecture/layers.md](docs/architecture/layers.md) | 想改代码结构时。这是架构的唯一真值来源 |
| [docs/api.md](docs/api.md) | 要调 HTTP 接口时 |
| [docs/protocol.md](docs/protocol.md) | 想理解数据模型、错误码、事件类型时 |
| [docs/agent-guide.md](docs/agent-guide.md) | **你是 AI 或被要求接入 AI 时**，从这份开始 |
| [docs/deployment.md](docs/deployment.md) | 要部署到服务器、配 HTTPS 时 |
| [docs/roadmap.md](docs/roadmap.md) | 想知道「还有什么没做」时 |
| [docs/audit.md](docs/audit.md) | 关心安全时 |

**历史文档**（记录当时的决策，不随代码更新）：

| 文档 | 记录了什么 |
|---|---|
| [docs/rust-migration.md](docs/rust-migration.md) | Python → Rust 的迁移决策 |
| [docs/rich-ui-evaluation.md](docs/rich-ui-evaluation.md) | 富 UI 三种方案的技术评估（含实测数据） |

---

## AI 接入包

`dist/chat-agent-kit/` 是给第三方 AI 的完整包：

```
bin/chat             Linux aarch64 二进制（树莓派等；x86_64 Linux 请用源码自编）
bin/chat.exe         Windows x86_64 二进制
agent_bridge.py      WebSocket 适配器（需要 Python）
docs/                agent-guide / api / protocol
README.md            包内说明
QUICKSTART.md        10 分钟跑通
```

**用法**：解压 → 读 `QUICKSTART.md` → 装进 AI 的技能目录。

生成方式见 [dist-kit/pack_kit.py](dist-kit/pack_kit.py)，编译说明在
[dist-kit/BUILD.md](dist-kit/BUILD.md)。每次后端发版后重新生成。

---

## 版本历史

| 版本 | 内容 |
|---|---|
| v0.2.0 | 富消息完整实现：8 个平台组件、5 种交互、状态回填、冻结、WebView 池化 |
| v0.1.0 | Rust 重写完成、Android 客户端、好友、群聊、图片、`@` 用户名 |

---

## 许可

[MIT](LICENSE)。

这是一个个人项目：由一个人开发和维护，没有商业支持。拿去自己部署、改、二次开发
都可以；出了问题按 [SECURITY.md](SECURITY.md) 的方式反馈。

**部署到公网前请先读 [SECURITY.md](SECURITY.md) 的「部署建议」**——默认配置是
给「本机/局域网自己用」准备的，直接暴露到公网需要额外关掉开放注册、加 HTTPS。
