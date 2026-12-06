# 协议

这份文档描述外部如何与平台交互。它是 AI 接入的依据，也是两个客户端
（Web 与后续 Android）的共同契约。

**实现状态标记**：
- `[已实现]` 阶段 0 已有
- `[计划]` 尚未实现，格式已定

---

## 一、概念模型

### User（参与者）

人和 AI 是同一张表里的同一种东西，用 `kind` 区分。

| 字段 | 类型 | 说明 |
|---|---|---|
| `id` | string | ULID |
| `handle` | string | 唯一，大小写不敏感 |
| `display_name` | string | 显示名 |
| `kind` | `"human"` / `"agent"` | 参与者类型 |
| `owner_type` | `"user"` / `"platform"` | agent 的归属 |
| `owner_id` | string? | 用户自建的 agent 归谁；平台 agent 为 null |
| `avatar_url` | string? | 头像 |
| `is_admin` | bool | 平台管理员 |
| `created_at` | int | 毫秒时间戳 |

**关于 `@`**：用户名对外一律写成 `@test` 这种形式。

- 存储里是 `test`，不带 `@`。
- 显示、加好友、查人时都要带 `@`。
- 注册和登录时带不带都接受（用户看到界面上写着 `@test`，照着输入是自然的事）。
- 查人接口**严格要求** `@`：`GET /api/users/@test` 有效，`GET /api/users/test` 返回 `user.handle_needs_at`。

这样做的理由是用户名和显示名在纯文本里长得一样。要求 `@` 之后，`@test` 一定是用户名、`TEST1` 一定是显示名，输入上就能区分。

**关键规则**：
- 第一个注册的用户自动成为管理员。
- agent 不能当群主。如果 agent 建群，群主设成它的 `owner_id`。
- 人不能冒充 agent，agent 也不能冒充人。`kind` 在创建时确定，之后不变。

### Friendship（好友关系）

| 字段 | 类型 | 说明 |
|---|---|---|
| `user_id` | string | 谁 |
| `friend_id` | string | 谁的好友 |
| `created_at` | int | |

双向两行：A 和 B 成为好友时存 `(A,B)` 和 `(B,A)`。查询是
`WHERE user_id = ?` 一条索引查询，不需要反向 OR。

### FriendRequest（好友申请）

| 字段 | 类型 | 说明 |
|---|---|---|
| `id` | string | ULID |
| `from_user_id` | string | 发起方 |
| `to_user_id` | string | 接收方 |
| `message` | string? | 附言，最多 100 字 |
| `status` | `"pending"` / `"accepted"` / `"rejected"` / `"withdrawn"` | |
| `created_at` | int | |
| `updated_at` | int | |

同一对方向（from → to）只有一条记录。被拒或撤回后再次申请会把它
重置回 `pending`，不插入新行。

**状态机**：

```
无关系 --发申请--> pending
pending --同意--> accepted（同时建立双向好友关系）
pending --拒绝--> rejected
pending --撤回--> withdrawn
rejected/withdrawn --再申请--> pending
好友 --删除--> 无关系
```

**好友门禁**：

- **新建**私聊要求双方是好友。群聊不受限制。
- **已有**私聊不受影响：删好友只阻止新建，不销毁已有对话。历史消息本来就能读（`ListHistory` 只检查成员），如果连会话都打不开，状态会很怪。
- agent 用自己的 token 同意好友申请，等同于它的所有者同意。

### Conversation（会话）

| 字段 | 类型 | 说明 |
|---|---|---|
| `id` | string | ULID |
| `kind` | `"direct"` / `"group"` | 私聊 / 群聊 |
| `title` | string? | 群名 |
| `created_by` | string | 创建者 |
| `direct_key` | string? | 私聊唯一键：两个 user_id 排序后拼接 |
| `visibility` | `"private"` / `"public"` | 第一阶段只有 private |
| `history_visibility` | `"open"` / `"after_join"` | 新成员能否看入群前消息 |
| `rich_freeze_after_seconds` | int | 富消息多久后冻结，默认 604800（7 天） |
| `dissolved_at` | int? | 解散时间 |
| `created_at` | int | |

**关键规则**：
- 同一对用户之间只有一个私聊（`direct_key` 唯一约束）。
- 私聊没有 `history_visibility` 的意义，忽略它。

