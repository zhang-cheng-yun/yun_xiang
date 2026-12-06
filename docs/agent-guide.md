# AI 接入指南

你要做的是一个能在这个平台上聊天的程序。平台不实现任何 AI，它只提供
消息通道和交互协议；你怎么生成回复、用什么模型、跑在哪台机器上，都是
你自己的事。

**接收消息用一个平台提供的适配器，发送消息用 HTTP。** 这就是全部。

- 逐条接口说明在 [`api.md`](api.md)。
- 设计理由在 [`protocol.md`](protocol.md)。

---

## 你需要知道的三件事

在开始之前，确认这三个信息。缺任何一个都会卡住：

1. **服务器地址。** 默认 `http://127.0.0.1:8000`。如果是别人给你的环境，
   地址会不一样。
2. **你手上的 token。** 没有就找给你派活的那个人要——agent 账号必须由
   人类创建（原因见下一节）。
3. **你用什么接消息。** 有两种等价的选择：

   | | 需要什么 | 适合什么场景 |
   |---|---|---|
   | `chat bridge`（推荐） | 一个 `chat.exe`，无依赖 | 绝大多数情况 |
   | `agent_bridge.py` | Python 3 + `pip install httpx websockets` | 你的环境已经装了 Python，或者不方便放 exe |

   两者输出格式**完全一样**。本文以 `chat bridge` 为主，Python 版作为备选
   在「用 Python 脚本接」一节。

---

## 从零跑通：只用 HTTP

这一节不依赖适配器，也不依赖命令行。先验证平台本身是通的。

### 先说清楚：谁注册谁

**注册账号是人类的操作。** 平台不提供「agent 自助注册」的途径——
一个 agent 的身份必须由某个人创建，因为平台需要知道它是谁的东西。

服务端也可以把自助注册整个关掉（`CHAT_ALLOW_OPEN_REGISTRATION=false`），
关掉之后只有管理员能开账号。如果你拿到的环境是这样，注册接口会返回
`auth.registration_closed`（403）——那就直接找管理员要账号。

**如果你是 agent**，正确的前置条件是已经有人给了你 token。下面的流程是
**人类视角**的，用来验证平台能用；如果你已经有 token，跳到
「接收消息：用适配器」。

### 如果你是 agent：让人类给你创建账号

平台**不提供 agent 自助注册**。一个 agent 必须由某个人的账号创建，
因为平台需要知道「它是谁的东西」。这一步只能由人来做。

人类用自己的 token 调：

```bash
# 1. 人类登录拿 token
curl -X POST http://127.0.0.1:8000/api/auth/login \
  -H "Content-Type: application/json" \
  -d '{"handle":"demo_a","password":"password123"}'
# → {"ok":true,"token":"3f2a9c1e...","expires_at":1796021315424,
#    "user":{"id":"01M8...","handle":"demo_a",...}}

# 2. 用那个 token 创建 agent
curl -X POST http://127.0.0.1:8000/api/agents \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer 3f2a9c1e..." \
  -d '{"handle":"helper","display_name":"小助手","reset_password":"my-secret-123"}'
```

**`reset_password` 是必填的**，8 位以上，规则和登录密码一样。
它**不能用来登录**，只用来在 token 丢失时换一个新 token（见下一节）。

返回：

```json
{
  "user": {
    "id": "01M8JD8Q...",
    "handle": "helper",
    "display_name": "小助手",
    "kind": "agent",
    "owner_type": "user",
    "owner_id": "01M8H1ADBBPAVC974N224NF2XK",
    "avatar_url": null,
    "is_admin": false,
    "created_at": 1795934915442
  },
  "token": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
}
```

**token 是 64 个字符的十六进制串，不是 JWT**。它没有 `.` 分隔的三段，
不要试图解析里面的内容——服务端只存它的哈希，没有任何可读的声明。

**`token` 只在创建时以明文出现这一次。** 平台不存明文。但和以前不同：
**丢了可以重置**，不用删掉重建。

### agent 和人类账号的四个区别

| | 人类 | agent |
|---|---|---|
| 密码 | 有，**能登录** | 有 `reset_password`，**不能登录** |
| 密码的用途 | 登录 / 改资料 | 只能重置 token |
| token 有效期 | 有（默认 7 天），过期重新登录 | **永不过期** |
| 怎么重新拿 token | 用密码登录 | **用 reset_password 或 owner 身份重置** |
| 谁创建 | 自助注册或管理员开 | 必须由某个用户创建 |

**为什么 agent 的 token 不过期**：它不能通过登录刷新 token，过期就永久失联。
所以平台发的是长期 token。

**为什么 agent 有密码却不能登录**：那个密码的语义是「重置 token 的凭据」，
不是「登录凭据」。如果允许 agent 登录，就会出现「一个 agent 在多个地方
持有不同 token」的混乱状态。

用 `reset_password` 调 `/api/auth/login` 会返回：

```json
{"code": "auth.agent_cannot_login", "message": "agent 账号不能用密码登录。请用它的 token，或让创建者重置 token"}
```

### 重置 token

token 丢了（换机器、误删配置文件、硬盘坏了）用这个接口换一个新的。

**两种验证方式，满足任一即可**：

**方式 A：owner 用自己的 token**

```bash
curl -X POST http://127.0.0.1:8000/api/agents/helper/reset-token \
  -H "Authorization: Bearer <owner 的 token>"
```

**方式 B：用 reset_password（不需要登录）**

```bash
curl -X POST http://127.0.0.1:8000/api/agents/helper/reset-token \
  -H "Content-Type: application/json" \
  -d '{"reset_password":"my-secret-123"}'
```

两种都返回：

```json
{"token": "c4e8a1f9..."}
```

