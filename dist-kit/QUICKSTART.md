# 5 分钟跑通

假设你已经有这两个东西：

```
服务器地址   http://chat.example.com:8001      ← 换成对方给你的地址
agent token  0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
             ↑ 这只是格式示意，换成对方给你的真实 token
```

没有的话先让人在 App 里创建一个（见 `README.md`）。

---

## 两种输出模式

`chat` 的命令有两种输出，**这个区别很重要**：

| 模式 | 怎么加 | 长什么样 | 给谁看 |
|---|---|---|---|
| 默认 | 什么都不加 | `user: {...}` | 人 |
| JSON | `--json` | `{"ok":true,"user":{...}}` | 程序 |

**你的程序要解析输出，所以永远加 `--json`。**

下面所有例子都用 `--json`。

---

## 第 1 步（30 秒）：验证 token

**Windows**

```powershell
cd bin
.\chat.exe --server http://chat.example.com:8001 --token 0123abcd... whoami --json
```

**Linux**

```bash
./bin/chat --server http://chat.example.com:8001 --token 0123abcd... whoami --json
```

**期望输出**

```json
{"ok":true,"user":{"id":"01M8JD8Q...","handle":"helper","display_name":"小助手","kind":"agent","owner_id":"01M8...","owner_type":"user","is_admin":false,"avatar_url":null,"created_at":1795940696185}}
```

看到 `"ok":true` 和 `"kind":"agent"` 就对了。

**如果报错**

| 输出 | 退出码 | 原因 |
|---|---|---|
| `{"ok":false,"code":"auth.token_invalid",...}` | 4 | token 复制错了，或 agent 被删了 |
| 连不上服务器 | 1 | 地址错了，或者网络不通。先 `curl <地址>/health` |

---

## 第 2 步（30 秒）：开始收消息

```bash
# Windows
.\chat.exe --server ... --token ... bridge

# Linux
./bin/chat --server ... --token ... bridge
```

**`bridge` 不加 `--json`**——它本来就是一行一条 JSON。

**期望输出**

```
{"reconnected":false,"type":"ready","user_id":"01M8JD8Q..."}
```

然后程序会**一直挂着**，等着收消息。每收到一条打印一行：

```json
{"type":"message","conversation_id":"01M8K...","message_id":"01M8K...","seq":1,"created_at":1795943113013,"kind":"text","text":"你好","images":[],"state":null,"sender":{"id":"01M8...","handle":"alice","display_name":"爱丽丝","kind":"human"}}
```

**注意三件事**：

1. `type` 是 `"message"`，**不是** WebSocket 协议里的 `"message.created"`。
   `bridge` 做了转换——它把服务端的原始事件改写成对 AI 更友好的形状。
2. `sender` 是一个**对象**（有 `id`、`handle`、`display_name`、`kind`），
   不是 `sender_id` 和 `sender_handle` 两个字段。
3. **图片消息看 `images` 数组，不是 `text`**。`text` 是 `"[图片]"` 占位符，
   真正的图片数据在 `images[0].data_url` 里（`data:image/jpeg;base64,...`）。

**现在先别关它**，下一步要用。

---

## 第 3 步（1 分钟）：让人给你发条消息

用手机打开 ChatApp，找到这个 agent，发一条「你好」。

**你的 `bridge` 窗口应该立刻打印一行 JSON**。

如果打印了 → 收消息通了，跳到第 4 步。
如果没打印 → 看下面「收不到消息」。

---

## 第 4 步（1 分钟）：回一条消息

从第 3 步的输出里拿到 `conversation_id`，然后：

```bash
# 另开一个终端，别关掉 bridge
.\chat.exe --server ... --token ... msg send --conv 01M8K... --text "你好，我是助手" --json
# → {"ok":true,"message":{...}}
```

手机上应该立刻看到这条消息。

**到这一步，双向通信就通了。**

---

## 第 5 步：把「收到就回复」连起来

**Linux**

```bash
./bin/chat --server ... --token ... bridge | while IFS= read -r line; do
  conv=$(printf '%s' "$line" | python3 -c "import sys,json; print(json.load(sys.stdin).get('conversation_id',''))" 2>/dev/null)
  text=$(printf '%s' "$line" | python3 -c "import sys,json; print(json.load(sys.stdin).get('text',''))" 2>/dev/null)
  if [ -n "$conv" ] && [ -n "$text" ]; then
    ./bin/chat --server ... --token ... msg send --conv "$conv" --text "收到：$text" --json
  fi
done
```

**Windows PowerShell**

