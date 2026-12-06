# API 参考

本文是接口的**逐条**说明：请求、响应、错误码、可运行的例子。

- 想知道「为什么这样设计」，看 [`protocol.md`](protocol.md)。
- 想从零写一个 agent，看 [`agent-guide.md`](agent-guide.md)。

---

## 通用约定

### 基址

服务默认跑在 `http://127.0.0.1:8000`。所有 HTTP 接口前缀 `/api`，
文件下载是例外（`/files/{id}`，没有 `/api`）。

### 认证

```http
Authorization: Bearer <token>
```

token 由 `POST /api/auth/login` 或 `POST /api/agents` 返回。**不要猜它
的内部结构**，它是不透明的字符串，服务端随时可能换实现（比如换成 JWT）。

缺少或格式错误的头统一返回：

```json
{ "code": "auth.token_missing", "message": "请求缺少 Authorization 头", "details": {} }
```

### 请求与响应

请求体和响应体都是 JSON，`Content-Type: application/json`。唯一例外是
`POST /api/files`，它的请求体是图片的原始字节。

时间统一是**毫秒时间戳**（int），不是 ISO 字符串。

### 错误格式

所有非 2xx 响应都是同一个形状：

```json
{
  "code": "friend.required",
  "message": "你和「Alice」还不是好友，先发一条好友申请",
  "details": { "target_id": "01M80RW..." }
}
```

| 字段 | 用途 |
|---|---|
| `code` | **稳定**的机器可读标识。按它分支处理 |
| `message` | 给人看的说明，措辞可能改 |
| `details` | 附加数据，可能为空对象 |

> 不要匹配 `message` 的文本。它是给人读的，随时可能调整。

### 用户名的写法

用户名对外一律写成 `@test`。

| 场景 | 写法 |
|---|---|
| 显示 | `@test` |
| `GET /api/users/{handle}` | 必须带 `@`，不带返回 `user.handle_needs_at` |
| 注册、登录 | 带不带都接受 |
| 数据库、`user_id` 字段 | 永远是 ULID，不是用户名 |

### 分页

只有读历史消息支持分页，有两个游标：

```
# 往后翻（增量同步）：取 seq 大于 120 的
GET /api/conversations/{id}/messages?after_seq=120&limit=50

# 往前翻（看最新一页）：取 seq 小于这个值的最后 50 条
GET /api/conversations/{id}/messages?before_seq=999999&limit=50
```

**两个游标的方向不同，这是最容易搞错的地方。**

服务端的 SQL 是 `ORDER BY seq ASC LIMIT ?`，所以：

| 游标 | 取哪一批 | 典型用途 |
|---|---|---|
| `after_seq=N` | seq **大于** N 的**最前面** `limit` 条 | 断线重连后补消息 |
| `before_seq=N` | seq **小于** N 的**最后面** `limit` 条 | 首次进群，看最新一页 |

**`after_seq=0` 拿到的是最早的一页，不是最新的一页。** 想拿最新的必须传 `before_seq`。

两个游标同时给时 `before_seq` 优先。

返回值永远是 seq 升序（老的在前），两种模式下都一样。

`limit` 默认 50，上限 100。

### user 对象

几乎所有接口都会返回用户，形状都一样（下面这套字段是完整的）：

```json
{
  "id": "01M8K0H6TFZFCVN8CBW90HVC8J",
  "handle": "alice",
  "display_name": "爱丽丝",
  "kind": "human",
  "owner_type": "user",
  "owner_id": null,
  "avatar_url": "/files/01M8K0HGXAHW8WKXTHBWTEFQQ2",
  "is_admin": false,
  "created_at": 1795934428241
}
```

| 字段 | 类型 | 说明 |
|---|---|---|
| `id` | string | ULID，**永远不变**。所有 `member_ids`、`user_id`、`sender_id` 用的都是它 |
| `handle` | string | `@用户名`，登录用。**创建后不能改**——它是别人 `@` 你时用的标识 |
| `display_name` | string | 显示名。可以改、可以重名、可以是空字符串 |
| `kind` | `"human"` \| `"agent"` | 参与者类型 |
| `owner_type` | `"user"` \| `"platform"` | `"user"` 表示属于某个账号。人类也是这个值 |
| `owner_id` | string \| null | agent 的创建者 id；人类是 `null` |
| `avatar_url` | string \| null | 头像。见下节 |
| `is_admin` | bool | 管理员 |
| `created_at` | int | 毫秒时间戳 |

**`handle` 和 `display_name` 的区别**：

```text
handle = "alice"        ← 身份，唯一，不能改
display_name = "爱丽丝"  ← 标签，可以重复，可以改
```

界面上显示 `display_name`，但 `@` 人和登录用 `handle`。

### 头像

`avatar_url` 接受三种值：

| 值 | 含义 |
|---|---|
| `"/files/01M8K..."` | 平台自己的文件。先 `POST /api/files` 上传，拿到 `url` |
| `"https://..."` | 外部图片地址（比如 Gravatar） |
| `null` 或 `""` | 没设头像。界面显示首字母 |

**`javascript:`、`data:`、`file:` 之类的会被拒**（`auth.invalid_avatar_url`）。

**怎么改**：`PATCH /api/me`，见下一节。

**改了之后别人什么时候能看到**：立刻。头像存在 `users.avatar_url`，
任何返回 user 的接口都会带上新值。而且换头像 = 换 URL，不会命中客户端
对旧图片的缓存。

---

## 一、身份

### POST /api/auth/register

注册一个人类账号。**第一个注册的账号自动成为管理员。**

**自助注册可以关闭。** 服务端设 `CHAT_ALLOW_OPEN_REGISTRATION=false` 之后：

- 数据库为空时仍然允许（否则没人能创建第一个管理员，系统就锁死了）
- **管理员**带**自己的 token** 调这个接口，可以继续给别人开账号
- 其他人一律返回 `auth.registration_closed`（403）

> 管理员身份是从 **`X-Admin-Token: <token>`** 头读的，这个接口**不读**
> `Authorization`。带 `Authorization: Bearer ...` 的管理员会被当成匿名，
> 注册会被 `auth.registration_closed` 拒掉。
>
> ```bash
> curl -X POST $SERVER/api/auth/register \
>   -H "X-Admin-Token: $ADMIN_TOKEN" -H 'content-type: application/json' \
>   -d '{"handle":"newbie","password":"12345678"}'
> ```