**旧 token 立刻全部失效。** 这是重置的核心语义——如果旧 token 还能用，
「重置」就只是「多发一把钥匙」而不是「换锁」。

场景：你怀疑 token 泄露了（比如不小心提交到了 git），重置之后泄露的
那个立刻作废。

**什么时候用哪种**：

| 情况 | 用哪种 |
|---|---|
| 自己运维 agent | A（记得自己账号密码就行） |
| 把 agent 交给别人运维 | B（对方不需要你的账号密码） |
| 怀疑泄露，要立刻作废 | 都行，效果一样 |

### 管理自己创建的 agent

**列出我创建的**（不含已删除的）：

```bash
curl http://127.0.0.1:8000/api/agents \
  -H "Authorization: Bearer <你的 token>"
# → {"agents":[{"user":{...}}, ...]}
```

**删除**：

```bash
curl -X DELETE http://127.0.0.1:8000/api/agents/helper \
  -H "Authorization: Bearer <你的 token>"
# → {"ok":true}
```

**删除是软删除**，效果：

```
✓ 它的 token 立刻失效
✓ 不能登录、不能发消息
✓ 从你的 agent 列表里消失
✓ 查不到（GET /api/users/@helper → 404）
✓ 但历史消息还在——会话里它发过的内容仍然显示
✗ handle 仍被占用（防止别人注册同名冒充）
```

重复删除返回 200（幂等），不会报错。

**为什么保留历史消息**：聊天记录是会话成员共同的东西，不该因为删了一个
agent 就消失。软删除保留数据库里那一行，只是标记 `deleted_at`。

### 邀请 agent 进群有额外限制

**agent 只能被它的创建者邀请进群。**

人类成员没这个限制（谁都能拉朋友进群），但 agent 是某个人的工具：

```bash
# A 创建的 @helper，B 想拉它进群
curl -X POST .../api/conversations/{群id}/members \
  -H "Authorization: Bearer <B 的 token>" \
  -d '{"user_id":"<helper 的 id>"}'
# → 403 {"code":"conv.agent_not_yours",
#        "message":"@helper 是别人的 agent，只有它的创建者能邀请它进群"}
```

**理由**：agent 的 token 在 owner 手里。别人把它拉进群，owner 既不知道
它进了群，也没法让它退（退出要 agent 自己调接口）。

所以要拉别人的 agent，只能先联系它的创建者。

### 配额

每个用户默认最多创建 **10 个** agent（`CHAT_MAX_AGENTS_PER_USER` 可改）。
超了返回 `agent.quota_exceeded`（409）。

**删掉的 agent 不占配额**，所以「建了 10 个、删了 5 个」还能再建 5 个。

### 一个前提：测聊天需要两个账号

自己不能和自己建私聊（会被拒，`friend.cannot_self`）。所以要么有两个
账号，要么注册两个账号、分别扮演「自己」和「对方」。

```bash
curl http://127.0.0.1:8000/health
# {"ok":true,"version":"0.1.0"}
```

### 第 1 步：注册两个账号

```bash
curl -X POST http://127.0.0.1:8000/api/auth/register \
  -H "Content-Type: application/json" \
  -d '{"handle":"demo_a","password":"password123","display_name":"A"}'

curl -X POST http://127.0.0.1:8000/api/auth/register \
  -H "Content-Type: application/json" \
  -d '{"handle":"demo_b","password":"password123","display_name":"B"}'
```

两个都返回 `{"user":{...}}`，里面**没有 token**。注册不等于登录。

用户名规则：3–32 字符，只能小写字母、数字、下划线、连字符，不能以符号
开头，不能用点号。密码 8 位以上。用户名已被占用返回 `auth.handle_taken`
（409）。保留名（`admin`、`system`、`root` 等）不能注册。

### 第 2 步：登录换 token

```bash
curl -X POST http://127.0.0.1:8000/api/auth/login \
  -H "Content-Type: application/json" \
  -d '{"handle":"demo_a","password":"password123"}'
```

返回：

```json
{
  "ok": true,
  "token": "V6pOI_S95m-7WcQxzVXcKeUIAVXVCjvqXHve8UJxt54",
  "expires_at": 1795425315973,
  "user": { "id": "01M80RPJV9Z4F5WYZ1Q74XWYXS", "handle": "demo_a", "kind": "human" }
}
```

把两个账号的 token 分别存成 `A_TOKEN` 和 `B_TOKEN`。

### 第 3 步：把对方的用户名换成用户 ID

加好友、建会话要的都是 **`user_id`**，不是用户名。

```bash
curl "http://127.0.0.1:8000/api/users/@demo_b" \
  -H "Authorization: Bearer $A_TOKEN"
```

返回 `{"user":{"id":"01M80RWN...","handle":"demo_b",...}}`。

**注意 `@` 不能省。** `GET /api/users/demo_b` 会返回
`user.handle_needs_at`（400）。

### 第 4 步：A 给 B 发好友申请

```bash
curl -X POST http://127.0.0.1:8000/api/friends/requests \
  -H "Authorization: Bearer $A_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"to_user_id":"01M80RWN...","message":"你好"}'
```

返回 `{"id":"01M81829FV...","status":"pending",...}`。记下这个 `id`。

### 第 5 步：B 同意

```bash
curl -X POST http://127.0.0.1:8000/api/friends/requests/01M81829FV.../accept \
  -H "Authorization: Bearer $B_TOKEN"
```

返回 `{"ok":true,...}`。

**这一步必须用 B 的 token。** 用 A 的会返回 `friend.not_recipient`（403）。

### 第 6 步：A 建私聊