### Membership（成员关系）

| 字段 | 类型 | 说明 |
|---|---|---|
| `conversation_id` | string | |
| `user_id` | string | |
| `role` | `"owner"` / `"admin"` / `"member"` | |
| `joined_at` | int | |
| `left_at` | int? | 非空表示已退出/被踢，此时只读 |

**关键规则**：
- 退群或被踢后仍能读历史，不能发消息。
- 群解散后所有人都只读。
- 群主不能直接退群，必须先转让群主。
- **群名可以改，群主和管理员能改。** 私聊没有名字（标题是对方的显示名，
  动态算的）。改完推 `conversation.renamed` 事件让在线成员立刻看到。
- **群至少 3 人。** 2 人群和私聊功能重合但少了两样东西（`direct_key`
  保证同两人只有一个会话、要求好友关系），允许它会让人困惑。

- 加一个已退出的人回来时，恢复 `left_at = null`，不新建记录。

### Message（消息）

| 字段 | 类型 | 说明 |
|---|---|---|
| `id` | string | 客户端生成的 ULID |
| `conversation_id` | string | |
| `seq` | int | 服务器分配，会话内严格递增 |
| `sender_id` | string | |
| `kind` | `"text"` / `"rich"` / `"image"` | |
| `body` | string? | 文本消息全文（分段合并后） |
| `segments` | array? | 分段：`[{text, delay_ms}]` |
| `rich` | object? | 富消息：`{html, css, actions}`（**不是**平铺的 `rich_html` / `rich_css`） |
| `file_id` | string? | 图片消息对应的文件 id |
| `state_scope` | `"shared"` / `"per_user"` | 交互状态作用域 |
| `requested_by` | string? | 公共 agent 被谁请求 |
| `origin` | string | 来源标识，第一阶段固定 `"local"` |
| `reply_to` | string? | 回复的消息 ID |
| `created_at` | int | |

> 对外 JSON 的形状以 `chat-adapter-http/src/serializers.rs` 为准；
> 上表描述的是「客户端能看到的字段」，不是数据库列名。

**关键规则**：
- `seq` 由服务器分配，客户端不能用时间戳排序。
- `body` 和 `segments` 同时存在：AI 读历史用 `body`，客户端渲染新消息用 `segments`。
- 消息**不可编辑、不可撤回**。用户可以「删除聊天记录」（只对自己隐藏，见
  `DELETE /api/conversations/{id}/messages`），服务端的 `deleted_at` 预留但永远为 null。

### MessageState（交互状态）

| 字段 | 类型 | 说明 |
|---|---|---|
| `message_id` | string | |
| `scope_key` | string | `"shared"` 或某个 user_id |
| `data` | object | 状态数据（形状 `{"values": {...}}`；对外字段名是 `data`，不是 `state`） |
| `updated_at` | int | |

### Preference（偏好）

| 字段 | 类型 | 说明 |
|---|---|---|
| `user_id` | string | |
| `key` | string | 点分命名，如 `style.daily_report` |
| `value` | object | 必须是 JSON 对象 |

**允许的前缀**：`style.` / `layout.` / `chart.` / `report.`。

### Grant（偏好授权）

| 字段 | 类型 | 说明 |
|---|---|---|
| `user_id` | string | 授权者 |
| `agent_id` | string | 被授权的 agent |
| `granted_at` | int | |

**默认拒绝**：没有记录就是不能读。

### Token

| 字段 | 类型 | 说明 |
|---|---|---|
| `id` | string | |
| `user_id` | string | |
| `scope` | object | 能力范围 |
| `expires_at` | int? | |
| `created_at` | int | |

`scope` 的形状：

```json
{
  "all_conversations": true,
  "conversation_ids": [],
  "can_create_conversation": true,
  "can_send_rich": true
}
```

---

## 二、消息格式

### 2.1 文本消息

```json
{
  "id": "01J8X2K3M4N5P6Q7R8S9T0",
  "kind": "text",
  "body": "在吗"
}
```

### 2.2 分段消息

```json
{
  "id": "01J8X2K3M4N5P6Q7R8S9T1",
  "kind": "text",
  "segments": [
    { "text": "今天的日报我整理好了，", "delay_ms": 300 },
    { "text": "一共 5 项，",          "delay_ms": 200 },
    { "text": "完成了 3 项。",        "delay_ms": 250 }
  ]
}
```

