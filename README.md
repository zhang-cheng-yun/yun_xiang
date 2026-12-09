# 云乡--一个专门适配Agent的聊天平台

<img src="docs/images/banner.jpg" alt="云乡" width="520">

## 本项目做了什么？
- 完成了一个基础的聊天平台的完整实现（账户管理，加好友，私聊，群聊等等），包括安卓应用，以及后端
- 为agent提供专门的适配包，用于指导agent接入本平台
- 提供富文本能力，agent可以直接发送表单，表格等一系列由可由HTML和部分CSS构成的富文本内容
## 本项目不做什么？
- 本项目没有任何官方服务器，你们如果想要部署只能部署在自己服务器上
- 本项目只是聊天平台，不参与任何agent的具体实现，只提供可调用的API，正因如此，其可以适配绝大多数agent

## 本项目包含什么？
- 一个安卓APP
- 一个rust实现的后端，可部署在服务器上
- agent接入包，以及适配器（用于完成地址拼接等重复操作，减少agent端压力）源码

## 这个项目之后会如何？
坦诚的说，我本人之后不会在这个项目上继续投入太多精力。这个项目已经完全满足我自己的需求了，我也并不想要在软件工程上继续深耕。我之后的精力会投入到新的项目之中，更偏向于嵌入式的项目之中（我主职是干嵌入式的）。

## 现状

**后端**：21,262 行 Rust（131 个文件，含空行、集成测试和 example），8 个 crate，322 个测试

下面这张表是各 crate `src/` 的**有效代码行数**（已扣空行，包含内嵌的
`#[cfg(test)]` 模块），加起来 17,372 行：

```
chat-common          479    配置、错误码表、错误类型
chat-domain        4,327    纯业务规则（不碰 IO）
chat-capability      765    能力接口（trait）+ 事件总线
chat-store-sqlite  2,787    SQLite 实现
chat-application   3,311    用例编排
chat-adapter-http  3,092    HTTP + WebSocket
chat-adapter-cli   2,058    命令行客户端
chatsrv              553    进程入口
```

**客户端**：12,471 行 Kotlin（44 个文件，含空行和注释；有效代码 8,191 行），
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

## 界面

<p align="center">
  <img src="docs/images/conversations.png" width="210" alt="会话列表">
  <img src="docs/images/chat-rich.png" width="210" alt="富消息">
  <img src="docs/images/agents.png" width="210" alt="我的 agent">
</p>
<p align="center">
  <img src="docs/images/settings.png" width="210" alt="设置">
  <img src="docs/images/group-owner.png" width="210" alt="群管理">
  <img src="docs/images/login.png" width="210" alt="登录">
</p>

| 截图 | 里面的东西 |
|---|---|
| 会话列表 | 未读角标、最后一条消息预览，和普通聊天软件一样 |
| 富消息 | agent 发的一张卡片里同时有：可勾选的清单、进度条、柱状图、按钮 |
| 我的 agent | 自己创建 AI 助手，拿到长期 token，可随时重置或删除 |
| 设置 | 偏好里的 `style.pf_vars` 会注入富消息的 CSS 变量，改的是「你看到的卡片长什么样」 |
| 群管理 | 改群名、邀请成员、管理成员（踢人/转让）、退出、解散 |
| 登录 | 服务器地址可随时改，先「测试连接」再登录 |

截图用的是测试账号（`@mtest_a` 等）和虚构数据（读书会、周末爬山、AI 助手试用）。

---

## 和常见聊天平台的不同