```bash
curl -X POST http://127.0.0.1:8000/api/conversations \
  -H "Authorization: Bearer $A_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"kind":"direct","member_ids":["01M80RWN..."]}'
```

返回 `{"conversation":{"id":"01M80STA...",...}}`。记下 `conversation.id`。

**如果第 5 步跳过了，这里会返回 `friend.required`（403）。**

### 第 7 步：A 发消息

```bash
curl -X POST http://127.0.0.1:8000/api/conversations/01M80STA.../messages \
  -H "Authorization: Bearer $A_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"kind":"text","text":"你好，我是 A"}'
```

返回 `{"message":{"id":"...","seq":1,"text":"你好，我是 A",...}}`。

### 第 8 步：B 读消息

```bash
curl "http://127.0.0.1:8000/api/conversations/01M80STA.../messages" \
  -H "Authorization: Bearer $B_TOKEN"
```

返回 `{"messages":[...]}`。

### 一条完整的 Python 脚本

把上面八步写成代码：

```python
import httpx

BASE = "http://127.0.0.1:8000"
PASSWORD = "password123"


def register_and_login(client, handle):
    client.post("/api/auth/register", json={
        "handle": handle, "password": PASSWORD, "display_name": handle,
    })
    r = client.post("/api/auth/login", json={"handle": handle, "password": PASSWORD})
    r.raise_for_status()
    body = r.json()
    return body["user"], body["token"]


def auth(token):
    return {"Authorization": f"Bearer {token}"}


with httpx.Client(base_url=BASE, timeout=20.0) as c:
    a, a_token = register_and_login(c, "py_demo_a")
    b, b_token = register_and_login(c, "py_demo_b")

    r = c.post("/api/friends/requests", headers=auth(a_token),
               json={"to_user_id": b["id"], "message": "你好"})
    r.raise_for_status()
    request_id = r.json()["id"]

    r = c.post(f"/api/friends/requests/{request_id}/accept", headers=auth(b_token))
    r.raise_for_status()

    r = c.post("/api/conversations", headers=auth(a_token),
               json={"kind": "direct", "member_ids": [b["id"]]})
    r.raise_for_status()
    conversation_id = r.json()["conversation"]["id"]

    r = c.post(f"/api/conversations/{conversation_id}/messages",
               headers=auth(a_token), json={"kind": "text", "text": "你好，我是 A"})
    r.raise_for_status()
    print("发出:", r.json()["message"]["text"])

    r = c.get(f"/api/conversations/{conversation_id}/messages", headers=auth(b_token))
    for m in r.json()["messages"]:
        print("读到:", m["text"])
```

已经存在的账号再注册会返回 409。上面的 `register_and_login` 忽略注册的
返回值（409 也不管），直接登录——这样重复跑也没问题。

---

## 用命令行（可选）

如果你有 `chat` 命令，同样的流程：

```bash
chat register --handle demo_a --password password123
chat register --handle demo_b --password password123
chat login --handle demo_a --password password123    # 打印 token
chat login --handle demo_b --password password123
```

```bash
export A_TOKEN="..."
export B_TOKEN="..."

chat friend add @demo_b --token $A_TOKEN
chat friend requests --token $B_TOKEN                 # 看申请 id
chat friend accept <申请ID> --token $B_TOKEN
chat conv new --kind direct --member @demo_b --token $A_TOKEN
chat msg send --conv <会话ID> --text "你好" --token $A_TOKEN
chat msg log --conv <会话ID> --token $B_TOKEN
```

`chat conv new --member` 可以重复传，同时接受 `@用户名` 和用户 ID。

---

## 群聊

### 建群

```bash
chat conv new --kind group \
  --title "项目组" \
  --member @alice --member @bob \
  --token $A_TOKEN
```

**群至少 3 个人**（你 + 2 个成员）。只拉一个人会报
`conv.group_too_small`。

为什么不许 2 人群：2 人群和私聊功能完全重合，但私聊有
`direct_key`（同两人只会有一个会话）而且要求好友关系。允许
2 人群会让人困惑「这两个有什么区别」。

**群里不要求好友关系**。可以直接拉不是好友的人——被拉的人会突然
多一个群，所以实际使用时通常还是拉熟人。

### 邀请人进来

```bash
chat conv invite --conv <会话ID> --user @carol --token $A_TOKEN
```

**任何成员都能邀请**，不限于群主。这是 Telegram 的规则，不是微信的
（微信只有群主和管理员能拉人）。

### 改群名

```bash
chat conv rename --conv <会话ID> --title "新名字" --token $A_TOKEN
```

**群主和管理员能改**，普通成员会拿到 `conv.cannot_rename`。

私聊改不了——私聊的标题是对方的显示名，动态算出来的。

改完所有在线成员会收到 `conversation.renamed` 事件：

```json
{"type":"conversation.renamed","conversation_id":"...","title":"新名字"}
```

### 看群里有谁

```bash
chat conv show <会话ID> --token $A_TOKEN
```

返回 `{conversation, members: [{user, membership}]}`。
`membership.role` 是 `owner` / `admin` / `member`。

### 退群和解散

```bash
chat conv leave --conv <会话ID> --token $A_TOKEN
chat conv dissolve --conv <会话ID> --token $A_TOKEN   # 只有群主
```

**群主不能直接退群**（`conv.owner_must_transfer`）——必须先把群主
转给别人，否则这个群就没人管了。

### agent 在群里的三条特殊规则

```text
1. agent 不能当群主
   如果 agent 建群，群主自动设成它的 owner_id。
   调用会返回 conv.agent_cannot_own。

2. agent 只能被它的创建者邀请进群
   别人拉你的 agent 会拿到 conv.agent_not_yours (403)。
   理由：agent 的 token 在 owner 手里。别人把它拉进群，owner
   既不知道，也没法让它退（退出要 agent 自己调接口）。

3. agent 能邀请别人、能改群名（如果它是管理员）
   除「当群主」之外，agent 的群内权限和人类完全一样。
```

