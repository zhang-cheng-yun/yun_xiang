package com.example.chatapp.data.model

import com.example.chatapp.data.BaseUrl
import com.example.chatapp.data.remote.arrayOf
import com.example.chatapp.data.remote.bool
import com.example.chatapp.data.remote.int
import com.example.chatapp.data.remote.long
import com.example.chatapp.data.remote.obj
import com.example.chatapp.data.remote.objOf
import com.example.chatapp.data.remote.str
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put

/**
 * 一个用户。
 *
 * 对应服务端的 `User`。字段和后端完全一致，只是名字转成 Kotlin 风格。
 */
data class User(
    val id: String,
    val handle: String,
    val displayName: String,
    val kind: String,
    val isAdmin: Boolean,
    /**
     * 头像地址。
     *
     * 两种形式：
     * - `/files/<id>` —— 服务端自己的文件，用 [BaseUrl.absolute] 拼成完整 URL
     * - `http(s)://...` —— 外部地址（比如 Gravatar）
     *
     * null 或者空串表示没设头像，界面显示默认图标。
     */
    val avatarUrl: String? = null,
) {
    /** 是不是 AI agent。界面用它显示不同的角标。 */
    val isAgent: Boolean get() = kind == "agent"

    /** 界面上显示的名字：显示名 + @用户名。 */
    val label: String
        get() = if (displayName == handle) "@$handle" else "$displayName @$handle"

    /** 拼好的完整头像 URL。没设头像时是 null。 */
    val avatarFullUrl: String?
        get() = avatarUrl?.takeIf { it.isNotBlank() }?.let { BaseUrl.absolute(it) }
}

/**
 * 会话列表里的一项。
 *
 * 服务端已经把「显示标题」「对方是谁」「最后一条消息」「未读数」都算好了，
 * 客户端直接用。这是 Python/Rust 版就定下的设计——让服务器算，避免前端为
 * 每个会话再查一次成员（N+1 请求）。
 */
data class ConversationSummary(
    val id: String,
    /** `direct` 或 `group` */
    val kind: String,
    /** 群名。私聊是 null。 */
    val title: String?,
    /** 列表上显示的文字：群聊是群名，私聊是对方显示名。 */
    val displayTitle: String,
    /** 私聊的对方。群聊是 null。 */
    val peer: User?,
    /** 最后一条消息的文本。没消息时是 null。 */
    val lastMessageText: String?,
    /** 最后一条消息的 seq。 */
    val lastMessageSeq: Long,
    /** 未读数。 */
    val unreadCount: Int,
    /** 我在这个会话里的角色：owner / admin / member。 */
    val myRole: String,
    /**
     * 群已经解散了。
     *
     * 解散的群在列表上要标出来——不然用户看到的还是原来的群名和最后一条
     * 消息，点进去才发现发不出话。
     *
     * 私聊永远是 false。
     */
    val dissolved: Boolean = false,
) {
    val isGroup: Boolean get() = kind == "group"
    val isDirect: Boolean get() = kind == "direct"
}

// ---------------------------------------------------------------------------
// JSON → 模型
//
// 这些函数放在同一个文件里，因为它们和上面的模型一一对应。
// 服务端加字段时，只有这里要改。
// ---------------------------------------------------------------------------

/** 从 `{user: {...}}` 或直接一个用户对象里读出 [User]。 */
fun parseUser(element: JsonElement?): User? = objOf(element)?.toUser()

/** 把 `{id, handle, display_name, kind, is_admin, avatar_url}` 转成 [User]。 */
fun JsonObject.toUser(): User? {
    val id = str("id") ?: return null
    return User(
        id = id,
        handle = str("handle") ?: "",
        displayName = str("display_name") ?: str("handle") ?: "",
        kind = str("kind") ?: "human",
        isAdmin = bool("is_admin"),
        avatarUrl = str("avatar_url"),
    )
}

/**
 * [User] 转回 JSON，用于存到本地（DataStore）。
 *
 * 字段名和服务端保持一致，这样启动时读出来的 JSON 可以直接用
 * [toUser] 解析，不用写两套序列化逻辑。
 */
fun userToJson(user: User): JsonObject = buildJsonObject {
    put("id", user.id)
    put("handle", user.handle)
    put("display_name", user.displayName)
    put("kind", user.kind)
    put("is_admin", user.isAdmin)
    if (user.avatarUrl != null) {
        put("avatar_url", user.avatarUrl)
    } else {
        put("avatar_url", JsonNull)
    }
}

