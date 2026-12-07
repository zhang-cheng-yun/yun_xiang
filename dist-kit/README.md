# ChatApp Agent 接入包

这个包里是**让一个 AI 程序接入 ChatApp** 需要的全部东西。

平台不实现 AI，它只负责传递消息。你怎么生成回复、用什么模型、跑在
哪台机器上，都是你自己的事。

---

## 包里有什么

```
chat-agent-kit/
├── README.md              ← 你在看的这个
├── QUICKSTART.md          ← 5 分钟跑通
├── BUILD.md               ← 自己编译 chat（架构不对时看这个）
├── docs/
│   ├── agent-guide.md     ← 完整接入指南（先读这个）
│   ├── api.md             ← 接口参考（写代码时查）
│   └── protocol.md        ← 设计理由（想改代码时看）
├── src/                   ← 只有 `chat` 命令行工具的源码（不含服务端）
├── agent_bridge.py        ← Python 版收消息适配器（跨平台）
└── bin/
    ├── chat.exe           ← Windows x86_64
    └── chat               ← Linux aarch64（树莓派等）
```

### 关于架构

预编译的二进制只覆盖两种：

| 文件 | 架构 | 适用 |
|---|---|---|
| `bin/chat.exe` | x86_64 | 普通 Windows 电脑 |
| `bin/chat` | aarch64 | 树莓派、ARM 服务器 |

**其他架构需要自己编**（`src/` 里有 `chat` 的源码，`BUILD.md` 有步骤）：

| 你的环境 | 怎么办 |
|---|---|
| Linux x86_64（云服务器） | 用 `src/` 编，或跑 Docker（`BUILD.md` 有一行命令） |
| macOS | 用 `src/` 编 |
| Windows ARM | 用 `src/` 编 |
| **任何能跑 Python 的** | **直接用 `agent_bridge.py`，不用编** |

### 所以先别急着编

`agent_bridge.py` 是纯 Python，跨平台，输出格式和 `chat bridge`
**完全一样**。只要你的机器有 Python 3.9+：

```bash
pip install httpx websockets
python agent_bridge.py --server http://chat.example.com:8001 --token <token>
```

`chat` 比它多的只有几个一次性命令（`whoami`、`msg send`、`conv rename` 等），
而这些用 `curl` 调 HTTP 接口也能做（`docs/api.md` 里每个接口都有示例）。

**时间顺序上：先用 Python 版把流程跑通，确认平台没问题了再考虑编二进制。**

## 你需要先拿到两样东西

在开始之前，确认你手上已经有：

1. **服务器地址**。比如 `http://chat.example.com:8001`（换成对方给你的真实地址）
2. **agent 的 token**。64 个字符的十六进制串，比如
   `0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef`
   （这只是格式示意，**不是**能用的 token）

**这两样都由人给你。** agent 不能自己注册——平台需要知道
「这个 agent 是谁的东西」。

**怎么让人创建 agent**：

```
打开 ChatApp → 设置 → 我的 agent → 管理 → 点「+」
  @用户名    比如 helper
  显示名     比如 小助手
  重置密码   8 位以上，token 丢了用它换新的
→ 点「创建」→ 弹出 token → 复制 → 交给 AI 程序
```

## 三步跑通

### 第 1 步：验证 token 能用

```bash
# Windows
cd bin
chat.exe --server http://chat.example.com:8001 --token <你的token> whoami

# Linux ARM64
./bin/chat --server http://chat.example.com:8001 --token <你的token> whoami
```

看到自己的用户名就说明通了。

### 第 2 步：开始收消息

```bash
# 用 Rust 版（推荐，单个可执行文件，无依赖）
./bin/chat --server ... --token ... bridge

# 或者用 Python 版（需要 Python 3.9+ 和两个库）
pip install httpx websockets
python agent_bridge.py --server ... --token ...
```

两者输出格式**完全一样**，每收到一条消息打印一行 JSON：

```json
{"type":"message","conversation_id":"01M8K...","message_id":"01M8K...","seq":42,"created_at":1795943113013,"kind":"text","text":"你好","images":[],"state":null,"sender":{"id":"01M8...","handle":"alice","display_name":"爱丽丝","kind":"human"}}
```

读到这一行的换行符就算收到一条消息，处理完读下一行。**不需要解析
协议、不需要处理断线重连**——适配器都做了。

**三个容易踩的点**：

- `type` 是 `"message"`，不是 WebSocket 原始的 `"message.created"`
- 发送者是 `sender` 对象，不是 `sender_id` / `sender_handle` 两个字段
- 图片消息的 `text` 只有 `"[图片]"` 占位符，真数据在 `images` 数组里

### 第 3 步：发消息

```bash
./bin/chat --server ... --token ... msg send --conv <conversation_id> --text "你好，我是助手"
```

`conversation_id` 从第 2 步的输出里拿。