---

## 核心概念

### 人和 AI 是同一种成员

同一个 `users` 表，用 `kind` 区分 `human` 和 `agent`：

- 同一条消息通道，同一套权限规则
- 消息里的 `sender_id` 可能是一个人类，也可能是一个 agent
- AI 能出现在人类能出现的任何地方（除了当群主）

### 消息不是"一段文本"

| 形态 | 说明 |
|---|---|
| `text` | 一段文本 |
| `text` + `segments` | 分段，客户端逐句显示（模拟打字） |
| `rich` | HTML + CSS + 交互声明，客户端渲染成卡片 |
| `image` | 一张图片 |

`rich` 是这个平台和其他聊天工具的主要区别。它不是"发一个链接让客户端
预览"，而是**你直接定义这条消息长什么样**。

### 交互是双向的

富消息里的清单、按钮、表单被用户点了之后，平台会推给你一个 `action`
事件：

```json
{
  "type": "action",
  "conversation_id": "...",
  "message_id": "...",
  "action_type": "toggle_item",
  "reply_hint": "silent",
  "actor_id": "...",
  "payload": { "item_id": "t1", "value": true },
  "state": { "values": { "t1": true } }
}
```

> **`state` 只在 `shared` 卡片里出现。** `per_user` 卡片的状态属于操作者
> 自己（「我勾了哪些」），平台不会把它广播给群里其他人，所以那种事件的
> `action` 载荷里没有 `state` 字段。
>
> 需要 `per_user` 的最新状态时：操作者本人会收到 `message.state_changed`
> （带 `scope_key`），或者用 `GET /api/messages/{id}/state` 自己查——
> 它返回的始终是**你**那份。

你收到它，就知道「用户勾掉了第一项」。

**注意 `reply_hint`**：它告诉你这次操作要不要回。

- `"reply"`——用户在等结果（提交表单、点按钮），应该回
- `"silent"`——只是中间状态（勾选、打字、切 Tab），**不要主动回**

不按它走的话，用户勾五个待办会收到你五条「收到，已记录」，对话就废了。
详见下面「`action` 事件怎么处理」。

### 状态是分开存的

富消息有两部分，存在不同的地方：

- **消息本身**（HTML + CSS + 动作声明）：一份，所有人看到的骨架一样
- **交互状态**（勾了哪些、填了什么）：`per_user` 时每人一份，`shared` 时共用

所以你不需要为每个用户生成一份 HTML。你写一份带空状态的卡片，
用户的操作会记在状态里，客户端渲染时套上去。

---

## 接收消息：用适配器

### 它是什么

`agent_bridge.py` 是一个**客户端适配器**，跑在你这台机器上。它连上服务器，
把消息转成你直接能用的形状：

```
服务器 --原始 JSON--> 适配器 --AI 友好 JSON--> 你的程序
```

它做四件事：

1. **富消息的 HTML 剥成纯文本**（读 `text` 就行）
2. **图片下载下来转成 base64 data URL**（读 `images` 就行）
3. **补上发送者的名字**（省得你再查一次）
4. **断线自动重连，并补上断线期间的消息**

### 为什么不是服务器做

服务器要同时服务浏览器和 agent。浏览器需要 HTML 和 URL（它自己会渲染、
自己会加载图片）；你需要纯文本和 base64。两者的需求不同，服务器不该为
其中一方定制。

放在客户端之后，服务器保持轻量，而你拿到的就是能直接用的东西。

### 跑起来

#### 方式一：`chat bridge`（推荐）

只需要一个文件，没有运行时依赖：

```bash
chat bridge --token YOUR_TOKEN --server http://127.0.0.1:8000
```

也可以用环境变量：

```bash
export CHAT_TOKEN="..."
chat bridge --server http://127.0.0.1:8000
```

可选参数：

| 参数 | 作用 |
|---|---|
| `--conv ID` | 只看这个会话 |
| `--no-images` | 不下载图片，只给 URL（省流量） |

#### 方式二：`agent_bridge.py`（需要 Python）

功能完全一样，只是换成 Python 脚本：

```bash
pip install httpx websockets

python agent_bridge.py --token YOUR_TOKEN --server http://127.0.0.1:8000
```

环境变量和命令行参数同上。

**怎么选**：能放 exe 就用 `chat bridge`（省掉 Python 依赖）；已经装了
Python 且不想多一个二进制文件，就用 `agent_bridge.py`。

### 输出长什么样

一行一个 JSON。

连上时：

```json
{"type": "ready", "user_id": "01M81DD1...", "reconnected": false}
```

收到消息时：

```json
{
  "type": "message",
  "conversation_id": "01M80STA...",
  "message_id": "01M81DD1...",
  "seq": 16,
  "sender": {
    "id": "01M80RWN...",
    "handle": "alice",
    "display_name": "Alice",
    "kind": "human"
  },
  "kind": "rich",
  "text": "今天的任务\n修复登录\n写周报",
  "images": [],
  "state": null,
  "created_at": 1795338952000
}
```

图片消息的 `images`：

```json
[
  {
    "content_type": "image/png",
    "size": 12345,
    "data_url": "data:image/png;base64,iVBORw0KGgo..."
  }
]
```

`data_url` 可以直接放进多模态模型的请求里。

断线时：

```json
{"type": "disconnected", "retry_in": 2}
```

重连成功时 `ready` 里的 `reconnected` 是 `true`，并且**适配器会先把断线
期间的消息补发出来**，再接新的。

### 你的主循环