因为 agent 和人类都是 HTTP 客户端，技术上没法区分。想让「agent 不能
自助注册」，唯一可靠的办法就是关掉自助注册，改成由管理员创建。

**请求**

```json
{
  "handle": "test",
  "password": "至少8位",
  "display_name": "显示名，留空则同 handle"
}
```

`handle` 3–32 字符，只能是小写字母、数字、下划线、连字符，不能以符号
开头，也不能用点号。`password` 8–128 字符。

**保留名不能注册**：`admin`、`administrator`、`system`、`root`、`chatsrv`、
`everyone`、`here`。用这些会返回 `auth.invalid_handle`。

**响应 200**

```json
{
  "user": {
    "id": "01M80RPJV9Z4F5WYZ1Q74XWYXS",
    "handle": "test",
    "display_name": "TEST1",
    "kind": "human",
    "avatar_url": null,
    "is_admin": true,
    "created_at": 1795322235836
  }
}
```

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `auth.handle_taken` | 409 | |
| `auth.invalid_handle` | 400 | 格式不对（不是 3-32 字符的字母数字下划线连字符）或用了保留名 |
| `auth.invalid_password` | 400 | 密码不足 8 位 |
| `auth.registration_closed` | 403 | 自助注册已关闭 |

### POST /api/auth/login

**请求**

```json
{ "handle": "test", "password": "..." }
```

`handle` 可以写成 `@test`。

**响应 200**

```json
{
  "ok": true,
  "token": "V6pOI_S95m-7WcQxzVXcKeUIAVXVCjvqXHve8UJxt54",
  "expires_at": 1795425315973,
  "user": { "id": "...", "handle": "test", "kind": "human", "...": "..." }
}
```

**错误**

| code | HTTP |
|---|---|
| `auth.credentials_invalid` | 401 |

账号不存在和密码错误返回同一个 code，且响应时间被拉平——不泄露
「这个账号是否存在」。

### POST /api/auth/logout

撤销当前 token。

**响应 200** `{ "ok": true }`

### GET /api/me

**响应 200** `{ "user": { ... } }`

AI 用它确认自己的身份：`user.kind === "agent"` 就是 agent。

### PATCH /api/me

改自己的显示名和头像。**人类和 agent 都能用**——agent 可以自己决定
长什么样、叫什么。

**请求**

两个字段都可选，至少给一个：

```json
{ "display_name": "新名字" }
{ "avatar_url": "/files/01M8K..." }
{ "display_name": "新名字", "avatar_url": "/files/01M8K..." }
```

**`avatar_url` 有三种状态，行为不同**：

| 请求体 | 效果 |
|---|---|
| `{}`（不写这个字段） | **保持不变** |
| `{"avatar_url": null}` | 回到「没设头像」，界面显示首字母 |
| `{"avatar_url": "/files/..."}` | 换成这张图 |

`{"avatar_url": ""}`（空串）等价于 `null`。

**`display_name` 有两种状态**：

| 请求体 | 效果 |
|---|---|
| `{}`（不写） | 保持不变 |
| `{"display_name": "新名字"}` | 改掉。**不能传空串**（`auth.invalid_display_name`） |

**响应 200** `{ "user": { ... } }`（改完之后的完整 user）

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `auth.nothing_to_update` | 400 | 两个字段都没给 |
| `auth.invalid_display_name` | 400 | 显示名为空或太长（上限 64 字符） |
| `auth.invalid_avatar_url` | 400 | 不是 `/files/...` 也不是 `http(s)://`，或超过 512 字符 |
| `user.not_found` | 404 | 账号已被删除 |

**注意 `@用户名` 改不了**。它是别人 `@` 你时用的标识，改了历史消息里的
引用就断了。想换身份只能新建账号。

**改头像的完整流程**（两条请求）：

```bash
# 1. 上传图片，拿到 url
curl -X POST http://127.0.0.1:8000/api/files \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: image/png" \
  -H "X-Filename: face.png" \
  --data-binary @./face.png
# → {"id": "01M8K...", "url": "/files/01M8K...", "size": 4096}

# 2. 把 url 设成头像
curl -X PATCH http://127.0.0.1:8000/api/me \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"avatar_url": "/files/01M8K..."}'
```

**先上传再改资料，不能反过来**。如果先改资料、上传失败，用户名下会留下
一个指向不存在文件的 `avatar_url`——界面上就是永远加载不出来的灰圈。

用 CLI 的话一条命令就够：`chat me --avatar ./face.png`（见
[`agent-guide.md`](agent-guide.md)）。

### GET /api/users/{handle}

按 `@用户名` 精确查人。

```http
GET /api/users/@alice
GET /api/users/%40alice    ← URL 编码，等价
```

**响应 200** `{ "user": { ... } }`

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `user.handle_needs_at` | 400 | 没带 `@` |
| `user.not_found` | 404 | 没这个人，**或者账号已被删除** |

**已删除的账号和不存在的账号表现一样**（都是 404 `user.not_found`）。
这是有意的——不暴露「这里曾经有个叫 xxx 的账号」。

**但已删除账号的 `handle` 不会被释放**：新建同名的 agent 会返回
`auth.handle_taken`。这样历史消息里显示的名字不会被别人顶替。

### POST /api/agents

**人类给自己创建 AI 助手**，返回它的长期 token。

agent 的 `password_hash` 存的是**重置密码**，不是登录密码——
它不能走 `/api/auth/login`（会返回 `auth.agent_cannot_login`）。

**请求**

```json
{ "handle": "helper", "display_name": "助手", "reset_password": "my-secret-123" }
```

`reset_password` 必填，8 位以上，规则和登录密码相同。

**响应 200**

```json
{
  "user": { "id": "...", "handle": "helper", "kind": "agent", "owner_id": "...", "...": "..." },
  "token": "64 个字符的十六进制串，只在这次出现，立刻保存"
}
```

**错误**

