# chat-platform

一个可以自己部署的聊天平台。人和人能正常聊天；第三方 AI（Codex、DSH 等）
按平台规范接入后，和人是**同一种成员**，没有二等公民。平台不实现任何 AI。

差异化在消息模型：一条消息不是"一段群发给所有人的文本"，而是
**数据 + 视图 + 每人一份交互状态**。AI 可以为用户生成带自定义外观和
交互的消息卡片。

## 当前状态

- **阶段 0（骨架与层契约）已完成**：四层结构、14 个能力接口、
  公共层、组合根、最小 HTTP 服务、架构测试。
- **阶段 1（身份）已完成**：注册、登录、登出、当前用户；
  密码用 argon2 哈希、token 只存哈希；内存与 SQLite 两套实现
  通过同一套测试。
- **阶段 2（会话与成员）已完成**：私聊唯一、群聊、三级角色、
  拉人/踢人/退群/解散/改角色；退群后只读。
- **阶段 3（消息与实时）已完成**：文本与分段消息、per-conversation
  原子序号、历史分页、WebSocket 实时推送。真实服务器上验证过
  "两个客户端同时收到推送"。
- **阶段 4（Web GUI）已完成**：登录/注册、会话列表、消息列表、
  输入框、WebSocket 自动重连、分段逐句播放。前端不依赖构建步骤：
  Vue 的 ESM 文件放在 `web/vendor/`，页面用 importmap 引用。
- **阶段 5（富消息）已完成**：HTML 白名单、CSS 过滤、动作校验；
  服务端在入库前净化；客户端用 Shadow DOM 渲染；`checklist`、
  `button`、`table`、`form` 四个组件可用。50 个安全测试 + 真实服务器
  端到端验证。
- **阶段 6（交互与状态）已完成**：富消息勾选/填写持久化、
  `per_user` 与 `shared` 两种作用域、冻结判定、动作事件通过
  WebSocket 推给 AI；CLI 加 `chat state set`。
- **阶段 7（偏好与在线状态）已完成**：偏好读写、逐 agent 授权
  （默认拒绝）、用户自建 agent 并拿长期 token、已读位置（只前进
  不后退）、"正在输入"；客户端把偏好里的 `style.pf_vars` 注入
  富消息的 Shadow DOM，实现「一份 HTML/CSS，每人一份外观」。
- **阶段 8（剩余组件）已完成**：`pf-tabs`/`pf-tab`、`pf-progress`、
  `pf-image`、`pf-chart` 用 Web Components 实现；图表由平台用固定
  逻辑画 SVG，不接受 AI 提供的 SVG。

**阶段 0–8 全部完成。** 之后又补了四块：

- **好友系统**：申请-同意流程、双向关系、逐 agent 可同意（AI 用自己的
  token 同意，等同于所有者同意）。新建私聊要求好友，已有私聊不受影响。
- **图片消息**：独立的消息类型（不是富消息），上传走原始字节，只接受
  PNG/JPEG/GIF/WebP，校验文件头而不是只信 `Content-Type`。
- **`@` 用户名**：存储里是 `test`，显示、加好友、查人一律写 `@test`。
  这样用户名和显示名在输入上就能区分。
- **CLI 补齐**：`chat friend *` 七个命令、`chat file upload`、
  `chat msg send --image`。

当前：**363 个测试通过**，**10 条架构契约全绿**。

## 这个项目要做什么

| 你会得到 | 说明 |
|---|---|
| 一个自托管的聊天服务 | 单进程 + SQLite，几十人规模 |
| 一个 Web 客户端 | Vue 3，浏览器打开就能用 |
| 一套 AI 接入规范 | 命令行 + HTTP，AI 自己写，平台只提供接口 |
| 富消息 | AI 用受限 HTML/CSS 定义外观，平台组件提供交互 |
| 每人一份外观 | AI 读用户偏好生成视图，客户端注入各自的变量 |

## 这个项目不做什么

端到端加密、联邦、自组网、语音视频、消息编辑撤回、Android 客户端
（第一阶段）、内置任何 AI。

完整的"不做"清单见 `docs/architecture/layers.md` 与根目录的计划文档。

## 目录结构