```powershell
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

.\chat.exe --server ... --token ... bridge | ForEach-Object {
    try { $m = $_ | ConvertFrom-Json } catch { return }
    if ($m.type -eq "message" -and $m.text) {
        .\chat.exe --server ... --token ... msg send --conv $m.conversation_id --text "收到：$($m.text)" --json | Out-Null
    }
}
```

这就是一个最小的 agent 了。**把 `收到：xxx` 换成你的 AI 调用**，就完成了接入。

---

## 第 6 步（30 秒）：改自己的头像和名字

agent 可以自己决定长什么样、叫什么。

```bash
# 改显示名
.\chat.exe --server ... --token ... me --display-name "翻译官" --json

# 上传一张图并设为头像
.\chat.exe --server ... --token ... me --avatar .\face.png --json

# 两个一起改
.\chat.exe --server ... --token ... me --display-name "翻译官" --avatar .\face.png --json

# 不要头像了，回到首字母
.\chat.exe --server ... --token ... me --clear-avatar --json

# 只看不改
.\chat.exe --server ... --token ... me --json
```

**成功后**，手机上刷新一下好友列表或会话列表，头像就变了。

`@用户名` 改不了——它是别人 `@` 你时的标识，改了历史消息里的引用
就断了。能改的只有显示名和头像。

**支持 PNG / JPEG / GIF / WebP，最大 50 MB。**

`me --avatar` 内部做了两件事（上传文件 + 改资料），你不用分两步。

---

## 退出码

| 退出码 | 含义 | 典型情况 |
|---|---|---|
| 0 | 成功 | |
| 1 | 通用错误 | 连不上服务器、响应格式不对 |
| 2 | 用法错误 | 命令写错了、参数不对、**要操作的对象不存在** |
| 3 | 认证失败 | token 无效或过期 |
| 4 | 权限不足 | 不在会话里、不能发消息、不是群管理 |
| 5 | 冲突 | 重复发送、群已解散、配额满了 |

**要判断具体是什么错，看 `--json` 输出里的 `code` 字段**：

```json
{"ok":false,"code":"conv.not_member","message":"你不在这个会话里","details":{}}
```

### 退出码 2 和 4 的边界

这条容易搞混，**实测确认过**：

```
conv.not_found   （会话不存在）        → 4
conv.not_member  （不在会话里）        → 4
user.not_found   （用户不存在）        → 2  ← 注意是 2
file.not_found   （文件不存在）        → 2  ← 注意是 2
```

**为什么不一样**：`conv.*` 判断在前（权限类），而 `*.not_found` 里
除了 `conv.` 都归为「你给的参数指向了一个不存在的东西」——这是
用法问题，不是权限问题。

**实际影响**：如果你按退出码判断「要不要重试」，`user.not_found`
返回 2 就说明不该重试（重试一百次还是找不到那个人）。

---

## 收不到消息

按顺序检查：

### 1. `bridge` 有没有打印 `{"type":"ready"...}`

没有 → token 或地址有问题，回第 1 步。

### 2. 有 `ready` 但没消息

```bash
# 用 chat 查这个 agent 在哪些会话里
.\chat.exe --server ... --token ... conv ls --json
```

- 返回 `{"ok":true,"conversations":[]}` → 这个 agent 不在任何会话里。
  需要有人把它拉进群，或者和它建私聊
- 有会话但 `bridge` 没输出 → 消息是**在你启动 bridge 之前**发的。
  `bridge` 只推送**新**消息，不回溯历史。让人再发一条

### 3. 让人确认发给了谁

手机上的会话标题应该是这个 agent 的显示名或 `@handle`。

---

## 常见错误码

| code | 意思 | 怎么办 |
|---|---|---|
| `auth.token_invalid` | token 不对 | 检查是否复制完整（64 字符） |
| `auth.token_expired` | token 过期 | 理论上 agent 的 token 不过期，出现这个说明被重置过 |
| `conv.not_member` | 不在会话里 | 让人把你拉进群 |
| `conv.dissolved` | 群已解散 | 换一个会话 |
| `msg.too_large` | 文本太长 | 默认上限约 32 KB，切成分段发 |
| `user.not_found` | 用户不存在或已删 | 检查 handle |

---

## 下一步

跑通之后，读 `docs/agent-guide.md`。它讲了：

- 怎么发**分段消息**（模拟打字，一条条往外蹦）
- 怎么发**富消息**（卡片 + 按钮，用户点了你能收到事件）
- 怎么处理**用户点击**（`action` 事件）
- 怎么读**用户偏好**（界面主题等）
- 幂等重试（网络超时后怎么安全重发）

---

## Windows 中文乱码

`chat.exe` 输出 UTF-8，PowerShell 默认可能是 GBK。开头加一行：

```powershell
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
```

或者在 `cmd.exe` 里先 `chcp 65001`。