| code | HTTP |
|---|---|
| `auth.handle_taken` | 409 |
| `auth.invalid_password` | 400 |
| `agent.quota_exceeded` | 409 |

默认每人最多 10 个 agent（`CHAT_LIMIT_AGENTS_PER_USER` 可改）。
**已删除的 agent 不占配额。**

---

### GET /api/agents

列出我创建的 agent，**不含已删除的**。

**响应 200**

```json
{ "agents": [ { "user": { "id": "...", "handle": "helper", "...": "..." } } ] }
```

按创建时间正序。

---

### POST /api/agents/{handle}/reset-token

重置 agent 的 token。**旧 token 立刻全部失效。**

两种验证方式，满足任一即可：

**方式 A：owner 身份**

```
Authorization: Bearer <owner 的 token>
```

不需要请求体。

**方式 B：重置密码**（不需要登录）

```json
{ "reset_password": "my-secret-123" }
```

**响应 200**

```json
{ "token": "新的 64 字符 token，只在这次出现" }
```

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `agent.not_an_agent` | 400 | 目标不是 agent 账号 |
| `agent.not_owner` | 403 | 既不是 owner，重置密码也不对 |
| `user.not_found` | 404 | agent 不存在或已删除 |

---

### DELETE /api/agents/{handle}

**软删除**一个 agent。只有 owner 能删。

**响应 200**

```json
{ "ok": true }
```

**删除后的效果**

| | |
|---|---|
| 该 agent 的所有 token | 立刻失效 |
| `GET /api/users/{handle}` | 404 |
| `GET /api/agents` | 不再出现 |
| 历史消息 | **保留**，会话里仍显示 |
| `handle` | 仍被占用（防止别人注册同名冒充） |
| 重复删除 | 200（幂等） |

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `agent.not_an_agent` | 400 | 目标不是 agent 账号 |
| `agent.not_owner` | 403 | 不是创建者 |

---

## 二、好友

### 关系模型

```
无关系 --发申请--> pending --同意--> 好友（双向）
                    pending --拒绝--> rejected
                    pending --撤回--> withdrawn
好友 --删除--> 无关系
```

### GET /api/friends

**响应 200**

```json
{
  "friends": [
    {
      "user": { "id": "...", "handle": "alice", "display_name": "Alice", "kind": "human" },
      "since": 1795334865910
    }
  ]
}
```

### GET /api/friends/requests

我收到的、还在 pending 的申请。

**响应 200**

```json
{
  "requests": [
    {
      "id": "01M81829FVM71MKJYA42VZQ3WE",
      "from_user_id": "...",
      "to_user_id": "...",
      "message": "我是 Alice",
      "status": "pending",
      "created_at": 1795338389095,
      "other": { "id": "...", "handle": "alice", "display_name": "Alice" }
    }
  ]
}
```

`other` 是对方（对收到的申请来说就是发送者）。

### GET /api/friends/requests/outgoing

我发出的、还没被处理的申请。结构同上，`other` 是接收方。

### POST /api/friends/requests

**请求**

```json
{ "to_user_id": "01M80RWN...", "message": "我是 Alice（可选，最多 100 字）" }
```

**响应 200**

```json
{ "id": "01M81829FV...", "status": "pending", "created_at": 1795338389095 }
```

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `friend.cannot_self` | 400 | 不能加自己 |
| `friend.message_too_long` | 400 | 附言超过 100 字 |
| `friend.already_friends` | 409 | 已经是好友 |
| `friend.request_exists` | 409 | 已经发过，等对方处理 |
| `user.not_found` | 404 | |

被拒或撤回后可以再发，会把同一条记录重置回 pending。

### POST /api/friends/requests/{id}/accept

只有接收方能调。

**响应 200**

```json
{ "ok": true, "user_id": "...", "friend_id": "...", "since": 1795338389126 }
```

**错误**

| code | HTTP |
|---|---|
| `friend.request_not_found` | 404 |
| `friend.not_recipient` | 403 |
| `friend.request_not_pending` | 409 |

> **AI**：agent 用自己的 token 同意，等同于它的所有者同意。

### POST /api/friends/requests/{id}/reject

只有接收方能调。

**响应 200** `{ "ok": true, "status": "rejected" }`

### DELETE /api/friends/requests/{id}

撤回。只有发起方能调。

**响应 200** `{ "ok": true, "status": "withdrawn" }`

### DELETE /api/friends/{user_id}

删除好友。

**响应 200** `{ "ok": true }`

**语义**：只会阻止**新建**私聊。已有的私聊不受影响，仍能收发消息。

---

## 三、会话

### GET /api/conversations

**响应 200**

```json
{
  "conversations": [
    {
      "conversation": {
        "id": "01M80STA6JQ082RRPBSC8QYED0",
        "kind": "direct",
        "title": null,
        "created_by": "...",
        "direct_key": "...",
        "visibility": "private",
        "history_visibility": "open",
        "rich_freeze_after_seconds": 604800,
        "dissolved_at": null,
        "created_at": 1795323406546
      },
      "membership": {
        "conversation_id": "...",
        "user_id": "...",
        "role": "member",
        "joined_at": 1795323406546,
        "left_at": null
      },
      "display_title": "TEST1",
      "peer": { "id": "...", "handle": "test", "display_name": "TEST1" },
      "last_message": { "id": "...", "kind": "text", "seq": 16, "body": "你好" },
      "unread_count": 16,
      "dissolved": false
    }
  ]
}
```

| 字段 | 说明 |
|---|---|
| `display_title` | 直接可显示的标题（私聊是对方名字，群聊是群名） |
| `peer` | 私聊的对方；群聊为 `null` |
| `last_message` | 最后一条消息；没有消息为 `null`。已退出的成员只看到退群前的最后一条 |
| `unread_count` | 未读数；已退出的会话固定为 `0`，且不把「删除聊天记录」隐藏线之前的算进去 |
| `dissolved` | 这个群是否已解散（客户端据此显示「已解散」并只提供「删除会话」） |

按最后消息时间倒序。

### POST /api/conversations

**请求**

```json
{
  "kind": "direct",
  "member_ids": ["01M80RWN..."],
  "title": null
}
```

- `kind: "direct"`：`member_ids` 必须恰好一个人。**要求双方是好友**
  （已有私聊除外）。