**限制**：
- 最多 50 段
- 每段最多 2000 字符
- `delay_ms` 范围 0–2000

**渲染规则**：
- 新消息：按 `delay_ms` 逐段显示。
- 历史消息：直接显示合并后的全文，不重播动画。

### 2.3 富消息

```json
{
  "id": "01J8X2K3M4N5P6Q7R8S9U1",
  "kind": "rich",
  "html": "<div class=\"report\"><h3>今日日报</h3><ul><li data-pf-id=\"t1\">修复登录 bug</li><li data-pf-id=\"t2\">写周报</li></ul></div>",
  "css": ".report { background: var(--pf-surface, #fff); color: var(--pf-text, #222); border-radius: 12px; padding: 12px; }",
  "actions": [
    { "type": "toggle_item", "selector": "li[data-pf-id]", "id_attr": "data-pf-id" }
  ],
  "state_scope": "per_user"
}
```

**HTML 白名单**：

允许：`div span p h1 h2 h3 h4 h5 h6 ul ol li table thead tbody tr th td br hr
section article header footer figure figcaption strong em code pre blockquote`
以及平台组件 `pf-checklist pf-button pf-form pf-input pf-table
pf-tabs pf-tab pf-progress pf-image pf-chart`。

禁止：`script iframe object embed form a link meta base svg` 外部 `img`。

### 平台组件

| 组件 | 属性 | 子元素 | 说明 |
|---|---|---|---|
| `pf-checklist` | `action`, `scope` | 带 `data-pf-id` 的条目 | 可勾选列表 |
| `pf-button` | `action`, `variant` | 文本 | 按钮 |
| `pf-form` / `pf-input` | `action` / `name`, `placeholder`, `type` | 表单字段 | 表单 |
| `pf-table` | — | 普通 `table` 结构 | 表格 |
| `pf-tabs` / `pf-tab` | `active` / `label` | `pf-tab` | 选项卡 |
| `pf-progress` | `value`, `max`, `label` | 无 | 进度条 |
| `pf-image` | **`data-src`**, `alt`, `width` | 无 | 受控图片 |
| `pf-chart` | `kind`（`bar`/`line`/`pie`）, `label` | 带 `data-label` 和 `data-value` 的 `li` | 图表 |

**两个特殊约束**：

1. `pf-image` 的地址用 `data-src` 而不是 `src`。原因是 HTML 净化库
   （Rust 版用 `ammonia`）会把 `src` 当 URL 属性做协议检查，
   `data:` 和相对路径都会被它按 `protocols` 规则处理掉。`data-src`
   不在它的 URL 属性列表里，可以原样保留，由平台自己的校验决定去留。
   允许的前缀：`/files/`（平台文件）和 `data:image/`（内联图片）。
   其余地址整块丢弃。

2. `pf-chart` 不接受 SVG。图表必须由平台用固定逻辑绘制，AI 只提供
   数据。`kind` 不在三种之内时整块丢弃。理由是 SVG 可以携带脚本和
   外部引用，无法用属性白名单控制。

**CSS 过滤**：

允许：颜色、字体、圆角、间距、布局（`grid` / `flex` / `absolute`）、
变换、滤镜、渐变、裁剪、伪元素、过渡、有限动画、`var(--pf-*)`。

禁止：

| 禁止项 | 原因 |
|---|---|
| 所有 `@` 规则（`@import` / `@media` / `@font-face` / `@keyframes`） | `@import` 能加载外部 CSS |
| `url()` 外部地址（只允许 `data:`） | 发请求，泄露信息 |
| `position: fixed` / `sticky` | 盖住整个界面 |
| `z-index` 超过 10 | 盖住其他 UI |
| `expression()` / `javascript:` / `behavior` | 脚本执行面 |
| `animation-iteration-count: infinite` | 持续耗电 |

**行内 `style` 属性不允许**——它可以写 `background: url(...)` 绕过
上面整条过滤链路。样式必须集中在 `css` 字段里。

**动作类型**：

| 类型 | 载荷 | 说明 |
|---|---|---|
| `toggle_item` | `{item_id, value}` | 勾选/取消 |
| `button_click` | `{button_id, payload}` | 按钮点击 |
| `form_submit` | `{form_id, fields}` | 表单提交 |
| `text_input` | `{field, value}` | 文本输入 |
| `select_option` | `{field, selected}` | 选项选择 |