```
chat-platform/
├── docs/
│   ├── architecture/
│   │   └── layers.md          # 分层架构，唯一真值来源
│   ├── decisions/
│   │   └── 0001-layering.md   # 为什么这样分层
│   └── protocol.md            # 协议：消息格式、API、错误码
├── server/
│   ├── pyproject.toml         # 依赖 + pytest + import-linter 规则
│   ├── src/chatsrv/
│   │   ├── common/            # 横切：配置、日志、错误、序列化
│   │   ├── capability/
│   │   │   ├── interfaces/    # Protocol 定义，零实现
│   │   │   └── implementations/
│   │   │       ├── memory/    # 测试用
│   │   │       ├── sqlite/    # 生产用
│   │   │       ├── files/     # 本地文件存储
│   │   │       ├── ws/        # 实时连接
│   │   │       └── system/    # 时钟、ID
│   │   ├── domain/            # 纯业务规则
│   │   │   ├── identity/      # 用户、密码、token
│   │   │   ├── friendship/    # 好友申请与关系
│   │   │   ├── conversation/  # 会话、成员、权限
│   │   │   ├── messaging/     # 消息、分段
│   │   │   ├── richtext/      # HTML/CSS 净化、动作校验
│   │   │   ├── interaction/   # 交互状态
│   │   │   ├── attachment/    # 图片校验
│   │   │   ├── preference/    # 偏好
│   │   │   ├── presence/      # 已读、正在输入
│   │   │   └── shared/        # 跨模块共享的 ID 类型
│   │   ├── application/       # 用例编排
│   │   ├── adapter/           # HTTP / CLI / WebSocket
│   │   ├── wiring.py          # 组合根
│   │   ├── asgi.py            # uvicorn 入口
│   │   └── main.py            # 进程入口
│   ├── scripts/               # 端到端验证 + 本地种子数据
│   └── tests/
│       ├── architecture/      # 跑 import-linter
│       ├── unit/
│       └── integration/
└── web/                       # Vue 3，无构建步骤
```

## 快速开始

### 1. 装依赖

```powershell
cd server
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -e ".[dev]"
```

国内网络慢的话加镜像：

```powershell
$env:PIP_INDEX_URL = "https://pypi.tuna.tsinghua.edu.cn/simple"
```

### 2. 跑测试

```powershell
cd server
.\.venv\Scripts\python.exe -m pytest -q
```

### 3. 起服务

```powershell
cd server
.\.venv\Scripts\python.exe -m uvicorn chatsrv.asgi:app --port 8000
```

然后访问 `http://127.0.0.1:8000/`：应该看到登录页。第一次使用点
"去注册"，注册的**第一个用户自动成为管理员**。

`http://127.0.0.1:8000/health` 返回：

```json
{"ok": true, "version": "0.1.0"}
```

### 4. 命令行

```powershell
cd server
.\.venv\Scripts\chat.exe health
```

## 测试分层

| 层 | 依赖 | 速度 |
|---|---|---|
| 领域层 | 无 | 毫秒 |
| 能力层（内存实现） | 无 | 毫秒 |
| 能力层（SQLite） | 临时数据库 | 百毫秒 |
| 应用层 | 内存实现注入 | 毫秒 |
| 接入层 | TestClient | 百毫秒 |
| 架构 | import-linter | 秒 |

**关键**：领域层和应用层的测试不启动服务器、不碰数据库。
把 SQLite 实现换成内存实现，上层代码一行不改，测试照样通过——
这是分层是否成立的判据。

## 环境注意事项

**Windows 沙箱下的 `tempfile.mkdtemp`。**
在受限环境里，`tempfile.mkdtemp()` 创建的目录 ACL 异常，任何进程都
写不进去（`os.makedirs` 反而正常）。影响：
- `pip install` 会失败（解压 wheel 用它）。
- pytest 的 `tmp_path` 会失败。

应对：
- 安装依赖时在普通终端里做，或者用完整权限。
- 测试里不用 `tmp_path`，用 `Path(...).mkdir(parents=True)`。
- `pyproject.toml` 里加了 `-p no:cacheprovider`，避免 pytest 缓存写入失败。

**pytest 缓存和 `.test-data/`** 都在 `.gitignore` 里。

## 文档索引

| 文档 | 内容 |
|---|---|
| [`docs/api.md`](docs/api.md) | **API 参考**：逐条接口、请求响应、错误码、例子 |
| [`docs/agent-guide.md`](docs/agent-guide.md) | **AI 接入指南**：从零写一个 agent，含完整示例代码 |
| [`docs/protocol.md`](docs/protocol.md) | 协议设计：概念模型、消息格式、安全模型、组件清单 |
| [`docs/architecture/layers.md`](docs/architecture/layers.md) | 四层、接口清单、依赖规则、常见错误 |
| [`docs/decisions/0001-layering.md`](docs/decisions/0001-layering.md) | 为什么这样分层，放弃了什么 |

**读的顺序**：想用 → `agent-guide.md`；想查接口 → `api.md`；想懂设计 →
`protocol.md`；想改代码 → `layers.md`。

**代码和文档不一致时，以文档为准，代码要改。**