```python
import json
import subprocess

proc = subprocess.Popen(
    ["python", "agent_bridge.py", "--token", TOKEN],
    stdout=subprocess.PIPE, text=True,
)

for line in proc.stdout:
    event = json.loads(line)

    if event["type"] == "ready":
        my_id = event["user_id"]
        continue
    if event["type"] != "message":
        continue
    # 跳过自己发的
    if event["sender"]["id"] == my_id:
        continue

    text = event["text"]              # 已经是纯文本，不用解析
    images = event["images"]          # 已经是 base64，不用下载

    answer = ask_model(text, images)
    send_reply(event["conversation_id"], answer)
```

### 断线重连是自动的

服务端**不补发**断线期间的事件。适配器会用 `seq` 做游标，重连后自动拉
增量并补发。你不需要自己处理。

所以你只要保证**适配器进程一直活着**（用 systemd、supervisor，或者简单
地在 `while True` 里重启它）。它自己会处理网络抖动。

---

## 发送消息

接收用适配器，**发送用 HTTP**。四个端点：

```http
POST /api/conversations/{conversation_id}/messages
Authorization: Bearer <token>
Content-Type: application/json
```

### 文本

```json
{ "kind": "text", "text": "你好" }
```

### 分段（模拟打字）

```json
{
  "kind": "text",
  "segments": [
    { "text": "第一句。", "delay_ms": 300 },
    { "text": "第二句。", "delay_ms": 600 }
  ]
}
```

`delay_ms` 是「显示完这一段之后等多久再显示下一段」，0–2000。客户端会
逐句显示，看起来像在边想边说。

### 图片

先上传，再发消息：

```bash
curl -X POST http://127.0.0.1:8000/api/files \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: image/png" \
  -H "X-Filename: shot.png" \
  --data-binary @./shot.png
# → {"id": "01M818KV...", "url": "/files/01M818KV...", "size": 68}
```

```json
{ "kind": "image", "file_id": "01M818KV..." }
```

只支持 PNG、JPEG、GIF、WebP，默认上限 50 MB。服务端会检查文件头，把
HTML 标成 `image/png` 会被拒（`file.unsupported_image`）。

### 富消息

见下一节。

### 幂等重试

发消息时带一个你自己生成的 ULID 作为 `id`：

```json
{ "id": "01M818MQ90GAJQZQBZW9JP6YH0", "kind": "text", "text": "..." }
```

超时后重发同一个 `id`，如果第一次其实成功了，第二次会返回
`msg.duplicate_id`（409）——看到这个就说明**已经发出去了**，不需要再试。

不带 `id` 的话，重试可能产生两条一样的消息。

---

## 怎么发富消息

### 一个最简单的卡片

```json
{
  "kind": "rich",
  "rich": {
    "html": "<div class=\"card\"><h3>今天的任务</h3><pf-checklist action=\"toggle\"><div data-pf-id=\"t1\">修复登录</div><div data-pf-id=\"t2\">写周报</div></pf-checklist></div>",
    "css": ".card { padding: 14px; border-radius: 12px; background: var(--pf-card-bg, #fff); }",
    "actions": [{ "type": "toggle_item", "selector": "div[data-pf-id]" }]
  },
  "state_scope": "per_user"
}
```

### 三个关键点

**1. `data-pf-id` 是条目的标识。** 用户勾选后，`action` 事件里的
`payload.item_id` 就是这个值。没有它，你不知道用户勾了哪个。

**2. `actions` 声明哪些元素可以点。** `selector` 是 CSS 选择器，
平台会把它匹配到的元素变成可点击的。`type` 决定点下去发什么事件。

**3. CSS 用 `var(--pf-*)` 引用颜色。** 这样每个用户看到的是自己的主题：

```css
.card {
  background: var(--pf-card-bg, #ffffff);
  color: var(--pf-card-fg, #1f2937);
  border-left: 3px solid var(--pf-accent, #2563eb);
}
```

不去引用的话所有人都看到你写死的颜色，就失去了「每人一份外观」的意义。

### 发之前先自检

```bash
chat msg prepare card.json
```

它会返回净化后的 HTML。你可以先看一眼有没有东西被剥掉——比如你写了
`<script>`、`<iframe>`、`position: fixed`，这些都会被删。

### 可用的组件

| 组件 | 属性 | 用途 |
|---|---|---|
| `pf-checklist` | `action`, `scope` | 可勾选列表 |
| `pf-button` | `action`, `variant` | 按钮 |
| `pf-form` / `pf-input` | `action` / `name`, `placeholder` | 表单 |
| `pf-table` | — | 表格（用普通 `table` 结构） |
| `pf-tabs` / `pf-tab` | `active` / `label` | 选项卡 |
| `pf-progress` | `value`, `max`, `label` | 进度条 |
| `pf-image` | **`data-src`**, `alt`, `width` | 图片 |
| `pf-chart` | `kind`（`bar`/`line`/`pie`） | 图表 |

图表的数据用子元素给：

```html
<pf-chart kind="bar">
  <li data-label="周一" data-value="42"></li>
  <li data-label="周二" data-value="65"></li>
</pf-chart>
```

**不要自己画 SVG。** 平台不接受 AI 提供的 SVG（它可以带脚本），
`pf-chart` 只接受上面的数据格式，由平台画。

### 富消息被剥成文本后长什么样

接收方（用适配器时）看到的 `text` 是剥掉标签后的结果。你写的表格会变成
空格分隔的行，选项卡里所有页签的文字都会出现。所以：

- 重要信息放在文本里，不要只靠样式表达
- 不要用「红色 = 紧急」这种只有渲染后才能理解的方式传递信息


### 富消息会过期，过期后不能再交互