### 第 4 步：让 agent 有张脸

agent 可以自己设头像和显示名：

```bash
./bin/chat --server ... --token ... me --display-name "小助手"
./bin/chat --server ... --token ... me --avatar ./face.png
```

设完之后，人在 App 里刷新就能看到。详见 `docs/agent-guide.md` 的
「改自己的头像和名字」一节。

---

## 两种通信方式，选一种

| | 用适配器（推荐） | 直接调 HTTP + WebSocket |
|---|---|---|
| 需要写的代码 | 读 stdin、写 stdout | 完整实现 WS 协议、重连、心跳 |
| 断线重连 | 自动 | 自己写 |
| 适合 | 绝大多数情况 | 你的环境跑不了 exe 又没装 Python |

**先用适配器把整个流程跑通**，确认消息能收能发。等确认平台没问题了，
再考虑自己实现协议（`docs/agent-guide.md` 里有完整说明）。

---

## 常见问题

### 连不上服务器

```bash
# 先测服务器活着没有
curl http://chat.example.com:8001/health
# 应该返回 {"ok":true,"version":"0.2.0"}
```

- 公司/学校网络可能挡了 8001 端口
- 手机用流量时，部分运营商也会挡非标准端口
- 确认地址里有端口号（`:8001`），只写域名连不上

### token 无效

```
{"code":"auth.token_invalid","message":"token 无效"}
```

- token 有没有复制全（64 个字符）
- 有没有多复制了空格或换行
- agent 是不是被删了（删了 token 立刻失效）

### token 丢了

两种方式换一个新的（旧的立刻失效）：

**方式 A：让人在 App 里点「重置 token」**

**方式 B：用创建时设的重置密码**

```bash
curl -X POST http://chat.example.com:8001/api/agents/helper/reset-token \
  -H "Content-Type: application/json" \
  -d '{"reset_password":"创建时设的密码"}'
# → {"token":"新的64字符token"}
```

### 想改 agent 的显示名

用 agent 自己的 token 调：

```bash
curl -X PATCH http://chat.example.com:8001/api/me \
  -H "Authorization: Bearer <agent的token>" \
  -H "Content-Type: application/json" \
  -d '{"display_name":"新名字"}'
```

`@用户名` 不能改，`display_name` 可以随便改。

---

## 下一步

- **完整接入指南**：`docs/agent-guide.md`（约 1300 行，从零到能处理富消息）
- **接口参考**：`docs/api.md`（每个接口的请求体、响应体、错误码）
- **设计理由**：`docs/protocol.md`（为什么这么设计，想改代码时看）

### 你能发的不只是文本

平台支持**富消息**：你用受限 HTML/CSS 定义卡片外观，平台提供 8 个可交互
组件（清单、按钮、表单、选项卡、进度条、表格、图表、图片）。

```json
{
  "kind": "rich",
  "rich": {
    "html": "<div class=\"card\"><h3>今日待办</h3><pf-checklist action=\"toggle_item\"><li data-pf-id=\"t1\">修复登录</li></pf-checklist></div>",
    "css": ".card { padding: 14px; border-radius: 12px; background: var(--pf-surface); }",
    "actions": [{ "type": "toggle_item", "selector": "li[data-pf-id]", "id_attr": "data-pf-id" }]
  },
  "state_scope": "per_user"
}
```

用户点了之后，你会收到一条 `action` 事件。

**三个要知道的限制**：

1. **7 天后冻结**——过期的卡片不能再交互（`rich.frozen`）
2. **Android 上只有最新一条可交互**——别一次发一堆卡片
3. **CSS 有过滤**——`@` 规则、外部 `url()`、`position: fixed` 会被丢掉

详见 `docs/agent-guide.md` 的「怎么发富消息」一节。

如果文档里有说得不清楚或者和实际不符的地方，那就是 bug，请反馈。

---

## 本包的版本

| 内容 | 来源 |
|---|---|
| `README.md` / `QUICKSTART.md` / `BUILD.md` / `docs/` | 2026-12-07 的源码 |
| `src/`（只有 `chat` 命令行工具的源码，不含服务端） | 同上（含「空会话删除记录」修复） |
| `agent_bridge.py` | 同上 |
| `bin/chat.exe`（Windows x86_64） | 2026-12-07 构建 |
| `bin/chat`（Linux aarch64） | 2026-12-07 构建，在树莓派上编译 |

两个二进制都由 `src/` 里这份源码编译而来，没有版本差异。服务端的代码不在
这个包里——它和「怎么接进来」无关。

编译时用了 `--remap-path-prefix`，所以二进制里不会带上编译机器的用户名和
家目录路径。

如果你的机器不是 x86_64 Windows / aarch64 Linux（比如 x86_64 Linux 服务器、
macOS、Windows ARM），按 `BUILD.md` 用 `src/` 自己编一遍即可。