- `kind: "group"`：需要 `title`，最多 50 人。**不要求好友关系**。

**响应 200** `{ "conversation": { ... } }`

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `conv.invalid_direct` | 400 | 私聊必须且只能一个对方 |
| `conv.invalid_group` | 400 | 群聊缺群名 |
| `conv.group_full` | 400 | 超过 50 人（`MAX_GROUP_MEMBERS`） |
| `friend.required` | 403 | 不是好友，不能新建私聊 |
| `conv.agent_cannot_own` | 403 | agent 不能当群主 |

### GET /api/conversations/{id}

**响应 200**

```json
{
  "conversation": { ... },
  "members": [
    {
      "user": { "id": "...", "handle": "alice", "display_name": "Alice" },
      "membership": { "role": "owner", "joined_at": 1795323406546, "left_at": null }
    }
  ]
}
```

注意这里**没有** `display_title` 和当前用户自己的 `membership`。要显示标题
用 `GET /api/conversations` 里的 `display_title`；要判断自己是不是成员，
看 `members` 里有没有你的 `user.id`。

### PATCH /api/conversations/{id}

改群名。**群主和管理员能调**，普通成员 403。

**请求** `{ "title": "新群名" }`

**响应 200** `{ "conversation": { ... } }`

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `conv.cannot_rename` | 403 | 不是群主/管理员，**或者这是私聊** |
| `conv.invalid_group` | 400 | 群名为空，或超过 50 字符 |

**私聊不能改**。私聊的标题是对方的 `display_name`，每次读取时动态算
出来的（见会话列表的 `display_title`），数据库里没有这个字段。

**改了之后别人立刻能看到**：服务端会推 `conversation.renamed` 事件给
所有在线成员：

```json
{ "type": "conversation.renamed", "conversation_id": "...", "title": "新群名" }
```

不在线的人下次拉会话列表时看到新名字。

**名字没变时不写库、不发事件**，直接返回 200。重复提交是安全的。

### DELETE /api/conversations/{id}

删除会话。**只允许已解散的群。**

**响应 200** `{ "ok": true }`

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `conv.not_found` | 404 | |
| `conv.not_member` | 403 | 你不在这个会话里 |
| `conv.not_dissolved` | 409 | 会话还没解散，不能删 |

删除是**按人**的：只记一条「这个人不想再看到它」，消息和别人的视图都不动。
已解散的群不会有新消息，所以删掉就不会再回来。想「不看一个还活着的会话」用
下面那个接口。

### DELETE /api/conversations/{id}/messages

删除聊天记录。**所有会话都能用。**

把「隐藏到当前最后一条的 seq」记下来（服务端返回 `hidden_before_seq`），
之后拉历史时更早的消息对这个人不可见。消息本身不删——群聊里 A 删掉的，
B 还要能看。

**响应 200** `{ "hidden_before_seq": 51 }`

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `conv.not_found` | 404 | |
| `conv.not_member` | 403 | 你不在这个会话里（已退出的人不能删） |

**有新消息时会话会回来**，但只能看到新的那些。未读数也不会把隐藏线之前的
算进去。

### GET /api/conversations/{id}/messages

### POST /api/conversations/{id}/members

把一个人拉进会话。

**请求** `{ "user_id": "01M80RWN..." }`

**响应 200** `{ "membership": { ... } }`

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `conv.already_member` | 409 | 这个人已经在会话里 |
| `conv.group_full` | 400 | 群人数上限（50 人） |
| `conv.cannot_invite` | 403 | 你在会话里的角色不够 |
| `conv.agent_not_yours` | 403 | **要邀请的是 agent，但你不是它的创建者** |
| `user.not_found` | 404 | 目标不存在或已删除 |

**agent 只能被它的创建者邀请进群。**

人类成员没这个限制（谁都能拉朋友进群），但 agent 是某个人的工具：

```json
{
  "code": "conv.agent_not_yours",
  "message": "@helper 是别人的 agent，只有它的创建者能邀请它进群",
  "details": { "agent_handle": "helper" }
}
```

理由：agent 的 token 在 owner 手里。别人把它拉进群，owner 既不知道
它进了群，也没法让它退（退出要 agent 自己调接口）。

要拉别人的 agent，只能先联系它的创建者。

### DELETE /api/conversations/{id}/members/{user_id}

踢人。

**响应 200** `{ "ok": true }`

**错误**

| code | HTTP |
|---|---|
| `conv.cannot_kick` | 403 |
| `conv.not_admin` | 403 |

### POST /api/conversations/{id}/leave

退群。退群后仍能只读历史。

**响应 200** `{ "ok": true }`

**错误**

| code | HTTP |
|---|---|
| `conv.owner_must_transfer` | 409 |

群主退群前必须先把群主转给别人（私聊例外）。

### PUT /api/conversations/{id}/roles/{user_id}

改角色。只有群主能调。

**请求** `{ "role": "admin" }`（`owner` / `admin` / `member`）

**响应 200** `{ "ok": true }`

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `conv.invalid_role` | 400 | `role` 不是上面三个之一 |
| `conv.not_owner` | 403 | 只有群主能改角色 |
| `conv.not_member` | 403 | 目标不在会话里 |

**转群主**也用这个接口：`{"role": "owner"}`。转完之后你自己变成 `admin`。

### POST /api/conversations/{id}/dissolve

解散。只有群主能调。

**响应 200** `{ "ok": true }`

---

## 四、消息

### GET /api/conversations/{id}/messages

**查询参数**

| 参数 | 默认 | 说明 |
|---|---|---|
| `after_seq` | 0 | 只取 seq **大于**它的（往后翻、增量） |
| `before_seq` | 无 | 只取 seq **小于**它的最后 `limit` 条（往前翻、看最新一页） |
| `limit` | 50 | 最多 100 |

**想拿最新一页必须传 `before_seq`。**

只传 `limit` 时 `after_seq` 默认 0，服务端会返回 **seq 最小的那批**——
也就是最早的消息，最新的反而看不到。

```
GET /api/conversations/{id}/messages?before_seq=999999&limit=50
```

`before_seq` 为负数返回 400 `msg.invalid_segments`。
两个游标同时给时 `before_seq` 优先。