/**
 * 解析会话列表。
 *
 * 服务端返回 `{conversations: [{conversation, membership, display_title, peer, last_message, unread_count}]}`。
 */
fun parseConversationList(root: JsonObject): List<ConversationSummary> =
    arrayOf(root["conversations"]).mapNotNull { parseConversationSummary(it) }

/**
 * 解析单个会话项。
 *
 * 有两个地方用：
 * - 列表里的每一项
 * - `POST /api/conversations` 的响应（`{conversation: {...}}`，字段更少）
 */
fun parseConversationSummary(item: JsonObject): ConversationSummary? {
    val conv = item.obj("conversation") ?: return null
    val membership = item.obj("membership")
    val lastMessage = item.obj("last_message")

    return ConversationSummary(
        id = conv.str("id") ?: return null,
        kind = conv.str("kind") ?: "direct",
        title = conv.str("title"),
        displayTitle = item.str("display_title")
            ?: conv.str("title")
            ?: "会话",
        peer = parseUser(item["peer"]),
        lastMessageText = lastMessage?.str("text"),
        lastMessageSeq = lastMessage?.long("seq") ?: 0L,
        unreadCount = item.int("unread_count") ?: 0,
        myRole = membership?.str("role") ?: "member",
        // 服务端在列表项顶层给了 dissolved，会话对象里还有 dissolved_at。
        // 两个都认：老版本服务端只有后者。
        dissolved = item.bool("dissolved") ||
            conv["dissolved_at"].let { it != null && it !is JsonNull },
    )
}

/**
 * 富消息的内容。
 *
 * 服务端返回的 `rich` 字段：
 *
 * ```json
 * {
 *   "html": "<div class=\"card\">...</div>",
 *   "css": ".card { background: var(--pf-surface, #fff); }",
 *   "actions": [
 *     {"type": "toggle_item", "selector": "li[data-pf-id]", "id_attr": "data-pf-id"}
 *   ]
 * }
 * ```
 *
 * `html` 和 `css` 已经被服务端过滤过（白名单），客户端不需要再净化。
 */
data class RichContent(
    val html: String,
    val css: String,
    val actions: List<RichAction>,
)

/**
 * 一条交互规则。
 *
 * 含义：「匹配 `selector` 的元素被点击时，触发 `type` 动作，元素的
 * `id_attr` 属性的值就是被操作的 item id」。
 *
 * 例子：
 * ```
 * type = "toggle_item"
 * selector = "li[data-pf-id]"
 * idAttr = "data-pf-id"
 * ```
 * 表示「点任一 `li[data-pf-id]` 时，把它的 `data-pf-id` 值当作 item_id，
 * 发一个 toggle_item 动作」。
 */
data class RichAction(
    val type: String,
    val selector: String,
    val idAttr: String,
)

/** 解析单条消息。 */
data class ChatMessageView(
    val id: String,
    val conversationId: String,
    val seq: Long,
    val senderId: String,
    /** `text` / `rich` / `image` */
    val kind: String,
    /** 纯文本内容。富消息已被服务端剥成文本，图片是 `[图片]` 占位。 */
    val text: String,
    /** 图片消息的完整 URL。其它类型是 null。 */
    val imageUrl: String?,
    /** 分段消息的每一段。单段消息也有一个元素。 */
    val segments: List<MessageSegment>,
    val createdAt: Long,
    /** 富消息的内容。`kind == "rich"` 时非 null。 */
    val rich: RichContent? = null,
    /**
     * 富消息的交互状态：`item_id → 是否勾选`。
     *
     * 列表接口不带这个字段，是 [ChatViewModel] 按需拉的。null 表示「还没拉」
     * 或者「从来没交互过」（服务端返回 `state: null`）。
     */
    val richState: Map<String, Boolean>? = null,
)

data class MessageSegment(val text: String, val delayMs: Long)

fun JsonObject.toMessage(): ChatMessageView? {
    val id = str("id") ?: return null
    return ChatMessageView(
        id = id,
        conversationId = str("conversation_id") ?: "",
        seq = long("seq") ?: 0L,
        senderId = str("sender_id") ?: "",
        kind = str("kind") ?: "text",
        text = str("text") ?: "",
        imageUrl = str("image_url"),
        segments = arrayOf(this["segments"]).map {
            MessageSegment(
                text = it.str("text") ?: "",
                delayMs = it.long("delay_ms") ?: 0L,
            )
        },
        createdAt = long("created_at") ?: 0L,
        rich = obj("rich")?.toRichContent(),
    )
}