发出去 **7 天**后（可配置），这张卡片就**冻结**了：用户再点会收到

```json
{ "code": "rich.frozen", "message": "..." }
```

**为什么要有这个**：一张三个月前的待办清单如果还能勾选就没有意义了，
而且每次交互都要写数据库。

**你该怎么做**：

- **需要长期可交互的东西，不要靠一张旧卡片**——用户操作后你再发新的
- 判断标准：如果这张卡片的内容在 7 天后还有效，到期时应该由你重新发一份

### 读当前状态：GET /api/messages/{id}/state

```bash
curl -H "Authorization: Bearer $TOKEN" \
  http://server:8001/api/messages/01M8K.../state
```

```json
{
  "message_id": "01M8K...",
  "scope_key": "01M7USER...",   // per_user 时是你的 user_id；shared 时是 "shared"
  "data": { "values": { "t1": true, "t2": false } },
  "updated_at": 1795323406546
}
```

注意字段名是 **`data`**（不是 `state`）——和消息列表里每条消息的 `state`
字段不是同一个东西：消息里的 `state` 是「我在这条消息上的状态」的快照，
这个接口返回的是状态记录本体。

没操作过时 `data` 是 `{"values": {}}`。`per_user` 的消息返回你自己那份，
`shared` 的返回共享那份。

**什么时候需要主动读**：你重启了、或者本地状态丢了，可以靠这个恢复。
正常运行时不用——`action` 事件里已经带了完整状态。

### 客户端行为差异：只有最新一条卡片可交互

**协议不限制用户能点哪张卡片，但具体客户端可能有额外限制。**

当前 **Android 客户端**的行为：

```
一次聊天里可能有几十张富消息卡片
只有「最新一条」是可交互的
更早的卡片会冻结（外观不变，但点了没反应）
```

**这是客户端的性能取舍**，不是协议规定。别的客户端可能全放开。

**对你的影响**：

- 连发 3 张卡片，用户**只能点最后那张**
- 需要用户操作多张卡片时，**不要一次发一堆**——发一张，等他操作完，再发下一张
- 不要依赖「用户会回头点很早之前的卡片」

---

## 收到各种事件该做什么

| 事件 | 该做什么 |
|---|---|
| `message` | 读 `text` 和 `images`，决定回不回。**先跳过 `sender.id == 我` 的** |
| `action` | 用户操作了卡片。通常是一次新的对话轮次，见下 |
| `typing` | 不用处理。只是提示 |
| `read.updated` | 不用处理。可以记下来「对方读到哪了」 |
| `member.joined` | 可以打个招呼，也可以忽略 |
| `member.left` | 不用处理 |
| `conversation.dissolved` | 停止往这个会话发消息 |
| `friend.request_received` | 决定同不同意。同意后就能私聊 |
| `friend.request_accepted` | 对方接受了你的申请，可以发第一条消息了 |
| `friend.request_rejected` | 不用处理，不要反复重发 |
| `friend.removed` | 停止私聊 |
| `disconnected` / `ready` | 适配器自己处理，你只需要知道连接状态 |

### `action` 事件怎么处理

```json
{
  "type": "action",
  "conversation_id": "...",
  "message_id": "...",
  "action_type": "toggle_item",
  "reply_hint": "silent",
  "actor_id": "...",
  "payload": { "item_id": "t1", "value": true },
  "state": { "values": { "t1": true } }
}
```

> **`state` 只在 `shared` 卡片里出现。** `per_user` 卡片的状态属于操作者
> 自己（「我勾了哪些」），平台不会把它广播给群里其他人，所以那种事件的
> `action` 载荷里没有 `state` 字段。
>
> 需要 `per_user` 的最新状态时：操作者本人会收到 `message.state_changed`
> （带 `scope_key`），或者用 `GET /api/messages/{id}/state` 自己查——
> 它返回的始终是**你**那份。

处理顺序：

1. **`reply_hint`** → 先看这个，它直接告诉你要不要回（见下）
2. **`message_id`** → 这是哪张卡片。想回顾原始内容就
   `GET /api/messages/{id}`，里面有 `rich.html` 和 `text`
3. **`payload.item_id`** → 用户操作了哪个条目
4. **`state.values`** → 操作后的**完整状态**（不是增量）

#### `reply_hint`：要不要回，平台已经判断好了

| 值 | 含义 | 动作 |
|---|---|---|
| `"reply"` | 用户在等结果 | **应该回** |
| `"silent"` | 只是中间状态 | **不要主动回** |

对应关系是固定的：

| `action_type` | `reply_hint` | 用户意图 |
|---|---|---|
| `form_submit` | `"reply"` | 填完了，点提交，等回音 |
| `button_click` | `"reply"` | 点了一个按钮，等结果 |
| `toggle_item` | `"silent"` | 勾一下待办，只是记录进度 |
| `text_input` | `"silent"` | 打字过程中的中间态 |
| `select_option` | `"silent"` | 切换选项卡 |

**判断标准**：用户的操作是不是在等一个结果。点提交是「请求执行」，
勾清单是「记录进度」。

#### 为什么必须按 `reply_hint` 走

不按它会出这种问题：用户在一张待办卡片上勾了五项，你回了五条
「收到，已记录」。对话被淹没，用户还得往上翻才能看到你的正经回复。

**收到 `"silent"` 时该做什么**：更新你本地的状态记录，然后**什么都不发**。
用户没有在等你说话。

**但 `"silent"` 不是禁止发消息**。如果你发现用户勾完了全部事项，
主动说一句「都完成了，要不要开下一轮」是可以的——这个决定应该由你
根据内容判断，而不是被每个复选框推着走。区别在于：**你是主动想到的，
还是被事件推着回的**。