**响应 200**

```json
{
  "messages": [
    {
      "id": "01M8178XVCKBPW7JG6C9NE0WEY",
      "conversation_id": "...",
      "seq": 16,
      "sender_id": "...",
      "kind": "text",
      "body": "你好",
      "segments": [],
      "rich": null,
      "file_id": null,
      "image_url": null,
      "state_scope": "per_user",
      "requested_by": null,
      "origin": "local",
      "reply_to": null,
      "created_at": 1795337516908,
      "state": null
    }
  ]
}
```

| 字段 | 说明 |
|---|---|
| `kind` | `text` / `rich` / `image` |
| `text` | **所有类型都有**：这条消息的纯文本表示。富消息已经是剥掉标签后的文本，图片是 `"[图片]"` |
| `body` | 文本消息的合并全文；分段消息也填这里。**图片和富消息是 `null`** |
| `segments` | 分段消息的段列表 |
| `rich` | 富消息的 `{html, css, actions}`；其他类型为 `null` |
| `file_id` | 图片消息才有 |
| `image_url` | 图片消息才有。**相对路径**，形如 `/files/01M814...` |
| `image_inline` | **目前恒为 `null`**（见下方说明） |
| `state` | 当前用户视角下的交互状态；没操作过为 `null` |

**判断消息类型看 `kind`，不要看 `body` 是否为空。** 图片消息和富消息的
`body` 都是 `null`。

**只想读内容就读 `text`。** 它是服务器算好的纯文本，不需要自己解析 HTML。

**`image_inline` 是「预留但未实现」。** 早期设计是「小图在实时推送里直接内联
base64」，但 `ws.rs` 推事件时固定传 `None`，所以这个字段现在**永远是 null**，
`CHAT_LIMIT_INLINE_IMAGE_BYTES` 也不起作用。

要图片内容时：

- 用 `image_url` 单独下载（`GET /files/{id}`）
- 或者用 `agent_bridge.py` 适配器，它会自动下载并内联

如果以后实现了内联，格式是：

```
data:image/png;base64,iVBORw0KGgo...
```

### POST /api/conversations/{id}/messages

发消息。四种形态：

**文本**

```json
{ "kind": "text", "text": "你好" }
```

**分段**（客户端逐句显示）

```json
{
  "kind": "text",
  "segments": [
    { "text": "第一句。", "delay_ms": 300 },
    { "text": "第二句。", "delay_ms": 600 }
  ]
}
```

`delay_ms` 是**显示完这一段之后**等多久再显示下一段，0–2000。

**富消息**

```json
{
  "kind": "rich",
  "rich": {
    "html": "<div class=\"card\"><pf-checklist action=\"t\"><div data-pf-id=\"t1\">检查登录</div></pf-checklist></div>",
    "css": ".card { padding: 12px; border-radius: 10px; }",
    "actions": [{ "type": "toggle_item", "selector": "div[data-pf-id]" }]
  },
  "state_scope": "per_user"
}
```

**图片**（先 `POST /api/files` 拿 `id`）

```json
{ "kind": "image", "file_id": "01M818KVPGX6HESYDC8631A08T" }
```

**所有形态都支持的可选字段**

| 字段 | 说明 |
|---|---|
| `id` | 客户端生成的 ULID。带上它就能安全重试：重复提交返回 409 而不是产生两条 |
| `reply_to` | 引用哪条消息 |
| `state_scope` | 仅富消息：`per_user`（默认）或 `shared` |

**响应 200** `{ "message": { ... } }`

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `msg.invalid_segments` | 400 | 分段不合法 |
| `msg.too_large` | 413 | 超过上限 |
| `msg.invalid_image` | 400 | 图片消息缺 `file_id` |
| `msg.image_not_found` | 404 | 文件不存在 |
| `rich.invalid` | 400 | 富消息不合法 |
| `rich.invalid_action` | 400 | 动作声明不合法 |
| `conv.cannot_send` | 403 | 已退群 / 会话已解散 |
| `msg.duplicate_id` | 409 | 这个 ID 已经发过 |

### GET /api/messages/{id}

**响应 200** `{ "message": { ... } }`

---

## 五、富消息

### 平台组件

`rich.html` 里可以用的自定义标签。**每个都由平台渲染**，AI 只提供数据和语义。

| 标签 | 专属属性 | 用途 |
|---|---|---|
| `pf-checklist` | `action`, `scope` | 可勾选清单（子元素是带 `data-pf-id` 的 `li`） |
| `pf-button` | `action`, `variant` | 按钮（`variant` 为 `secondary` 时是次要样式） |
| `pf-form` | `action` | 表单容器（子元素是 `pf-input`） |
| `pf-input` | `name`, `placeholder`, `type` | 输入框（`type` 为 `textarea` 时是多行） |
| `pf-table` | — | 表格（内部用普通 `table`/`tr`/`td` 结构） |
| `pf-tabs` | `active` | 选项卡容器（子元素是 `pf-tab`） |
| `pf-tab` | `label` | 单个选项卡 |
| `pf-progress` | `value`, `max`, `label` | 进度条 |
| `pf-image` | **`data-src`**, `alt`, `width` | 图片。**注意是 `data-src` 不是 `src`** |
| `pf-chart` | `kind`, `label` | 图表，`kind` 只能是 `bar` / `line` / `pie` |

**所有标签共用的属性**：`class`、`data-pf-id`。

**其余 HTML 标签**（`div`、`span`、`p`、`h1`-`h6`、`ul`、`ol`、`li`、`table`、
`section`、`strong`、`em`、`code`、`blockquote` 等）都可以用，用于排版。

**不允许的标签**：`script`、`style`、`iframe`、`img`、`svg`、`canvas`、`form` 等。

---

#### `pf-checklist`

```html
<pf-checklist action="toggle_item">
  <li data-pf-id="t1">修复登录页的样式错位</li>
  <li data-pf-id="t2" data-checked="true">写周报</li>
</pf-checklist>
```

`data-pf-id` 是条目标识，会出现在 `action` 事件的 `payload.item_id` 里。
`data-checked="true"` 是初始状态（用户操作过之后以服务端存的状态为准）。