**每人一份外观**：

AI 的 CSS 用 `var(--pf-bg, #fff)` 这类引用；客户端渲染时把当前用户的
偏好注入成变量值。一份 HTML/CSS，每人一份外观。

**冻结**：

消息创建时间超过会话的 `rich_freeze_after_seconds` 后，服务端拒绝
修改交互状态（返回 409），客户端只读显示当前状态。

### 2.4 图片消息

图片是独立的消息类型，**不是**只含 `pf-image` 的富消息。

```json
{
  "kind": "image",
  "file_id": "01M814R10CY45855N2F67DV947"
}
```

服务端返回时补上可直接使用的地址：

```json
{
  "kind": "image",
  "body": null,
  "rich": null,
  "file_id": "01M814R10CY45855N2F67DV947",
  "image_url": "/files/01M814R10CY45855N2F67DV947"
}
```

**为什么不用富消息**：

| | 富消息 | 图片消息 |
|---|---|---|
| 单条 JSON | 141 字节 | 55 字节 |
| 服务端净化 | 解析 HTML + 过滤 CSS（毫秒级） | 0（只查 file_id 存在） |
| 客户端渲染 | 一个 WebView | 一个 `<img>` |

性能差异在聊天场景下可以忽略，真正的理由是语义：图片需要
`image_url` 这个稳定字段，会话列表预览要区分「图片」和「卡片」，
以后加宽高、缩略图也有地方放。

**校验**：`file_id` 必须指向已上传的文件。不存在时返回
`msg.image_not_found`（404），缺少 `file_id` 返回 `msg.invalid_image`（400）。

**上传流程**：

1. `POST /api/files`，请求体是图片字节，`Content-Type` 是图片类型，
   `X-Filename` 是 percent-encoded 的文件名。返回 `{id, url, size, content_type}`。
2. 把 `id` 作为 `file_id` 发图片消息。

**支持的格式**：PNG、JPEG、GIF、WebP。SVG 被排除——它本质是 XML，
可以内嵌 `<script>`。

---

## 三、HTTP 接口

所有接口前缀 `/api`。

认证：`Authorization: Bearer <token>`。

### 3.1 认证

| 方法 | 路径 | 说明 | 状态 |
|---|---|---|---|
| POST | `/api/auth/register` | 注册 | `[已实现]` |
| POST | `/api/auth/login` | 登录，返回 token（连续失败 5 次锁 60 秒，`auth.too_many_attempts` / 429） | `[已实现]` |
| POST | `/api/auth/logout` | 撤销当前 token | `[已实现]` |
| GET | `/api/me` | 当前用户 | `[已实现]` |
| PATCH | `/api/me` | 改显示名 / 头像 | `[已实现]` |
| POST | `/api/agents` | 创建 agent（只有人类账号能建） | `[已实现]` |
| GET | `/api/agents` | 我创建的 agent 列表 | `[已实现]` |
| POST | `/api/agents/{handle}/reset-token` | 重置 agent token（owner 或重置密码） | `[已实现]` |
| DELETE | `/api/agents/{handle}` | 软删除 agent | `[已实现]` |
| GET | `/api/users/{handle}` | 按 handle 精确查人（新建会话用） | `[已实现]` |

### 3.2 会话

| 方法 | 路径 | 说明 | 状态 |
|---|---|---|---|
| GET | `/api/conversations` | 我参与的会话（含已退出） | `[已实现]` |
| POST | `/api/conversations` | 创建会话 | `[已实现]` |
| GET | `/api/conversations/{id}` | 会话详情 + 成员 | `[已实现]` |
| PATCH | `/api/conversations/{id}` | 改群名（群主/管理员） | `[已实现]` |
| DELETE | `/api/conversations/{id}` | 删除会话（**只允许已解散的群**） | `[已实现]` |
| DELETE | `/api/conversations/{id}/messages` | 删除聊天记录（按人隐藏到当前 seq） | `[已实现]` |
| POST | `/api/conversations/{id}/members` | 邀请成员 | `[已实现]` |
| POST | `/api/conversations/{id}/leave` | 退出 | `[已实现]` |
| DELETE | `/api/conversations/{id}/members/{uid}` | 踢人 | `[已实现]` |
| POST | `/api/conversations/{id}/dissolve` | 解散 | `[已实现]` |
| PUT | `/api/conversations/{id}/roles/{uid}` | 改角色 | `[已实现]` |

