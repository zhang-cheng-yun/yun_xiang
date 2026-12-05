package com.example.chatapp.data.remote

import com.example.chatapp.data.BaseUrl
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.put
import java.net.URLEncoder

/**
 * 服务端 API 的封装。
 *
 * ## 和 JS 版 `api.js` 的对应关系
 *
 * 方法一一对应，只是 Kotlin 用 suspend 函数、参数有类型。
 *
 * ## 为什么返回值是 `JsonObject` 而不是强类型 data class
 *
 * 全部转成 data class 需要 40 多个类，而且服务端加字段就要改。
 * 现在的做法是：**列表项用 `JsonObject` 保持灵活，具体字段在 UI 层按需读**。
 *
 * 等 A3 写消息界面时，如果发现某个对象反复被读，再给它写 data class。
 *
 * ## 为什么路径参数要 encode
 *
 * 用户名可能包含特殊字符（比如 `@alice` 里的 `@` 在 URL 里有含义）。
 * `encodeURIComponent` 的等价物是 `URLEncoder.encode`，但后者把空格编成
 * `+` 而不是 `%20`，所以要替换一下。
 */
class ChatApi(private val http: HttpClient) {

    /**
     * 探测一个地址上的服务器是否可用。
     *
     * 用来在「服务器设置」界面里点「测试连接」。
     *
     * ## 为什么用 `/health` 而不是 `/api/me`
     *
     * `/health` 不需要登录，返回 `{"ok":true,"version":"0.1.0"}`。
     * 用户可能还没登录就要测地址，用 `/api/me` 会返回 401，
     * 分不清「地址错了」和「没登录」。
     *
     * ## 这里要区分三类失败
     *
     * 1. **网络不通**：DNS 解析失败、连接超时、连接被拒
     * 2. **连上了但不是我们的服务器**：返回的不是 `{"ok":...}`
     * 3. **服务器正常**
     *
     * 第 2 类容易被忽略：用户填了 `http://192.168.1.1`（路由器管理页），
     * 能连上，但返回的是 HTML。不区分的话用户会以为「地址对了」。
     */
    suspend fun healthAt(baseUrl: String): com.example.chatapp.ui.server.TestResult {
        val url = baseUrl.trimEnd('/') + "/health"

        return try {
            val response = http.getAbsolute(url)
            if (response.bool("ok") == true) {
                val version = response.str("version") ?: "未知版本"
                com.example.chatapp.ui.server.TestResult.Success(version)
            } else {
                com.example.chatapp.ui.server.TestResult.Failure(
                    "连上了，但返回的不是聊天服务器的响应（缺少 ok 字段）。确认地址和端口对不对。"
                )
            }
        } catch (e: NetworkException) {
            com.example.chatapp.ui.server.TestResult.Failure(
                translateNetworkError(e, baseUrl)
            )
        } catch (e: ApiException) {
            com.example.chatapp.ui.server.TestResult.Failure(
                "服务器返回了错误（HTTP ${e.status}）：${e.message ?: ""}"
            )
        } catch (e: Exception) {
            com.example.chatapp.ui.server.TestResult.Failure(e.message ?: "未知错误")
        }
    }

    /**
     * 把网络异常翻译成人能看懂的话。
     *
     * OkHttp 的异常信息是英文的（`Failed to connect to /10.0.2.2:8001`），
     * 直接给用户看没意义。这里按常见原因给出具体的排查方向。
     */
    private fun translateNetworkError(e: NetworkException, baseUrl: String): String {
        val detail = e.cause?.message.orEmpty().lowercase()
        return when {
            detail.contains("timeout") || detail.contains("timed out") ->
                "连接超时。服务器没启动、防火墙挡住了，或者手机不在同一个网络里。"

            detail.contains("connection refused") ->
                "连接被拒绝。地址能通，但那个端口上没有服务在跑。检查端口号（通常是 8001）。"

            detail.contains("unable to resolve host") || detail.contains("no address") ->
                "域名解析不了。检查拼写，或者域名还没生效（刚买的域名要等 10 分钟到几小时）。"

            detail.contains("network is unreachable") ->
                "网络不可达。如果填的是 IPv6 地址，确认手机用的是移动数据或支持 IPv6 的 WiFi。"

            detail.contains("ssl") || detail.contains("certificate") ->
                "HTTPS 证书有问题。如果服务器没配证书，用 http:// 而不是 https://。"

            else ->
                "连不上 $baseUrl。${e.message ?: ""}"
        }
    }