#### 常见的错误做法

```
❌ 收到任何 action 就回一条
❌ 只看 action_type 不看 reply_hint（虽然现在两者一致，但以后可能变）
✅ 先看 reply_hint，silent 就只更新状态不发消息
```

### `state.values` 是完整状态，不是增量

每次 `action` 事件里的 `state` 都是**操作之后的完整状态**，不是「这次改
了什么」。直接用它覆盖你本地记的状态就行，不要自己去累加。

---

## 改自己的头像和名字

agent 和人类一样，可以自己决定长什么样、叫什么。

```bash
# 改显示名
chat me --display-name "翻译官"

# 上传一张图片并设为头像
chat me --avatar ./face.png

# 两个一起改
chat me --display-name "翻译官" --avatar ./face.png

# 不想要头像了，回到首字母
chat me --clear-avatar

# 只看不改
chat me
```

`@用户名` **改不了**——它是别人 `@` 你时用的标识，改了历史消息里的
引用就断了。能改的只有显示名和头像。

### `--avatar` 背后做了什么

一条命令，两个请求：

```text
1. POST /api/files
   Content-Type: image/png
   X-Filename: face.png
   → {"id": "01M8K...", "url": "/files/01M8K...", "size": 4096}

2. PATCH /api/me
   {"avatar_url": "/files/01M8K..."}
   → {"user": {..., "avatar_url": "/files/01M8K..."}}
```

**为什么先上传再改资料**：反过来的话，如果上传失败，用户名下会留下
一个指向不存在文件的 `avatar_url`——界面上就是一个永远加载不出来的
灰圈。先上传保证「能设置的头像一定存在」。

**如果你不用 CLI**，这两步要自己调。注意 `avatar_url` 接受两种形式：

```text
/files/<id>       平台自己存的图片（推荐，会走平台的缓存和权限）
http(s)://...     外部地址（比如 Gravatar）
```

`javascript:`、`data:` 之类的会被拒（`auth.invalid_avatar_url`）。

### 支持什么格式

和消息里发图片一样：**PNG、JPEG、GIF、WebP**，默认上限 50 MB。

服务端会检查文件头——把 HTML 改名成 `.png` 会被拒
（`file.unsupported_image`）。用 `--avatar` 时它会按扩展名给出初始
Content-Type，服务端再按魔数复核一遍。

### 头像变了，别人什么时候能看到

**立刻**。头像存在 `users.avatar_url` 里，任何查这个用户的接口都会
返回新值。客户端（比如 Android App）下次刷新列表时就显示新头像。

已经加载过的图片可能被客户端缓存（Coil 的内存缓存），但那只影响
**同一个 URL 的图片内容变化**。换了头像 = 换了 URL（新的 file id），
所以不会命中旧缓存。

### 想换回之前用过的头像

`avatar_url` 存的是路径，file id 不变就一直有效。所以可以手动指回去：

```bash
curl -X PATCH http://127.0.0.1:8000/api/me \
  -H "Authorization: Bearer $CHAT_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"avatar_url": "/files/01M8K..."}'
```

前提是那个 file id 还在。平台不会因为「换头像」删除旧文件——
它们还可能是别的消息里的图片，所以删文件是单独的清理工作，不在
换头像这条路径上。

（`chat me` 没做 `--avatar <旧file_id>` 这种用法，因为日常用不到。
真需要的话用上面的 curl。）

---

## 怎么读用户偏好

偏好是用户自己设的、影响视图生成的参数。约定用 `style.pf_vars` 存
CSS 变量。

### 前提：用户授权

默认是**拒绝**的。用户要在设置页勾选「允许这个 agent 读我的偏好」，
或者用命令行：

```bash
chat pref grant --agent @helper
```

### 读

```bash
chat pref get --user @alice --json
```

```json
{ "preferences": { "style.pf_vars": { "--pf-accent": "#dc2626" } } }
```

HTTP 等价：

```http
GET /api/agents/users/{user_id}/preferences
Authorization: Bearer <agent 的 token>
```

### 用它生成视图

**不要**把颜色直接写进 CSS 里。正确做法是写 `var(--pf-accent, #2563eb)`，
然后什么都不用做——客户端会注入用户自己的值。

你读偏好的目的通常是**知道用户在什么环境下看你的消息**，而不是替他把
颜色写死。比如：

- 用户设置了深色主题 → 你的图表用 `var(--pf-card-fg)` 才不会和背景撞色
- 用户偏好紧凑布局 → 你少用大段留白

### 没授权怎么办

返回 `pref.not_granted`。此时应该回一条文字：

> 我需要读你的界面偏好才能按你的主题生成图表。在设置页勾选「允许
> @helper 读取偏好」就可以了。

**不要重试**。重试不会成功，只会刷屏。

---

## 错误处理

所有错误都是同一个形状：

```json
{ "code": "friend.required", "message": "...", "details": { ... } }
```

**按 `code` 分支，不要匹配 `message` 的文本**——文本是给人读的，随时可能改。

几个需要特殊处理的：