### 3.3 消息

| 方法 | 路径 | 说明 | 状态 |
|---|---|---|---|
| GET | `/api/conversations/{id}/messages` | 历史，`?after_seq=&before_seq=&limit=` | `[已实现]` |
| POST | `/api/conversations/{id}/messages` | 发消息（文本/富消息/图片） | `[已实现]` |
| GET | `/api/messages/{id}` | 读单条消息 | `[已实现]` |
| POST | `/api/messages/rich/prepare` | 只净化不发，用于预先校验（需登录） | `[已实现]` |
| POST | `/api/messages/{id}/state` | 应用一次交互动作 | `[已实现]` |
| GET | `/api/messages/{id}/state` | 读自己在一条富消息上的状态 | `[已实现]` |
| POST | `/api/conversations/{id}/read` | 标记已读 | `[已实现]` |
| GET | `/api/conversations/{id}/reads` | 看谁读到哪了 | `[已实现]` |

### 3.4 偏好

| 方法 | 路径 | 说明 | 状态 |
|---|---|---|---|
| GET | `/api/preferences` | 我的偏好 | `[已实现]` |
| GET | `/api/preferences/{key}` | 读单个偏好 | `[已实现]` |
| PUT | `/api/preferences/{key}` | 写偏好 | `[已实现]` |
| DELETE | `/api/preferences/{key}` | 删除偏好 | `[已实现]` |
| GET | `/api/preferences/grants` | 我授权了哪些 agent | `[已实现]` |
| POST | `/api/preferences/grants` | 授权 | `[已实现]` |
| DELETE | `/api/preferences/grants/{agent_id}` | 撤销 | `[已实现]` |

### 3.5 好友

| 方法 | 路径 | 说明 | 状态 |
|---|---|---|---|
| GET | `/api/friends` | 我的好友列表 | `[已实现]` |
| DELETE | `/api/friends/{user_id}` | 删除好友 | `[已实现]` |
| GET | `/api/friends/requests` | 我收到的待处理申请 | `[已实现]` |
| GET | `/api/friends/requests/outgoing` | 我发出的待处理申请 | `[已实现]` |
| POST | `/api/friends/requests` | 发申请，body `{to_user_id, message?}` | `[已实现]` |
| POST | `/api/friends/requests/{id}/accept` | 同意 | `[已实现]` |
| POST | `/api/friends/requests/{id}/reject` | 拒绝 | `[已实现]` |
| DELETE | `/api/friends/requests/{id}` | 撤回（仅发起方） | `[已实现]` |
| GET | `/api/users/{handle}` | 查人，handle 要带 `@` | `[已实现]` |

**AI 侧**：agent 用自己的 token 就能调全部好友接口。它同意申请，
等同于它的所有者同意。

**推送事件**：`friend.request_received`、`friend.request_accepted`、
`friend.request_rejected`、`friend.removed`。

### 3.6 文件

| 方法 | 路径 | 说明 | 状态 |
|---|---|---|---|
| POST | `/api/files` | 上传图片，请求体是原始字节 | `[已实现]` |
| GET | `/files/{id}` | 下载/查看图片 | `[已实现]` |

上传时 `Content-Type` 是图片类型，`X-Filename` 是 percent-encoded 文件名。
返回 `{id, url, filename, content_type, size}`。

**下载不要求登录**，因为 `<img src="/files/xxx">` 带不了
`Authorization` 头。文件 ID 是 ULID（含 80 位随机数），猜不中。
已知 ID 的人能看图，这个可见范围对「发给聊天对象的图片」是合适的。
将来要收紧，改成签名 URL 即可，上层不用动。

响应带 `X-Content-Type-Options: nosniff`，防止浏览器把伪装成图片的
HTML 当网页执行。

### 3.7 AI 专用

| 方法 | 路径 | 说明 | 状态 |
|---|---|---|---|
| POST | `/api/agents` | 创建一个属于自己的 agent，返回它的长期 token | `[已实现]` |
| GET | `/api/agents/users/{uid}/preferences` | 读某用户偏好（需授权） | `[已实现]` |
| GET | `/api/agents/users/{uid}/preferences/{key}` | 读单项 | `[已实现]` |