    // ------------------------------------------------------------------
    // 身份
    // ------------------------------------------------------------------

    /** 注册。第一个注册的用户自动成为管理员。 */
    suspend fun register(handle: String, password: String, displayName: String?): JsonObject =
        http.request("POST", "/api/auth/register", jsonBody {
            put("handle", handle)
            put("password", password)
            put("display_name", displayName ?: handle)
        })

    /** 登录。返回 `{ok, token, expires_at, user}`。 */
    suspend fun login(handle: String, password: String): JsonObject =
        http.request("POST", "/api/auth/login", jsonBody {
            put("handle", handle)
            put("password", password)
        })

    suspend fun logout() = http.request("POST", "/api/auth/logout")

    /** 查当前身份。返回 `{user}`。 */
    suspend fun me(): JsonObject = http.request("GET", "/api/me")

    /**
     * 修改自己的资料。
     *
     * ## 三个参数的三态含义
     *
     * 服务端要能区分「不改这个字段」和「把它清空」，所以两个参数都是可空的：
     *
     * ```
     * updateProfile(displayName = "新名字", avatarUrl = null)
     *   → {"display_name": "新名字"}       只改名字，头像不动
     *
     * updateProfile(displayName = null, avatarUrl = "/files/abc")
     *   → {"avatar_url": "/files/abc"}     只改头像
     *
     * updateProfile(displayName = null, avatarUrl = "")
     *   → {"avatar_url": ""}               清空头像（服务端把空串当清空）
     * ```
     *
     * **注意**：`avatarUrl = null` 表示「不改」，`avatarUrl = ""` 才是「清空」。
     * 这个区别容易搞混，调用时要想清楚。
     *
     * ## 为什么不能改用户名
     *
     * `handle` 是登录凭据，也是别人找你的唯一标识。改了会导致所有 `@旧名字`
     * 失效、好友列表里的引用对不上。显示名可以随便改，因为它只是显示用的。
     */
    suspend fun updateProfile(
        displayName: String? = null,
        avatarUrl: String? = null,
    ): JsonObject = http.request("PATCH", "/api/me", jsonBody {
        putIfNotNull("display_name", displayName)
        // avatarUrl 非 null 时一定要写进去（哪怕是空串），
        // 空串是「清空头像」的约定
        if (avatarUrl != null) {
            put("avatar_url", avatarUrl)
        }
    })

    /**
     * 按 `@用户名` 查人。
     *
     * **必须带 `@`**。不带会返回 `user.handle_needs_at`。
     * 返回值是 `{user}`。
     */
    suspend fun findUser(query: String): JsonObject =
        http.request("GET", "/api/users/${encode(query)}")

    // ------------------------------------------------------------------
    // Agent（我创建的 AI 助手）
    // ------------------------------------------------------------------

    /**
     * 列出我创建的 agent。返回 `{agents: [{user}]}`。
     *
     * **不含已删除的**——删掉的不会出现在这里。
     */
    suspend fun listAgents(): JsonObject = http.request("GET", "/api/agents")