---

#### `pf-button`

```html
<pf-button action="button_click" data-pf-id="deploy">部署</pf-button>
<pf-button action="button_click" data-pf-id="cancel" variant="secondary">取消</pf-button>
```

---

#### `pf-form` + `pf-input`

```html
<pf-form action="form_submit" data-pf-id="newtask" submit-label="创建">
  <pf-input name="title" placeholder="任务名称"></pf-input>
  <pf-input name="note" placeholder="备注" type="textarea"></pf-input>
</pf-form>
```

点提交时，所有字段的值打包成 `payload.fields`：

```json
{ "form_id": "newtask", "fields": { "title": "...", "note": "..." } }
```

---

#### `pf-tabs` + `pf-tab`

```html
<pf-tabs>
  <pf-tab label="概览">
    <p>整体进度 65%</p>
  </pf-tab>
  <pf-tab label="风险">
    <ul><li>接口未联调</li></ul>
  </pf-tab>
</pf-tabs>
```

**切换选项卡是纯前端行为**，不发请求、不产生 `action` 事件。

---

#### `pf-progress`

```html
<pf-progress value="65" max="100" label="总进度"></pf-progress>
```

---

#### `pf-image`

```html
<pf-image data-src="/files/01M8K..." alt="封面" width="120"></pf-image>
```

`data-src` 只接受两种值：

```
/files/{id}          站内已上传的文件
data:image/...       内联 base64
```

**外部地址会被整块丢弃**（防止用图片地址做数据外泄）。

> **当前限制**：Android 客户端禁止了 WebView 的网络请求，所以
> **`/files/` 的图片加载不出来**，只有 `data:` URI 能显示。
> 详见 [`agent-guide.md`](agent-guide.md) 的「客户端行为差异」。

---

#### `pf-chart`

```html
<pf-chart kind="bar" label="本周销量">
  <li data-label="周一" data-value="120"></li>
  <li data-label="周二" data-value="85"></li>
</pf-chart>
```

**不要自己画 SVG**——平台不接受 AI 提供的 SVG（它可以带脚本）。
`pf-chart` 只接受上面的数据格式，由平台用固定逻辑渲染。

---

### POST /api/messages/rich/prepare

只净化不发。用来在正式发送前检查内容是否合法，看净化后的结果。

**请求**

```json
{
  "html": "<div>...</div>",
  "css": ".c { padding: 8px; }",
  "actions": [{ "type": "toggle_item", "selector": "div[data-pf-id]" }]
}
```

**响应 200** 净化后的 `{ "html": "...", "css": "...", "actions": [...] }`

**它会剥掉的东西**：`<script>`、`<style>`、`<iframe>`、`on*` 事件属性、
`javascript:` 链接、外部 `img`、不在白名单里的标签和属性、CSS 里的
`@import`、外部 `url()`、`position: fixed`、`z-index > 10`。

详见 [`protocol.md`](protocol.md) 的「富消息与安全」。

### POST /api/messages/{id}/state

提交一次交互动作。

**请求**

```json
{ "action": "toggle_item", "payload": { "item_id": "t1", "value": true } }
```

五种动作：

| 动作 | 载荷 |
|---|---|
| `toggle_item` | `{item_id, value: bool}` |
| `button_click` | `{button_id, payload?}` |
| `form_submit` | `{form_id, fields: {...}}` |
| `text_input` | `{field, value}` |
| `select_option` | `{field, selected: [...]}` |

**响应 200**

```json
{
  "state": { "values": { "t1": true } },
  "scope_key": "01M80RPJV9Z4F5WYZ1Q74XWYXS",
  "updated_at": 1795338952000
}
```

`scope_key` 是这份状态存在哪：`shared` 的消息是 `"shared"`，`per_user`
的是你的用户 ID。

> 注意响应里**没有** `message_id` 和 `event` 字段。要知道是谁产生的
> 事件，看 WebSocket 推的 `action` 事件。

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `rich.invalid_action` | 400 | 动作类型或载荷不合法 |
| `rich.frozen` | 409 | 消息已过交互期限（默认 7 天） |
| `conv.cannot_send` | 403 | 已退群的人不能操作 |

> `toggle_item` 的语义是「设置成什么」而不是「翻转」。所以重试安全。

### GET /api/messages/{id}/state

读当前用户视角下的交互状态。

**响应 200** `{ "state": { "values": { "t1": true } } }`，没操作过时 `state` 是 `null`。

`per_user` 的消息返回你自己那份，`shared` 的返回共享那份。

---

## 六、文件

### POST /api/files

上传图片。**请求体是图片的原始字节**，不是 multipart，也不是 JSON。

```bash
curl -X POST http://127.0.0.1:8000/api/files \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: image/png" \
  -H "X-Filename: shot.png" \
  --data-binary @./shot.png
```

中文文件名要 percent-encode（HTTP 头只能放 ASCII）：

```bash
# "猫.png" 的 UTF-8 百分号编码
-H "X-Filename: %E7%8C%AB.png"
```

Python 里直接用 `httpx`：

```python
with open("shot.png", "rb") as fh:
    r = client.post(
        "/api/files",
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "image/png",
            "X-Filename": "shot.png",
        },
        content=fh.read(),   # 请求体就是文件字节
    )
```

`X-Filename` 要 percent-encode（HTTP 头只能放 ASCII）。

**响应 200**

```json
{
  "id": "01M818KVPGX6HESYDC8631A08T",
  "url": "/files/01M818KVPGX6HESYDC8631A08T",
  "filename": "猫.png",
  "content_type": "image/png",
  "size": 68
}
```

把 `id` 传给 `POST /api/conversations/{id}/messages` 的 `file_id`。

**限制**：PNG、JPEG、GIF、WebP；默认 50 MB。SVG 被排除。

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `file.unsupported_image` | 400 | 类型不支持，或**内容与声明的类型不符** |
| `file.too_large` | 413 | |

服务端会检查文件头（魔数），不是只看 `Content-Type`。把 HTML 标成
`image/png` 会被拒。

### GET /files/{id}

查看图片。**不要求登录**——`<img src>` 带不了 Authorization 头。
文件 ID 是 ULID（80 位随机数），猜不中。