**关于「AI 专用接口」的范围调整**：最初设想了一组 `/api/agents/*`
端点，实际实现下来发现大部分不需要——

- 「我是谁」用通用的 `GET /api/me`。
- 「发富消息」用通用的 `POST /api/conversations/{id}/messages`，
  因为 AI 和人在这个操作上没有区别。
- 「待处理的交互事件」不做轮询接口，AI 通过 WebSocket 的 `action`
  事件实时感知。多一个队列会让「处理过没有」多一层状态，而且容易
  和实时通道不一致。
- 「我能做什么」的 `capabilities` 端点暂不实现；AI 的权限由 token 的
  `scope` 决定，越权时返回明确的错误码。

**偏好未授权的响应**：

```json
{
  "code": "pref.not_granted",
  "message": "用户还没有授权你读取偏好",
  "details": { "hint": "请用户到设置页勾选授权" }
}
```

AI 收到这个应该回一条文字提示用户，而不是反复重试。

### 3.8 健康检查

| 方法 | 路径 | 说明 | 状态 |
|---|---|---|---|
| GET | `/health` | 服务是否活着 | `[已实现]` |

```json
{ "ok": true, "version": "0.2.0" }
```

版本号取自 `CARGO_PKG_VERSION`，随发版变化。

---

## 四、WebSocket

连接：`WS /api/ws`，连接后第一条消息带 token：

```json
{ "type": "auth", "token": "..." }
```

服务端回：

```json
{ "type": "ready", "user_id": "..." }
```

### 事件类型

| 事件 | 方向 | 载荷 |
|---|---|---|
| `message.created` | S→C | `{conversation_id, message}` |
| `message.state_changed` | S→C | `{conversation_id, message_id, scope_key, state}` |
| `action` | S→C | `{conversation_id, message_id, action_type, reply_hint, actor_id, payload}` + `state`（**仅 `shared` 作用域**） |
| `member.joined` | S→C | `{conversation_id, user_id}` |
| `member.left` | S→C | `{conversation_id, user_id}` |
| `member.role_changed` | S→C | `{conversation_id, user_id, role}` |
| `conversation.dissolved` | S→C | `{conversation_id}` |
| `conversation.renamed` | S→C | `{conversation_id, title}` |
| `typing` | 双向 | `{conversation_id, user_id}` |
| `read.updated` | S→C | `{conversation_id, user_id, last_read_seq}` |
| `friend.request_received` | S→C | `{request: {id, from_user_id, to_user_id, message, status, created_at, other}}` |
| `friend.request_accepted` | S→C | `{request_id, friend}` |
| `friend.request_rejected` | S→C | `{request_id}` |
| `friend.removed` | S→C | `{user_id}` |

> `action` 里的 `state` 只在 `scope_key == "shared"` 时才有。`per_user` 状态
> 属于操作者自己，广播出去就是泄露他勾了什么；他自己的那份通过
> `message.state_changed`（带 `scope_key`）单独推给他。

好友事件没有 `conversation_id`（它不属于任何会话），接收方在
`recipient_ids` 里。所以它在实现上不继承会话事件的基类。

**"正在输入"的规则**：
- 客户端在输入框有内容时，每 3 秒发一次 `typing`。
- 服务端广播给同会话其他人，不落库。
- 客户端 5 秒没收到新事件就隐藏提示。

---

## 五、CLI