    /**
     * 创建一个 agent。
     *
     * ## 三个参数
     *
     * - `handle`：登录名，就是别人 `@` 它时用的那个。**创建后不能改**。
     * - `displayName`：显示名。可以留空，留空时用 handle。
     * - `resetPassword`：**重置密码**，8 位以上。
     *
     * ## resetPassword 不是登录密码
     *
     * 它只能用来换新 token（`POST /api/agents/{handle}/reset-token`），
     * 不能调 `/api/auth/login`。用 `kind` 区分：
     *
     * ```
     * kind == Human  →  password_hash 是登录密码
     * kind == Agent  →  password_hash 是重置密码
     * ```
     *
     * ## 返回的 token 只出现一次
     *
     * 服务端不存明文，只存哈希。丢了没有任何办法还原——但可以用
     * [resetAgentToken] 换一个新的（这是和以前最大的区别：
     * 以前只能删掉重建，重建会换 id，好友关系和历史消息全断）。
     */
    suspend fun createAgent(
        handle: String,
        displayName: String?,
        resetPassword: String,
    ): JsonObject = http.request("POST", "/api/agents", jsonBody {
        put("handle", handle)
        if (!displayName.isNullOrBlank()) {
            put("display_name", displayName)
        }
        put("reset_password", resetPassword)
    })

    /**
     * 重置 agent 的 token。
     *
     * ## 两种验证方式
     *
     * Android 端**只用方式 A**（带着当前登录用户的 token），因为用户已经
     * 登录了，不需要再输密码。方式 B（`reset_password`）留给
     * 「把 agent 交给别人运维」的场景，在命令行里用。
     *
     * 服务端支持两种，传 `resetPassword = null` 就是走方式 A。
     *
     * ## 旧 token 会立刻失效
     *
     * 这是重置的核心语义。如果 agent 正在跑，它下一次请求就会 401，
     * 需要用新 token 重启。
     */
    suspend fun resetAgentToken(
        handle: String,
        resetPassword: String? = null,
    ): JsonObject = http.request(
        "POST",
        "/api/agents/${encode(handle)}/reset-token",
        jsonBody {
            if (resetPassword != null) {
                put("reset_password", resetPassword)
            }
        },
    )

    /**
     * 软删除一个 agent。
     *
     * ## 删除之后
     *
     * - 它的 token 立刻失效
     * - 从「我的 agent」列表里消失
     * - 查不到（`GET /api/users/@handle` → 404）
     * - **但历史消息保留**——会话里它发过的消息还在
     * - handle 仍被占用（防止别人注册同名冒充）
     *
     * 重复删除返回 200，不报错。
     */
    suspend fun deleteAgent(handle: String): JsonObject =
        http.request("DELETE", "/api/agents/${encode(handle)}")

    // ------------------------------------------------------------------
    // 会话
    // ------------------------------------------------------------------

    /** 会话列表。返回 `{conversations: [{conversation, membership, display_title, peer, last_message, unread_count}]}`。 */
    suspend fun conversations(): JsonObject = http.request("GET", "/api/conversations")

    /**
     * 新建会话。
     *
     * @param kind `"direct"` 或 `"group"`
     * @param title 群名。私聊传 null
     * @param memberIds 成员的用户 ID（不是用户名）
     */
    suspend fun createConversation(
        kind: String,
        title: String?,
        memberIds: List<String>,
    ): JsonObject = http.request("POST", "/api/conversations", jsonBody {
        put("kind", kind)
        putIfNotNull("title", title)
        put("member_ids", JsonArray(
            memberIds.map { JsonPrimitive(it) }
        ))
    })

    /** 会话详情。返回 `{conversation, members: [{user, membership}]}`。 */
    suspend fun conversation(id: String): JsonObject =
        http.request("GET", "/api/conversations/${encode(id)}")

    /**
     * 改群名。
     *
     * 只有群主和管理员能改（`conv.cannot_rename` 403）。
     * 私聊也能调但一定被拒——私聊的标题是对方的显示名，动态算的，
     * 不存在「改私聊名字」这回事。
     *
     * 改完服务端会推 `conversation.renamed` 事件给所有在线成员。
     */
    suspend fun renameConversation(conversationId: String, title: String): JsonObject =
        http.request("PATCH", "/api/conversations/${encode(conversationId)}", jsonBody {
            put("title", title)
        })