/** 把 `rich` 字段解析成 [RichContent]。字段不全时返回 null（当作普通文本消息处理）。 */
fun JsonObject.toRichContent(): RichContent? {
    val html = str("html") ?: return null
    return RichContent(
        html = html,
        css = str("css") ?: "",
        actions = arrayOf(this["actions"]).mapNotNull { a ->
            val type = a.str("type") ?: return@mapNotNull null
            RichAction(
                type = type,
                selector = a.str("selector") ?: "",
                idAttr = a.str("id_attr") ?: "data-pf-id",
            )
        },
    )
}

/** 解析消息列表。 */
fun parseMessageList(root: JsonObject): List<ChatMessageView> =
    arrayOf(root["messages"]).mapNotNull { it.toMessage() }

/**
 * 解析会话成员，返回 `id → User` 的表。
 *
 * 服务端 `GET /api/conversations/{id}` 返回：
 *
 * ```json
 * {
 *   "conversation": {...},
 *   "members": [
 *     {"membership": {...}, "user": {"id": "...", "avatar_url": "/files/...", ...}}
 *   ]
 * }
 * ```
 *
 * ## 为什么返回 Map 而不是 List
 *
 * 聊天界面渲染每条消息时都要问「这个 sender_id 是谁」。用 List 的话
 * 每条消息都要遍历一遍成员（O(n×m)）；用 Map 是 O(1)。
 *
 * 一个 500 人的大群、1000 条消息，前者是 50 万次比较，后者是 1000 次
 * 查表。虽然 Compose 有重组优化不会真的每条都算，但没必要留这个坑。
 *
 * ## 已退群的成员
 *
 * 成员列表包含 `left_at` 非 null 的人（历史消息里还有他们）。这里
 * **全部收进 map**，因为聊天记录要显示「谁说的」，退群的人说过的话
 * 仍然要能显示名字和头像。
 */
fun parseMemberMap(root: JsonObject): Map<String, User> {
    val result = mutableMapOf<String, User>()
    // 用 arrayOf(root["members"]) 而不是 root.array("members")：
    // 两者等价，但 `arrayOf` 在这个文件里已经 import 了，少一行 import。
    for (item in arrayOf(root["members"])) {
        val user = item.obj("user")?.toUser() ?: continue
        result[user.id] = user
    }
    return result
}

// ---------------------------------------------------------------------------
// 好友
// ---------------------------------------------------------------------------

/** 一个好友。 */
data class Friend(
    val user: User,
    /** 成为好友的时间（毫秒）。 */
    val since: Long,
)

/**
 * 一条好友申请。
 *
 * `other` 是「对方」：
 * - 对收到的人来说是发送者
 * - 对发出的人来说是接收者
 *
 * 服务端在响应里已经把 `other` 填好了，客户端不用自己判断方向。
 */
data class FriendRequest(
    val id: String,
    val fromUserId: String,
    val toUserId: String,
    val message: String?,
    /** `pending` / `accepted` / `rejected` / `withdrawn` */
    val status: String,
    val createdAt: Long,
    val other: User?,
) {
    val isPending: Boolean get() = status == "pending"

    /** 界面显示的说明文字。 */
    val statusLabel: String
        get() = when (status) {
            "pending" -> "等待处理"
            "accepted" -> "已同意"
            "rejected" -> "已拒绝"
            "withdrawn" -> "已撤回"
            else -> status
        }
}

fun parseFriendList(root: JsonObject): List<Friend> =
    arrayOf(root["friends"]).mapNotNull { item ->
        val user = parseUser(item["user"]) ?: return@mapNotNull null
        Friend(user = user, since = item.long("since") ?: 0L)
    }

fun parseFriendRequests(root: JsonObject): List<FriendRequest> =
    arrayOf(root["requests"]).mapNotNull { item ->
        val id = item.str("id") ?: return@mapNotNull null
        FriendRequest(
            id = id,
            fromUserId = item.str("from_user_id") ?: "",
            toUserId = item.str("to_user_id") ?: "",
            message = item.str("message"),
            status = item.str("status") ?: "pending",
            createdAt = item.long("created_at") ?: 0L,
            other = parseUser(item["other"]),
        )
    }

/** 读 JSON 元素里的字符串内容，是 JSON null 时返回 null。 */
private fun JsonElement.asStringOrNull(): String? =
    if (this is JsonPrimitive) contentOrNull else null