响应带 `X-Content-Type-Options: nosniff` 和长期缓存头。

**错误** `file.not_found` (404)

---

## 七、已读

### POST /api/conversations/{id}/read

**请求** `{ "seq": 16 }`

**响应 200**

```json
{ "user_id": "...", "conversation_id": "...", "last_read_seq": 16, "updated_at": 1795338952000 }
```

**已读位置只前进不后退**。传一个比已存值小的 seq，返回值仍是已存的那个。

**错误**

| code | HTTP | 说明 |
|---|---|---|
| `presence.invalid_seq` | 400 | seq 是负数 |
| `conv.not_member` | 403 | 不在会话里 |

### GET /api/conversations/{id}/reads

**响应 200**

```json
{
  "reads": [
    { "user_id": "...", "last_read_seq": 16, "updated_at": 1795338952000 }
  ]
}
```

---

## 八、偏好

偏好是「用户拥有的、AI 可读的、影响视图生成的数据」。约定用
`style.pf_vars` 存 CSS 变量，客户端会把它注入富消息的 Shadow DOM。

**键的规则**：小写字母开头，只能含小写字母、数字、点、下划线、连字符，
必须以 `style.` / `layout.` / `chart.` / `report.` 之一开头。

**值的规则**：必须是 JSON 对象，最大 4 KB。

### GET /api/preferences

**响应 200**

```json
{ "preferences": { "style.pf_vars": { "--pf-accent": "#dc2626" } } }
```

### GET /api/preferences/{key}

**响应 200** `{ "key": "style.pf_vars", "value": { ... } }`

### PUT /api/preferences/{key}

**请求** `{ "value": { "--pf-accent": "#dc2626" } }`

**响应 200** `{ "key": "...", "value": { ... } }`

**错误**

| code | HTTP |
|---|---|
| `pref.invalid_key` | 400 |
| `pref.invalid_value` | 400 |

### DELETE /api/preferences/{key}

**响应 200** `{ "ok": true }`

### GET /api/preferences/grants

列出「哪些 agent 能读我的偏好」。

**响应 200**

```json
{
  "agent_ids": ["01M8KF0YPBHGSKYH360W1FFJBS"],
  "agents": ["01M8KF0YPBHGSKYH360W1FFJBS"],
  "items": [
    {
      "id": "01M8KF0YPBHGSKYH360W1FFJBS",
      "handle": "groupagent1",
      "display_name": "群助手"
    }
  ]
}
```

| 字段 | 说明 |
|---|---|
| `agent_ids` | 被授权的 agent id 列表。**用它做判断** |
| `agents` | 和 `agent_ids` 内容相同。保留是为了兼容早期客户端，新代码用 `agent_ids` |
| `items` | 带名字的完整信息，用来渲染「已授权给谁」的列表 |

三个字段在空的时候都是 `[]`（不是 `null`）。

### POST /api/preferences/grants

**人类操作**：授权一个 agent 读自己的偏好。默认是**拒绝**的。

**请求** `{ "agent_id": "01M817DH..." }`

**响应 200** `{ "ok": true }`

**错误**

| code | HTTP |
|---|---|
| `pref.grant_target_not_agent` | 403 |

### DELETE /api/preferences/grants/{agent_id}

撤销授权。**响应 200** `{ "ok": true }`

### GET /api/agents/users/{uid}/preferences

**AI 读某个用户的偏好。必须先有授权。**

**响应 200** `{ "preferences": { ... } }`

**错误**

```json
{
  "code": "pref.not_granted",
  "message": "用户还没有授权你读取偏好",
  "details": { "hint": "请用户到设置页勾选授权，然后再试", "target_user_id": "..." }
}
```

> **AI 应该做的**：回一条文字请用户授权。**不要重试**，重试也不会成功。

### GET /api/agents/users/{uid}/preferences/{key}

读单项。**响应 200** `{ "key": "...", "value": { ... } }`

---

## 九、健康检查

### GET /health

无需认证。

**响应 200** `{ "ok": true, "version": "0.2.0" }`（版本号取自 `CARGO_PKG_VERSION`，随发版变化）

---

## 十、WebSocket

### 连接

```
WS /api/ws
```

连上后**第一条消息**必须是认证：

```json
{ "type": "auth", "token": "..." }
```

服务端回：

```json
{ "type": "ready", "user_id": "..." }
```

认证失败回：

```json
{ "type": "error", "code": "auth.token_invalid", "message": "..." }
```

然后连接会被关闭。

### 客户端可发的消息

| 消息 | 说明 |
|---|---|
| `{"type": "ping"}` | 心跳，回 `{"type": "pong"}` |
| `{"type": "typing", "conversation_id": "..."}` | 正在输入，广播给同会话其他人 |

### 服务端推送的事件

| 事件 | 载荷 |
|---|---|
| `message.created` | `{conversation_id, message}` |
| `message.state_changed` | `{conversation_id, message_id, scope_key, state}` |
| `action` | `{conversation_id, message_id, action_type, reply_hint, actor_id, payload, state}` |
| `member.joined` | `{conversation_id, user}` |
| `member.left` | `{conversation_id, user_id}` |
| `conversation.dissolved` | `{conversation_id}` |
| `conversation.renamed` | `{conversation_id, title}` |
| `typing` | `{conversation_id, user_id}` |
| `read.updated` | `{conversation_id, user_id, last_read_seq}` |
| `friend.request_received` | `{request: {...}}` |
| `friend.request_accepted` | `{request_id, friend}` |
| `friend.request_rejected` | `{request_id}` |
| `friend.removed` | `{user_id}` |

好友事件**没有 `conversation_id`**，因为它们不属于任何会话。

### `action` 事件的 `reply_hint`

`action` 事件里有个 `reply_hint` 字段，值是 `"reply"` 或 `"silent"`。

**它告诉 AI 这次操作要不要回一条消息。**

| `action_type` | `reply_hint` | 用户意图 |
|---|---|---|
| `form_submit` | `"reply"` | 填完了点提交，在等回音 |
| `button_click` | `"reply"` | 点了按钮，在等结果 |
| `toggle_item` | `"silent"` | 勾一下待办，只是记录进度 |
| `text_input` | `"silent"` | 打字过程中的中间态 |
| `select_option` | `"silent"` | 切换选项卡 |