    /** 邀请成员。 */
    suspend fun inviteMember(conversationId: String, userId: String): JsonObject =
        http.request("POST", "/api/conversations/${encode(conversationId)}/members", jsonBody {
            put("user_id", userId)
        })

    /** 退出会话。 */
    suspend fun leaveConversation(conversationId: String): JsonObject =
        http.request("POST", "/api/conversations/${encode(conversationId)}/leave")

    /** 踢人。需要管理员或群主。 */
    suspend fun kickMember(conversationId: String, userId: String): JsonObject =
        http.request("DELETE", "/api/conversations/${encode(conversationId)}/members/${encode(userId)}")

    /** 解散群。只有群主能。 */
    suspend fun dissolveConversation(conversationId: String): JsonObject =
        http.request("POST", "/api/conversations/${encode(conversationId)}/dissolve")

    /** 改角色。`role` 是 `"owner"` / `"admin"` / `"member"`。 */
    /**
     * 删除聊天记录（只影响自己）。
     *
     * 服务端把「隐藏到当前最后一条的 seq」记下来，之后查历史时过滤掉
     * 更早的消息。消息本身不删，别人那边不受影响。
     *
     * 删完会话会从列表消失；有新消息时自动重新出现（但老消息仍不可见）。
     */
    suspend fun hideMessages(conversationId: String): JsonObject =
        http.request("DELETE", "/api/conversations/${encode(conversationId)}/messages")

    /**
     * 删除会话（只影响自己）。
     *
     * 和 [hideMessages] 的区别：这个不会因为新消息而回来。
     * 服务端只允许已解散的群这么做——`conv.not_dissolved`（409）。
     */
    suspend fun hideConversation(conversationId: String): JsonObject =
        http.request("DELETE", "/api/conversations/${encode(conversationId)}")

    suspend fun setRole(conversationId: String, userId: String, role: String): JsonObject =
        http.request("PUT", "/api/conversations/${encode(conversationId)}/roles/${encode(userId)}", jsonBody {
            put("role", role)
        })

    // ------------------------------------------------------------------
    // 消息
    // ------------------------------------------------------------------

    /**
     * 读历史。
     *
     * ## 两个游标
     *
     * 服务端的查询是 `seq` 升序 + LIMIT，所以两个方向的语义不同：
     *
     * - `afterSeq`：取 seq **大于**它的前 N 条（往后翻，增量同步用）
     * - `beforeSeq`：取 seq **小于**它的最后 N 条（往前翻，看更早的历史）
     *
     * ## 为什么首次进群必须传 beforeSeq
     *
     * 不传的话 `afterSeq` 默认 0，服务端返回的是 **seq 最小的 N 条**——
     * 也就是最早的一页。用户看到的是几个月前的第一条消息，最新的聊天
     * 反而在屏幕外。
     *
     * 之前就是这么写的（只传 limit），结果：
     *
     *     会话 100 条 → 每次进群只拿到 seq 1-50
     *                  → 最新的 51-100 从来没显示过
     *
     * 第一次看起来「更全」是因为 WS 推送临时补了几条。
     *
     * @param afterSeq 往后翻的游标，默认 0（从头）
     * @param beforeSeq 往前翻的游标，默认 null（不启用）
     * @param limit 最多几条
     */
    suspend fun messages(
        conversationId: String,
        afterSeq: Long = 0,
        beforeSeq: Long? = null,
        limit: Int = 100,
    ): JsonObject = http.request(
        "GET",
        "/api/conversations/${encode(conversationId)}/messages" +
            "?after_seq=$afterSeq&limit=$limit" +
            (beforeSeq?.let { "&before_seq=$it" } ?: ""),
    )