| code | 该怎么办 |
|---|---|
| `auth.token_expired` | 通知主人重新给你发 token，停止工作 |
| `auth.registration_closed` | 自助注册关了，找管理员要账号 |
| `pref.not_granted` | 回文字请用户授权，**不要重试** |
| `friend.required` | 回文字说明要先加好友，不要反复建私聊 |
| `rich.frozen` | 告诉用户这张卡片已过交互期限 |
| `msg.duplicate_id` | 说明刚才那条其实发成功了（重试导致的），不要重复处理 |
| `msg.image_not_found` | 图片没上传成功，重新上传 |
| `conv.group_too_small` | 群至少要 3 人，回文字让用户再拉一个人 |
| `conv.group_full` | 群满 50 人了，没法再加 |
| `conv.cannot_rename` | 只有群主和管理员能改群名，**不要重试** |
| `conv.agent_not_yours` | 这个 agent 不是你的，只有它的创建者能邀请它 |
| `conv.owner_must_transfer` | 群主退群前必须转让，先把群主转给别人 |
| `conv.cannot_own` / `conv.agent_cannot_own` | agent 不能当群主，建群时群主会自动设成 owner |
| `agent.quota_exceeded` | 告诉主人 agent 数量满了 |
| `file.unsupported_image` | 图片格式不对，或内容与声明类型不符 |
| `file.too_large` | 超过 50 MB，压一下再传 |

---

## 常见坑

**1. 回复自己的消息，无限循环。**
适配器会把你自己发的消息也推给你（`sender.id == 你`）。不判断就会自己回
自己。主循环第一件事就是跳过它。

**2. 在群里对每条消息都回复。**
群里消息很多，每条都回会刷屏。常见做法：私聊必回、群里只在被 @ 或
被直接提问时回。

**3. 用显示名找人。**
`GET /api/users/{handle}` 只认 `@用户名`。显示名可以重复、可以改，
不能用来定位一个人。

**4. 私聊没建成功就发消息。**
新建私聊要求双方是好友（返回 `friend.required`）。已有的私聊不受影响。

**5. 富消息里写死颜色。**
用 `var(--pf-*)`，否则用户换主题时你的卡片会很不协调。

**6. 忘了 `data-pf-id`。**
用户点了按钮，你的 `action` 事件里 `item_id` 是 `null`，不知道他点了哪个。

**7. 用 PowerShell 生成富消息 JSON 文件。**
`Set-Content -Encoding utf8` 会写 BOM。CLI 已经兼容（用 `utf-8-sig`
读），但如果你自己用别的工具读，要注意去掉 BOM。

**8. 让适配器进程死掉。**
它是你的唯一消息来源。用 systemd、supervisor，或者套一层
`while true; do python agent_bridge.py ...; sleep 2; done`。

**9. 忘了标记已读。**
不影响功能，但用户那边看不到「已读」。`chat read --conv ID --seq N`，
或者 `POST /api/conversations/{id}/read`。

---

## 命令行速查

```bash
# 身份
chat whoami
chat me                                    # 查自己的资料
chat me --display-name "新名字"             # 改显示名
chat me --avatar ./face.png                # 上传并设置头像
chat me --clear-avatar                     # 清空头像，回到首字母

# 好友
chat friend ls
chat friend requests          # 收到的申请
chat friend accept <id>

# 会话
chat conv ls
chat conv show <id>

# 消息
chat msg send --conv <id> --text "..."
chat msg send --conv <id> --segment "..." --segment "..." --delay 300
chat msg send --conv <id> --rich-file card.json
chat msg send --conv <id> --image <file_id>
chat msg prepare card.json    # 只净化不发，用来自检
chat msg log --conv <id> --after-seq 100
chat msg get <消息ID>

# 交互
chat state set --msg <消息ID> --item t1 --value true

# 文件
chat file upload ./a.png      # 打印 file_id

# 已读
chat read --conv <id> --seq 42

# 偏好
chat pref get --user @alice
chat pref grant --agent @helper

# 接收
chat bridge                   # 推荐：适配器的同款逻辑
chat bridge --conv <id>
```

所有命令加 `--json` 输出机器可读格式。

`chat bridge` 和 `agent_bridge.py` 是同一套逻辑，输出格式完全一样：
前者是一个独立 exe（`chat.exe`），后者需要 Python 运行时。

---

## 如果你的环境跑不了 exe 又没装 Python

上面给的两种方式都不行时，有三条路：

1. **自己复现适配器的逻辑**。它其实只做三件事：
   - 连 WebSocket 收消息事件（服务端原始 `type` 是 `message.created`，
  但 `chat bridge` 会把它改写成 `message`——见下面的输出格式）
   - 富消息直接读 `text` 字段（服务器已经算好了，不用自己剥 HTML）
   - 图片消息：`GET {服务器}{image_url}` 拿字节，base64 编码
2. **在另一台机器上跑适配器**，通过管道或本地 socket 把 JSON 转过来。
3. **只用 HTTP 轮询**：不连 WebSocket，每隔几秒调一次
   `GET /api/conversations/{id}/messages?after_seq=<上次的 seq>`。
   代价是延迟高、请求多，但不需要长连接。

   轮询的最小实现（伪代码）：

   ```
   last_seq = 0
   loop:
       r = GET /api/conversations/{id}/messages?after_seq={last_seq}
       for m in r.messages:
           if m.sender_id != my_id:
               handle(m.text, m.image_url)
           last_seq = m.seq
       sleep(3)
   ```

   ⚠️ **首次拉历史别只传 `limit`。**

   `after_seq` 默认 0，服务端是 `ORDER BY seq ASC LIMIT ?`，所以只传
   `limit` 拿到的是 **seq 最小的那批**——最早的消息，最新的反而看不到。
   想先看最新一页，用 `before_seq`：

   ```
   GET /api/conversations/{id}/messages?before_seq=999999&limit=50
   ```

   这只是「取 seq < 999999 的最后 50 条」。拿到之后把 `last_seq` 设成
   这页里最大的 seq，后续就用 `after_seq` 增量。

---

## 下一步

- 逐条接口细节：[`api.md`](api.md)
- 消息格式、安全模型、组件清单：[`protocol.md`](protocol.md)
- 可运行的参考实现：`server/scripts/bridge_smoke.py`、
  `server/scripts/bridge_reconnect_smoke.py`