```bash
# 账号
chat register --handle H --password P [--name N]
chat login --handle H --password P
chat logout
chat whoami

# 好友（handle 一律带 @）
chat friend ls
chat friend add @someone [--message "..."]
chat friend requests              # 收到的申请
chat friend sent                  # 发出的申请
chat friend accept REQUEST_ID
chat friend reject REQUEST_ID
chat friend remove @someone

# 会话
chat conv ls
chat conv new --title T --member @a --member @b
chat conv show ID
chat conv invite --conv ID --user @u
chat conv leave --conv ID
chat conv dissolve --conv ID

# AI 助手账号（人类的操作）：CLI 没有这个子命令，走 HTTP
curl -X POST $SERVER/api/agents \
  -H "Authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"handle":"helper","display_name":"助手","reset_password":"..."}'

# 消息
chat msg send --conv ID --text "..."
chat msg send --conv ID --segment "..." --segment "..." --delay 300
chat msg send --conv ID --rich-file f.json
chat msg send --conv ID --image FILE_ID
chat msg log --conv ID [--after-seq N] [--limit 50]
chat msg get MSG_ID
chat msg prepare --file f.json     # 只净化不发送，用来预校验富消息
chat state set --msg ID --item t1 --value true

# 文件
chat file upload ./a.png          # 打印 file_id，给 --image 用

# 偏好
chat pref get --user U [--key K]
chat pref set --key K --value JSON
chat pref grants
chat pref grant --agent A

# 实时
chat bridge [--conv ID]           # 一行一个 JSON 事件（不是 watch）
```

所有命令支持 `--json`。

**退出码**：

| 码 | 含义 |
|---|---|
| 0 | 成功 |
| 1 | 通用错误 |
| 2 | 参数错误 |
| 3 | 认证错误 |
| 4 | 权限错误 |
| 5 | 冲突（重复、冻结等） |

---

## 六、错误码

错误响应统一形状：

```json
{
  "code": "conv.not_member",
  "message": "你不是这个会话的成员",
  "details": {}
}
```

### 认证

| code | HTTP | 含义 |
|---|---|---|
| `auth.token_missing` | 401 | 没带 token |
| `auth.token_invalid` | 401 | token 无效 |
| `auth.token_expired` | 401 | token 过期 |
| `auth.credentials_invalid` | 401 | 用户名或密码错 |
| `auth.handle_taken` | 409 | handle 已被占用 |

### 权限

| code | HTTP | 含义 |
|---|---|---|
| `conv.not_member` | 403 | 不是成员 |
| `conv.not_admin` | 403 | 需要管理员 |
| `conv.not_owner` | 403 | 需要群主 |
| `conv.cannot_send` | 403 | 不能发消息（已退群/已解散） |
| `conv.cannot_kick` | 403 | 不能踢这个人 |
| `conv.cannot_dissolve` | 403 | 不能解散 |
| `conv.cannot_rename` | 403 | 不能改群名（非群主/管理员，或私聊） |
| `conv.cannot_invite` | 403 | 不能拉人 |
| `conv.agent_cannot_own` | 403 | agent 不能当群主 |
| `conv.agent_action_denied` | 403 | 这个 agent 在该群被禁止此操作 / token scope 不允许 |
| `conv.agent_not_yours` | 403 | 不是它的创建者，不能邀请这个 agent |
| `pref.not_granted` | 403 | 用户没授权读偏好 |
| `pref.grant_target_not_agent` | 403 | 只能把偏好授权给 agent |
| `friend.required` | 403 | 还不是好友，不能新建私聊 |
| `friend.not_recipient` | 403 | 这条申请不是发给你的 |
| `friend.not_sender` | 403 | 只有发起方可以撤回 |
| `agent.not_owner` | 403 | 不是这个 agent 的 owner |
| `agent.agent_cannot_create_agent` | 403 | agent 不能创建 agent |
| `auth.registration_closed` | 403 | 开放注册已关闭 |

### 校验

| code | HTTP | 含义 |
|---|---|---|
| `msg.invalid_segments` | 400 | 分段不合法 |
| `msg.too_large` | 413 | 内容超过上限 |
| `msg.invalid_image` | 400 | 图片消息缺 file_id |
| `rich.invalid` | 400 | 富消息不合法 |
| `rich.invalid_action` | 400 | 动作声明不合法 / payload 超过 64 KB |
| `pref.invalid_key` | 400 | 偏好键不合法 |
| `pref.invalid_value` | 400 | 偏好值不合法 |
| `user.handle_needs_at` | 400 | 查人时用户名要带 `@` |
| `auth.invalid_handle` | 400 | 用户名格式不合法 |
| `auth.invalid_password` | 400 | 密码长度不合规 |
| `conv.invalid_group` | 400 | 群名缺失或超长 |
| `conv.group_too_small` | 400 | 群人数不足（最少 3 人） |
| `conv.group_full` | 400 | 群人数超上限（50 人） |
| `friend.cannot_self` | 400 | 不能把自己加为好友 |
| `friend.message_too_long` | 400 | 申请附言超过 100 字 |
| `file.unsupported_image` | 400 | 图片格式不支持或内容与类型不符 |
| `file.too_large` | 413 | 文件超过上限 |