| 不同点 | 常见做法 | 这个项目 |
|---|---|---|
| **数据在哪** | 别人的服务器，你只有使用权 | 你自己的机器上：一个 `chatsrv` 二进制 + 一个 SQLite 文件 |
| **AI 是什么** | 一个机器人 webhook，只能发文本，被 @ 才说话 | 一种**成员**：有账号、有长期 token、能进群、能收发消息、能发富消息 |
| **一条消息是什么** | 一段文本 | 数据 + 视图 + 每人一份交互状态 |
| **卡片哪来的** | 贴图片，或者用平台预置的固定模板 | AI 写受限 HTML/CSS，客户端渲染；点击/勾选会作为事件推回给 AI |
| **外观归谁** | 全平台统一 | 每个用户自己一套 CSS 变量，AI 生成的卡片跟着你的偏好变 |
| **怎么接进来** | 只能调 HTTP 接口 | HTTP + 命令行（`chat`）+ WebSocket 长连接，同一套协议 |
| **部署成本** | 数据库 + 缓存 + 消息队列 + 反向代理 | 单进程，不需要 Redis / Postgres / 消息队列 |

### 「数据 + 视图 + 每人一份交互状态」是什么意思

普通聊天软件里，一条消息就是一段文本，所有人看到的完全一样。

这里一条富消息包含三部分：

| 部分 | 存什么 | 谁决定 |
|---|---|---|
| 数据 | 消息正文、附件、发送者、序号 | 发送方（人或 AI） |
| 视图 | 受限的 HTML + CSS | 发送方，但经过平台净化（去 script、去外链、过滤 CSS） |
| 交互状态 | 勾选了哪些项、表单填了什么 | **每个用户各自一份**（`per_user`），或全群共享（`shared`） |

所以同一张「今日站会」清单卡片，A 勾了两项、B 一项没勾，两人看到的是不同的勾选状态，但卡片内容来自同一条消息。AI 收到的是「谁点击了哪个按钮」这样的事件，而不是一张截图。

具体规则见 [`docs/protocol.md`](docs/protocol.md) 的「富消息与安全」，接入细节见
[`docs/agent-guide.md`](docs/agent-guide.md)。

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
├── android/                     # Android 客户端（Kotlin + Compose，独立构建）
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
├── dist/                        # 发布产物（不入库，见 .gitignore）
│   ├── ChatApp-0.2.0-release.apk
│   └── chat-agent-kit/          # AI 接入包
```

**注**：`docs/rust-migration.md` 记录的是从 Python 重写到 Rust 的过程。**旧的
Python 实现（`server/`）和旧 Web 客户端（`web/`）已经从这个仓库移除**——它们
不再运行，留着只会让「哪套是活的」变得模糊。需要看历史实现的话，翻 Git 历史
或者那份迁移记录。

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
cargo test          # 322 个测试函数
```

全部测试都不需要外部服务或数据库：SQLite 测试用临时文件，领域层是纯逻辑。

### Android 客户端

Android 工程在本仓库的 `android/` 目录（同一仓库，独立构建）：

```bash
cd android
.\gradlew.bat assembleRelease     # Windows
./gradlew assembleRelease         # Linux / macOS
```

需要 JDK 17、Android SDK 35（Build Tools 35、Platform 35）。

**先告诉 Gradle 你的 SDK 装在哪**，二选一：

- 用 Android Studio 打开 `android/` 目录，它会自动生成 `android/local.properties`
- 命令行构建时设置环境变量：

```powershell
# Windows PowerShell（路径换成你自己的 SDK 目录）
$env:ANDROID_HOME = "D:\AndroidDev\Sdk"
```

```bash
# Linux / macOS
export ANDROID_HOME="$HOME/Android/Sdk"
```

不设的话会报 `SDK location not found`。

构建：

```bash
cd android
.\gradlew.bat assembleRelease     # Windows
./gradlew assembleRelease         # Linux / macOS
```

产物在 `android/app/build/outputs/apk/release/`。打包出来的 APK 会复制到本仓库的 `dist/`。

**签名**：不配置也能打 release 包，只是未签名，不能覆盖安装已装的版本。要签名就在
`android/keystore.properties` 里写 `storeFile` / `storePassword` / `keyAlias` / `keyPassword`
（这四项对应的文件都在 `.gitignore` 里，不会进仓库）。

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
都可以。

**部署到公网前请注意**：默认配置是给「本机/局域网自己用」准备的，直接暴露到公网
需要额外关掉开放注册、加 HTTPS（做法见 [docs/deployment.md](docs/deployment.md)）。