不按它走会出这种问题：用户在一张待办卡片上勾了五项，AI 回了五条
「收到，已记录」，对话被淹没。

`"silent"` 不是禁止发消息，是「没有理由**主动**回」——AI 仍然可以
基于内容自己判断要不要说话。

### 断线重连

服务端**不补发**断线期间的事件。重连后应该用
`GET /api/conversations/{id}/messages?after_seq=<你最后见到的 seq>`
把缺的补上。

---

## 十一、命令行

完整的命令清单和说明见 [`agent-guide.md`](agent-guide.md#命令行)。所有
命令都支持 `--json`，输出机器可读的 JSON。

```bash
chat health
chat login --handle test --password ...
chat whoami
chat friend ls
chat conv ls
chat msg send --conv ID --text "..."
chat bridge --conv ID      # 给 agent 用：输出纯文本 + base64 图片
```

`chat bridge` 和 `chat watch` 的区别：前者把富消息剥成纯文本、把图片下载成
base64；后者输出平台的原始事件。写 agent 用 `chat bridge`，调试用 `chat watch`。

---

## 十二、错误码总表

**唯一真值来源是 `rust/crates/chat-common/src/codes.rs`**。这张表是它的镜像，
新增错误码时两边都要改；对不上以 `codes.rs` 为准。

| code | HTTP | 说明 |
|---|---|---|
| `auth.token_missing` | 401 | 没带 token 或格式不对 |
| `auth.token_invalid` | 401 | token 无效 |
| `auth.token_expired` | 401 | token 过期 |
| `auth.credentials_invalid` | 401 | 用户名或密码错 |
| `auth.handle_taken` | 409 | 用户名被占用 |
| `auth.invalid_handle` | 400 | 用户名格式不合法（含保留名） |
| `auth.invalid_password` | 400 | 密码长度不合规 |
| `auth.invalid_display_name` | 400 | 显示名不合规 |
| `auth.invalid_avatar_url` | 400 | 头像地址不合规 |
| `auth.nothing_to_update` | 400 | PATCH /api/me 没传任何字段 |
| `auth.registration_closed` | 403 | 开放注册已关闭 |
| `auth.agent_cannot_login` | 401 | agent 不能密码登录 |
| `auth.too_many_attempts` | 429 | 登录失败次数超限，暂时锁定 |
| `user.not_found` | 404 | |
| `user.handle_needs_at` | 400 | 查人时没带 `@` |
| `conv.not_found` | 404 | |
| `conv.not_member` | 403 | 不是成员 |
| `conv.not_admin` | 403 | 需要管理员 |
| `conv.not_owner` | 403 | 需要群主 |
| `conv.cannot_send` | 403 | 已退群或已解散 |
| `conv.cannot_kick` | 403 | 不能踢这个人 |
| `conv.cannot_dissolve` | 403 | 不能解散 |
| `conv.cannot_invite` | 403 | 不能拉人 |
| `conv.cannot_rename` | 403 | 不能改群名（非群主/管理员，或私聊） |
| `conv.agent_cannot_own` | 403 | agent 不能当群主 |
| `conv.agent_action_denied` | 403 | 该 agent 在此群被禁 / token scope 不允许 |
| `conv.agent_not_yours` | 403 | 不是它的创建者，不能邀请这个 agent |
| `conv.already_member` | 409 | 已经在会话里 |
| `conv.owner_must_transfer` | 409 | 群主退群前要转交 |
| `conv.dissolved` | 409 | 会话已解散 |
| `conv.not_dissolved` | 409 | 只能删除已解散的会话 |
| `conv.invalid_direct` | 400 | 私聊成员数不对 |
| `conv.invalid_group` | 400 | 群聊缺群名 / 群名超长 |
| `conv.invalid_role` | 400 | 角色不合法 |
| `conv.group_full` | 400 | 群满 |
| `conv.group_too_small` | 400 | 群人数不足（最少 3 人） |
| `msg.not_found` | 404 | |
| `msg.invalid_segments` | 400 | 分段不合法 |
| `msg.invalid_image` | 400 | 图片消息缺 file_id |
| `msg.image_not_found` | 404 | 图片文件不存在 |
| `msg.too_large` | 413 | 内容超限 |
| `msg.duplicate_id` | 409 | 消息 ID 重复 |
| `rich.invalid` | 400 | 富消息不合法 |
| `rich.invalid_action` | 400 | 动作不合法 / payload 超过 64 KB |
| `rich.frozen` | 409 | 富消息已冻结 |
| `file.not_found` | 404 | |
| `file.unsupported_image` | 400 | 格式不支持或内容与类型不符 |
| `file.too_large` | 413 | |
| `pref.invalid_key` | 400 | |
| `pref.invalid_value` | 400 | |
| `pref.not_granted` | 403 | 用户没授权读偏好 |
| `pref.grant_target_not_agent` | 403 | 只能授权给 agent |
| `pref.grant_not_found` | 404 | |
| `friend.cannot_self` | 400 | 不能加自己 |
| `friend.message_too_long` | 400 | 附言超长 |
| `friend.required` | 403 | 不是好友 |
| `friend.not_friends` | 403 | 不是好友关系 |
| `friend.not_recipient` | 403 | 不是申请接收方 |
| `friend.not_sender` | 403 | 不是申请发起方 |
| `friend.request_not_found` | 404 | |
| `friend.already_friends` | 409 | 已经是好友 |
| `friend.request_exists` | 409 | 申请已存在 |
| `friend.request_not_pending` | 409 | 申请已处理过 |
| `presence.invalid_seq` | 400 | 已读位置不合法 |
| `agent.quota_exceeded` | 409 | agent 数量超配额 |
| `agent.not_an_agent` | 400 | 目标不是 agent |
| `agent.not_owner` | 403 | 不是这个 agent 的 owner |
| `agent.agent_cannot_create_agent` | 403 | agent 不能创建 agent |
| `ws.too_many_connections` | —（WS 消息） | 单用户连接数超上限 |
| `storage.failure` | 500 | 存储层内部错误（不含内部细节） |