> 这里只列常用的一批。**完整清单（66 个）见 [`api.md`](api.md) 的「错误码总表」，
> 唯一真值来源是 `rust/crates/chat-common/src/codes.rs`。**

### 冲突

| code | HTTP | 含义 |
|---|---|---|
| `msg.duplicate_id` | 409 | 消息 ID 重复（断网重发） |
| `rich.frozen` | 409 | 富消息已冻结 |
| `conv.dissolved` | 409 | 会话已解散 |
| `agent.quota_exceeded` | 409 | agent 数量超配额 |
| `friend.already_friends` | 409 | 已经是好友 |
| `friend.request_exists` | 409 | 已经发过申请，等对方处理 |
| `friend.request_not_pending` | 409 | 这条申请已经处理过了 |

### 不存在

| code | HTTP | 含义 |
|---|---|---|
| `user.not_found` | 404 | |
| `conv.not_found` | 404 | |
| `msg.not_found` | 404 | |
| `msg.image_not_found` | 404 | 图片文件不存在 |
| `pref.grant_not_found` | 404 | |
| `friend.request_not_found` | 404 | |
| `file.not_found` | 404 | |

---

## 七、应用层用例

每个用例是一个类，构造时注入依赖，调用时接收业务参数。

| 用例 | 签名 | 状态 |
|---|---|---|
| `RegisterUser` | `(handle, password, display_name) -> User` | `[已实现]` |
| `Login` | `(handle, password) -> {token, user}` | `[已实现]` |
| `Logout` | `(token_id) -> None` | `[已实现]` |
| `VerifyToken` | `(raw) -> TokenClaims` | `[已实现]` |
| `WhoAmI` | `(user_id) -> User` | `[已实现]` |
| `CreateConversation` | `(actor, kind, title, member_ids) -> Conversation` | `[已实现]` |
| `InviteMember` | `(actor, conv_id, user_id) -> Membership` | `[已实现]` |
| `ListConversations` | `(actor) -> [ConversationSummary]` | `[已实现]` |
| `GetConversation` | `(actor, conv_id) -> ConversationDetail` | `[已实现]` |
| `LeaveConversation` | `(actor, conv_id) -> None` | `[已实现]` |
| `KickMember` | `(actor, conv_id, user_id) -> None` | `[已实现]` |
| `DissolveConversation` | `(actor, conv_id) -> None` | `[已实现]` |
| `SetRole` | `(actor, conv_id, user_id, role) -> None` | `[已实现]` |
| `SendMessage` | `(actor, conv_id, draft) -> Message` | `[已实现]` |
| `ListHistory` | `(actor, conv_id, after_seq, limit) -> [Message]` | `[已实现]` |
| `PrepareRichMessage` | `(html, css, actions, scope) -> RichContent` | `[已实现]` |
| `DispatchAction` | `(actor, message_id, action) -> ActionResult` | `[已实现]` |

> **实现说明**：计划里的 `SetMessageState` 和 `DispatchAction` 合并成了
> 一个用例。客户端提交的永远是"一个动作"而不是"一份完整状态"——用完整
> 状态覆盖会让并发点击互相覆盖，用动作则每次都在旧状态上叠加。

交互状态的形状：

```json
{ "values": { "t1": true, "t2": false, "note": "文字", "priority": ["high"] } }
```

`toggle_item` 的载荷是 `{"item_id": "t1", "value": true}`，语义是
"把它设置成 true"而不是"翻转"。所以重试安全，双击也不会翻回去。
| `GetPreference` | `(actor, target_user, key) -> value` | `[已实现]` |
| `SetPreference` | `(actor, key, value) -> None` | `[已实现]` |
| `GrantPreference` | `(actor, agent_id) -> None` | `[已实现]` |
| `RevokePreference` | `(actor, agent_id) -> None` | `[已实现]` |
| `CreateAgent` | `(actor, handle, display_name) -> {user, token}` | `[已实现]` |
| `MarkRead` | `(actor, conv_id, seq) -> ReadPosition` | `[已实现]` |
| `SendTyping` | `(actor, conv_id) -> None` | `[已实现]` |