    /** 发文本消息。 */
    suspend fun sendText(conversationId: String, text: String): JsonObject =
        http.request("POST", "/api/conversations/${encode(conversationId)}/messages", jsonBody {
            put("kind", "text")
            put("text", text)
        })

    /**
     * 发分段消息。
     *
     * @param segments 每段的文本
     * @param delayMs 每段之间的延迟（毫秒），客户端逐句播放用
     */
    suspend fun sendSegments(
        conversationId: String,
        segments: List<String>,
        delayMs: Long = 300,
    ): JsonObject = http.request("POST", "/api/conversations/${encode(conversationId)}/messages", jsonBody {
        put("kind", "text")
        put("segments", JsonArray(
            segments.map { text ->
                jsonBody {
                    put("text", text)
                    put("delay_ms", delayMs)
                }
            }
        ))
    })

    /** 发图片消息。`fileId` 来自 [uploadFile]。 */
    suspend fun sendImage(conversationId: String, fileId: String): JsonObject =
        http.request("POST", "/api/conversations/${encode(conversationId)}/messages", jsonBody {
            put("kind", "image")
            put("file_id", fileId)
        })

    /** 读单条消息。 */
    suspend fun message(messageId: String): JsonObject =
        http.request("GET", "/api/messages/${encode(messageId)}")

    // ------------------------------------------------------------------
    // 已读
    // ------------------------------------------------------------------

    /** 标记已读到 `seq`。 */
    suspend fun markRead(conversationId: String, seq: Long): JsonObject =
        http.request("POST", "/api/conversations/${encode(conversationId)}/read", jsonBody {
            put("seq", seq)
        })

    /** 读某会话的已读位置。返回 `{reads: [{user_id, last_read_seq, updated_at}]}`。 */
    suspend fun readPositions(conversationId: String): JsonObject =
        http.request("GET", "/api/conversations/${encode(conversationId)}/reads")

    // ------------------------------------------------------------------
    // 好友
    // ------------------------------------------------------------------

    /** 好友列表。返回 `{friends: [{user, since}]}`。 */
    suspend fun friends(): JsonObject = http.request("GET", "/api/friends")

    /** 删好友。 */
    suspend fun removeFriend(userId: String): JsonObject =
        http.request("DELETE", "/api/friends/${encode(userId)}")

    /** 收到的申请。返回 `{requests: [{id, from_user_id, to_user_id, message, status, other}]}`。 */
    suspend fun incomingRequests(): JsonObject = http.request("GET", "/api/friends/requests")

    /** 我发出的申请。 */
    suspend fun outgoingRequests(): JsonObject =
        http.request("GET", "/api/friends/requests/outgoing")

    /** 发好友申请。 */
    suspend fun sendFriendRequest(toUserId: String, message: String?): JsonObject =
        http.request("POST", "/api/friends/requests", jsonBody {
            put("to_user_id", toUserId)
            putIfNotNull("message", message)
        })

    suspend fun acceptFriendRequest(requestId: String): JsonObject =
        http.request("POST", "/api/friends/requests/${encode(requestId)}/accept")

    suspend fun rejectFriendRequest(requestId: String): JsonObject =
        http.request("POST", "/api/friends/requests/${encode(requestId)}/reject")

    /** 撤回自己发出的申请。 */
    suspend fun withdrawFriendRequest(requestId: String): JsonObject =
        http.request("DELETE", "/api/friends/requests/${encode(requestId)}")

    // ------------------------------------------------------------------
    // 偏好
    // ------------------------------------------------------------------

    /** 全部偏好。返回 `{preferences: {key: {value}}}`。 */
    suspend fun preferences(): JsonObject = http.request("GET", "/api/preferences")

    /** 读一个键。返回 `{key, value}`。 */
    suspend fun preference(key: String): JsonObject =
        http.request("GET", "/api/preferences/${encode(key)}")

    /** 写偏好。`value` 是 JSON 对象。 */
    suspend fun setPreference(key: String, value: JsonObject): JsonObject =
        http.request("PUT", "/api/preferences/${encode(key)}", jsonBody {
            put("value", value)
        })

    suspend fun deletePreference(key: String): JsonObject =
        http.request("DELETE", "/api/preferences/${encode(key)}")

    /** 列出我授权了哪些 agent。返回 `{agents: [user_id]}`。 */
    suspend fun grants(): JsonObject = http.request("GET", "/api/preferences/grants")

    /** 给 agent 授权读我的偏好。 */
    suspend fun grantPreference(agentId: String): JsonObject =
        http.request("POST", "/api/preferences/grants", jsonBody {
            put("agent_id", agentId)
        })

    suspend fun revokePreference(agentId: String): JsonObject =
        http.request("DELETE", "/api/preferences/grants/${encode(agentId)}")

    // ------------------------------------------------------------------
    // 文件
    // ------------------------------------------------------------------

    /**
     * 上传文件。
     *
     * 返回 `{id, url, filename, content_type, size, created_at}`。
     * 拿 `id` 去调 [sendImage] 就能发图片消息。
     */
    suspend fun uploadFile(bytes: ByteArray, contentType: String, filename: String): JsonObject =
        http.upload("/api/files", bytes, contentType, filename)

    /** 把相对图片地址（`/files/xxx`）拼成完整 URL。 */
    fun imageUrl(path: String): String = BaseUrl.absolute(path)

    /**
     * 读一条消息的交互状态。
     *
     * 返回 `{"state": {"values": {"t1": true}}}` 或 `{"state": null}`。
     *
     * ## 为什么要单独请求
     *
     * 消息列表接口**不带** `state`——一个群里 50 条富消息就是 50 次额外
     * 查询，列表会变慢。而实际上大部分消息用户不会去点，所以按需拉：
     * 只对「屏幕上看得见的富消息」拉状态。
     *
     * ## 为什么是 per_user
     *
     * `state_scope: "per_user"` 的消息每人一份状态（我勾了什么只有我知道）。
     * `shared` 的消息所有人共享一份。服务端按当前 token 自动返回对应的那份。
     */
    suspend fun messageState(messageId: String): JsonObject =
        http.request("GET", "/api/messages/${encode(messageId)}/state")

    /**
     * 提交一次富消息的交互动作。
     *
     * 服务端接口是 `POST /api/messages/{id}/state`，请求体：
     * ```json
     * { "action": "toggle_item", "payload": { "item_id": "a", "value": true } }
     * ```
     *
     * ## 五种动作
     *
     * | action | payload |
     * |---|---|
     * | `toggle_item` | `{item_id, value: bool}` |
     * | `button_click` | `{button_id, payload?}` |
     * | `form_submit` | `{form_id, fields}` |
     * | `text_input` | `{field, value}` |
     * | `select_option` | `{field, selected}` |
     *
     * ## 为什么 `toggle_item` 是幂等的
     *
     * 它的语义是「设成什么」而不是「翻转」。网络重试时传同样的
     * `value` 结果一样，不会因为重试把勾选翻回去。
     *
     * @param payload 已经是**服务端期望的形状**（调用方负责映射）。
     *                比如 polyfill 发来的是 `{item: "a", value: "true"}`，
     *                调用方要先转成 `{item_id: "a", value: true}`
     */
    suspend fun dispatchRichAction(
        messageId: String,
        action: String,
        payload: kotlinx.serialization.json.JsonObject,
    ): JsonObject = http.request("POST", "/api/messages/${encode(messageId)}/state", jsonBody {
        put("action", action)
        put("payload", payload)
    })

    private companion object {
        /**
         * URL 编码路径参数。
         *
         * `URLEncoder.encode` 是按表单规则编码的，空格会变成 `+`，
         * 而路径里应该用 `%20`。所以要替换。
         */
        fun encode(value: String): String =
            URLEncoder.encode(value, "UTF-8").replace("+", "%20")
    }
}
