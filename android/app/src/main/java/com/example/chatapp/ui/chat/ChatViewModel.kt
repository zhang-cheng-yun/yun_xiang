package com.example.chatapp.ui.chat

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import android.util.Log
import com.example.chatapp.data.model.ChatMessageView
import com.example.chatapp.data.model.User
import com.example.chatapp.data.model.parseMemberMap
import com.example.chatapp.data.model.parseMessageList
import com.example.chatapp.data.model.toMessage
import com.example.chatapp.data.remote.ApiException
import com.example.chatapp.data.remote.ChatApi
import com.example.chatapp.data.remote.runApi
import com.example.chatapp.data.remote.NetworkException
import com.example.chatapp.data.remote.int
import com.example.chatapp.data.remote.long
import com.example.chatapp.data.remote.obj
import com.example.chatapp.data.remote.str
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject

/** 最多拉多少条富消息的交互状态。 */
private const val RICH_STATE_FETCH_MAX = 30

/**
 * 一次拉多少条历史消息。
 *
 * 服务端上限是 100，但首屏渲染的 WebView 数量直接影响进群速度。
 * 50 条足够覆盖最近几天的聊天。
 */
private const val HISTORY_LIMIT = 50

data class ChatUiState(
    val title: String = "",
    val messages: List<ChatMessageView> = emptyList(),
    val loading: Boolean = true,
    val sending: Boolean = false,
    /** 正在往上翻更早的页。 */
    val loadingMore: Boolean = false,
    /** 已经翻到最早一页，不用再请求了。 */
    val noMoreHistory: Boolean = false,
    val error: String? = null,
    /** 输入框的内容。放这里而不是 Compose 局部状态，因为发送失败要保留它。 */
    val input: String = "",
    /** 对方正在输入。null 表示没有。 */
    val typingLabel: String? = null,
    /**
     * 会话成员，key 是用户 id。
     *
     * ## 为什么要它
     *
     * 聊天气泡旁边要显示发送者的头像。但消息本身（`ChatMessageView`）
     * 只有 `senderId`，没有头像 URL——消息表里存的是 id，不是快照。
     *
     * 两个选择：
     *
     * 1. 让服务端在每条消息里附带完整的 sender 对象
     * 2. 客户端查一次会话成员，建一个 id → User 的表
     *
     * 选 2，因为：
     * - 一个会话的成员就那么几个人，查一次就够，不会随消息变多而变大
     * - 不需要改服务端和重新部署
     * - 群聊里同一个人发 100 条消息，方案 1 会重复传 100 次他的信息
     *
     * ## 查不到怎么办
     *
     * 用 `[senderId]` 取不到人时，气泡旁边显示首字母占位（灰圈）。
     * 这种情况通常发生在：消息在成员列表加载完之前就渲染出来了。
     * 成员加载完会自动重组，头像会出现。
     */
    val members: Map<String, User> = emptyMap(),
)

/**
 * 一个会话的聊天界面。
 *
 * ## 数据从哪来
 *
 * 1. **历史**：进入时调 `GET /api/conversations/{id}/messages`
 * 2. **实时**：订阅 `AppViewModel.events` 里的 `message.created`
 * 3. **自己发的**：`POST` 成功后服务端也会推一条 `message.created` 给我自己，
 *    但为了「点了发送立刻显示」，本地先乐观插入一条。等推送到了按 id 去重。
 *
 * ## 为什么已读要在两处上报
 *
 * - 进入会话时：把已有的消息全部标为已读
 * - 收到新消息时：如果界面在前台，也标已读
 *
 * 只做第一处的话，用户开着聊天页收到新消息，未读数会一直涨。
 */
class ChatViewModel(
    private val conversationId: String,
    private val title: String,
    private val me: User,
    private val api: ChatApi,
    private val events: SharedFlow<JsonObject>,
    /** 重连成功的通知，收到后补拉一次历史。 */
    private val resync: SharedFlow<Unit>,
    private val onAuthFailed: () -> Unit,
) : ViewModel() {

    private val _state = MutableStateFlow(ChatUiState(title = title))
    val state: StateFlow<ChatUiState> = _state.asStateFlow()

    /** 实时事件的订阅。只在界面可见期间活着，见 [onEnter] / [onLeave]。 */
    private var eventsJob: Job? = null

    /** 已经上报过的已读位置，避免重复发请求。 */
    private var lastReportedRead = 0L

    /** 「正在输入」的节流：最多每 3 秒发一次。 */
    private var lastTypingSentAt = 0L

    /** 正在输入的提示自动消失。 */
    private var typingClearJob: Job? = null

    init {
        loadMembers()
        // 注意：这里**不调 loadHistory**。
        //
        // 原因：`ChatRoute` 用 `viewModel(key = "chat-{id}")` 创建 ViewModel，
        // 这个 key 会被 ViewModelStore 缓存。退出群聊时界面移除了，但
        // ViewModel 还活着。重进时拿到的是**同一个实例**，`init` 不会再跑。
        //
        // 如果 loadHistory 放在这里，就会出现：
        //   退出群聊 → 重进 → 看到的是上次的旧数据（包括旧的富消息勾选状态）
        //   退出应用 → 重进 → 正常（进程死了 ViewModel 也没了）
        //
        // 所以改成由界面在「进入时」显式调用，见 [onEnter]。
        //
        // 注意这里**也不订阅实时事件**：ViewModel 被缓存，订阅留在 init 里
        // 会让离开界面后它还在收消息并上报已读，把未读数吃掉。订阅同样跟着
        // 界面走，见 [onEnter] / [onLeave]。
    }

    /**
     * 加载会话成员，建一张 id → User 的表。
     *
     * ## 为什么单独一个请求
     *
     * 消息里只有 `sender_id`。要显示头像就得知道「这个 id 对应哪个
     * 头像 URL」。查一次成员列表比让服务端在每条消息里重复附带
     * sender 划算——一个群 20 人，1000 条消息里可能只有 20 个人发言，
     * 但每条消息都带一份完整 user 对象的话，传输量会翻好几倍。
     *
     * ## 失败了为什么不报错
     *
     * 成员列表只用来画头像。查不到的话气泡照样显示（只是头像缺了），
     * 为了一个装饰性信息弹错误框，比没头像更烦人。
     *
     * 所以这里静默失败：界面用首字母占位兜底。
     */
    private fun loadMembers() {
        viewModelScope.launch {
            try {
                val response = api.conversation(conversationId)
                val members = parseMemberMap(response)
                _state.update { it.copy(members = members) }
            } catch (e: ApiException) {
                // token 失效是例外——这个必须处理，否则后面的请求全会失败
                if (e.isAuthError) onAuthFailed()
            } catch (e: Exception) {
                // 其它错误静默：头像缺了不影响聊天
            }
        }
    }

    /**
     * 进入会话时调：开始收实时事件，并拉一次历史。
     *
     * ## 为什么订阅放在这里而不是 init
     *
     * `ChatRoute` 用 `viewModel(key = ...)` 创建本类，实例存在 Activity 的
     * ViewModelStore 里，**退出界面不会销毁它**。如果订阅留在 init，离开会话
     * 之后它还在后台收 `message.created`，并且每收到一条就 `reportReadIfNeeded`
     * → 服务端认为用户已经读过 → **只要点进过一次的会话，未读数就再也不会涨**。
     * 顺带每个进过的会话都留一份常驻订阅和 50 条消息，内存只增不减。
     *
     * 所以订阅跟着界面走：[onEnter] 开始，[onLeave] 停。
     */
    fun onEnter() {
        ensureObserving()
        loadHistory()
    }

    /** 开始订阅。重复调用无副作用。 */
    private fun ensureObserving() {
        if (eventsJob?.isActive == true) return
        eventsJob = viewModelScope.launch {
            launch { events.collect { event -> handleEvent(event) } }
            launch {
                // 重连成功：断线期间的消息服务端不会补发，自己拉一次
                resync.collect { loadHistory() }
            }
        }
    }

    private fun handleEvent(event: JsonObject) {
        when (event.str("type")) {
            "message.created" -> {
                val message = event.obj("message")?.toMessage() ?: return
                if (message.conversationId != conversationId) return
                onIncomingMessage(message)
            }

            "typing" -> {
                val userId = event.str("user_id") ?: return
                if (userId == me.id) return
                showTyping()
            }

            // 群名被改了（可能是我改的，也可能是别人改的）。
            // 只处理当前会话的——bridge 会推所有会话的事件。
            "conversation.renamed" -> {
                val cid = event.str("conversation_id")
                val newTitle = event.str("title")
                if (cid == conversationId && newTitle != null) {
                    _state.update { it.copy(title = newTitle) }
                }
            }

            else -> Unit
        }
    }

    /**
     * 读历史。
     *
     * ## 一次拉多少条
     *
     * 50 条。之前是 100（服务端上限），但首屏要渲染的 WebView 数量直接
     * 影响进群速度——虽然 `LazyColumn` 只渲染可见的，消息对象本身和
     * 后续的滚动都会受影响。
     *
     * 50 条足够覆盖「最近几天的聊天」。更早的消息现在拉不到，需要的时候
     * 再加分页（见 docs/roadmap.md 1.3）。
     */
    fun loadHistory() {
        _state.update { it.copy(loading = true, error = null) }

        viewModelScope.launch {
            // before_seq = Long.MAX_VALUE 表示「从最新往前数 N 条」。
            //
            // 不能只传 limit——服务端是 `ORDER BY seq ASC LIMIT ?`，
            // 不传游标时 after_seq 默认 0，返回的是 **seq 最小的 50 条**，
            // 也就是最早的一页。用户进群看到的是几个月前的第一条，
            // 最新的聊天在屏幕外。
            //
            // 症状：会话超过 50 条时「聊天记录丢了一部分」。实际上不是
            // 丢了，是每次都在拉最早的那 50 条，后面的从来没拉过。
            val response = runApi(
                onError = { msg -> _state.update { it.copy(loading = false, error = msg) } },
                onAuthFailed = onAuthFailed,
            ) {
                api.messages(
                    conversationId,
                    beforeSeq = Long.MAX_VALUE,
                    limit = HISTORY_LIMIT,
                )
            } ?: return@launch

            val list = parseMessageList(response)

            // 以服务端返回的这一页为准，只保留本地还没确认的临时消息。
            //
            // 之前是「合并本地缓存 + 服务端这一页」，为的是不丢 WS 推送来
            // 的消息。但 ViewModel 是被缓存的：用户先打开过会话、再去列表里
            // 删掉聊天记录、对方发来新消息让会话回来、然后重新进来 —— 服务端
            // 返回的只有新消息，合并却会把缓存里的旧消息全带回来，看起来
            // 「删掉的聊天记录又出现了」。
            //
            // 服务端返回的窗口本来就是最权威的可见范围：最新 50 条（隐藏线
            // 之前的已经过滤掉）。更早的历史由 loadMore 往上翻。
            _state.update { current ->
                val pending = current.messages.filter { it.id.startsWith("local-") }
                val merged = (list + pending)
                    .distinctBy { it.id }
                    .sortedBy { it.seq }
                current.copy(loading = false, messages = merged, error = null)
            }
            reportReadIfNeeded(list)
            loadRichStates(list)
        }
    }

    /**
     * 拉富消息的交互状态。
     *
     * ## 为什么消息列表接口不带 state
     *
     * 一个群 50 条富消息就是 50 次额外查询。而大部分消息用户不会去点，
     * 全查一遍浪费。所以这里按需拉：只拉最近 [RICH_STATE_FETCH_MAX] 条。
     *
     * ## 为什么要限并发
     *
     * 50 个请求同时发出去会把 OkHttp 的连接池占满，而且树莓派上
     * SQLite 是单写多读，突然来 50 个查询会拖慢别的操作。
     * 用信号量限制同时 5 个。
     *
     * ## 失败怎么办
     *
     * **静默失败**。状态拉不到不影响看消息内容——勾选框会显示成
     * HTML 里 `data-checked` 的默认值。用户点一下就能覆盖。
     */
    private fun loadRichStates(messages: List<ChatMessageView>) {
        val rich = messages.filter { it.kind == "rich" && it.rich != null }.takeLast(RICH_STATE_FETCH_MAX)
        if (rich.isEmpty()) return

        viewModelScope.launch {
            val sem = Semaphore(5)
            val results: List<Pair<String, Map<String, Boolean>>> = rich.map { msg ->
                async {
                    sem.withPermit {
                        runCatching { api.messageState(msg.id) }.getOrNull()
                            ?.let { msg.id to parseRichState(it) }
                    }
                }
            }.awaitAll().filterNotNull()

            if (results.isEmpty()) return@launch

            val byId = results.toMap()
            _state.update { st ->
                st.copy(
                    messages = st.messages.map { m ->
                        val s = byId[m.id]
                        if (s != null) m.copy(richState = s) else m
                    },
                )
            }
        }
    }

    /** 把 `{"state":{"values":{"t1":true}}}` 解析成 `{t1: true}`。 */
    private fun parseRichState(root: JsonObject): Map<String, Boolean> {
        val values = root.obj("state")?.obj("values") ?: return emptyMap()
        val out = mutableMapOf<String, Boolean>()
        for (key in values.keys) {
            // 用 content 判断而不是 isBoolean：kotlinx.serialization 的
            // JsonPrimitive 没有 isBoolean 扩展，直接读字符串更简单。
            val raw = values[key]?.toString()?.trim('"')
            when (raw) {
                "true" -> out[key] = true
                "false" -> out[key] = false
            }
        }
        return out
    }

    /** 输入框内容变化。同时节流地发「正在输入」。 */
    fun onInputChange(value: String) {
        _state.update { it.copy(input = value) }

        val now = System.currentTimeMillis()
        if (value.isNotEmpty() && now - lastTypingSentAt > 3000) {
            lastTypingSentAt = now
            // 由上层（AppViewModel）发，这里只管节流
            onTyping?.invoke(conversationId)
        }
    }

    /**
     * 发图片。
     *
     * ## 为什么字节要由调用方读好
     *
     * 读文件内容是 Android 平台操作（需要 `ContentResolver`）。如果 ViewModel
     * 自己读，它就得依赖 `Context`，变成 `AndroidViewModel`，测试时没法脱离
     * 真机跑。现在 Composable 读好字节传进来，ViewModel 只负责「上传 + 发消息」。
     *
     * ## 流程
     *
     * ```
     * 1. 上传字节 → 拿到 file_id
     * 2. 用 file_id 发一条 image 消息
     * ```
     *
     * 两步分开是因为服务端要求「文件必须先存在」（否则会存下一条永远打不开的
     * 图片消息）。服务端会检查，所以上传失败就直接停，不发消息。
     */
    fun sendImage(bytes: ByteArray, contentType: String, filename: String) {
        if (_state.value.sending) return

        _state.update { it.copy(sending = true, error = null) }

        viewModelScope.launch {
            val sendFailed: (String) -> Unit = { msg ->
                _state.update { it.copy(sending = false, error = msg) }
            }

            // 第一步：上传
            val uploaded = runApi(onError = sendFailed, onAuthFailed = onAuthFailed) {
                api.uploadFile(bytes, contentType, filename)
            } ?: return@launch

            val fileId = uploaded.str("id")
            if (fileId.isNullOrEmpty()) {
                _state.update {
                    it.copy(sending = false, error = "上传成功但服务器没返回文件 ID")
                }
                return@launch
            }

            // 第二步：发消息
            val response = runApi(onError = sendFailed, onAuthFailed = onAuthFailed) {
                api.sendImage(conversationId, fileId)
            } ?: return@launch

            val real = response.obj("message")?.toMessage()

            if (real != null) {
                _state.update { current ->
                    // 和 send() 一样的去重逻辑：服务端会同时用 WebSocket
                    // 广播和 HTTP 响应给同一条消息，不能插两次。
                    //
                    // 注意 sending 一定要复位——之前这里在「消息已存在」
                    // 分支直接返回 current，导致 sending 永远是 true，
                    // 发送按钮一直转圈。
                    if (current.messages.any { it.id == real.id }) {
                        current.copy(sending = false)
                    } else {
                        current.copy(sending = false, messages = current.messages + real)
                    }
                }
                reportReadIfNeeded(listOf(real))
            } else {
                _state.update { it.copy(sending = false) }
            }
        }
    }

    /** 由 RootScreen 注入：真正发 typing 的函数。 */
    var onTyping: ((String) -> Unit)? = null

    /**
     * 在输入框末尾插入 `@某人 `。
     *
     * ## 为什么不处理「插入到光标位置」
     *
     * Compose 的 `OutlinedTextField` 要拿到光标位置得用 `TextFieldValue`
     * 而不是 `String`。那会把整个输入框的状态类型换掉，改动面很大。
     *
     * 实际使用中，「长按头像 @ 人」几乎总是发生在**刚开始打这句话**的
     * 时候（要 @ 谁通常是想先叫他）。插到末尾符合这个习惯。
     *
     * 真要插到光标位置的话，得把 `input: String` 改成
     * `TextFieldValue`，然后 `selection.start` 就是插入点。
     *
     * ## 为什么用 handle 而不是显示名
     *
     * handle 唯一、不会重名、不能改。显示名可以重复（两个人都叫「小明」），
     * 而且随时能改——写进消息里就固化了，以后改名会让人看不懂。
     */
    fun appendMention(user: User) {
        _state.update { current ->
            val cur = current.input
            // 前面有内容且不以空格结尾时补一个空格，避免拼成 "你好@alice"
            val sep = if (cur.isEmpty() || cur.endsWith(" ")) "" else " "
            current.copy(input = cur + sep + "@${user.handle} ")
        }
    }

    /** 发消息。 */
    fun send() {
        val text = _state.value.input.trim()
        if (text.isEmpty() || _state.value.sending) return

        // 乐观插入：本地先生成一条「发送中」的消息，界面立刻显示
        val tempId = "local-${System.currentTimeMillis()}"
        val maxSeq = _state.value.messages.maxOfOrNull { it.seq } ?: 0L
        val optimistic = ChatMessageView(
            id = tempId,
            conversationId = conversationId,
            seq = maxSeq + 1,
            senderId = me.id,
            kind = "text",
            text = text,
            imageUrl = null,
            segments = emptyList(),
            createdAt = System.currentTimeMillis(),
        )

        _state.update {
            it.copy(
                input = "",
                sending = true,
                messages = it.messages + optimistic,
            )
        }

        viewModelScope.launch {
            try {
                val response = api.sendText(conversationId, text)
                val real = response.obj("message")?.toMessage()

                _state.update { current ->
                    // 这里要小心一个竞态：服务端会同时做两件事
                    //
                    //   A. 通过 WebSocket 广播 message.created（包括发给我自己）
                    //   B. 通过这个 HTTP 请求返回 {"message": {...}}
                    //
                    // A 和 B 走两条独立的 TCP 连接，**谁先到没有保证**。
                    //
                    // 如果 A 先到，列表里已经有真实消息了；如果再用 B 的结果
                    // 去「替换」临时消息，就会出现两条 id 相同的消息。
                    // LazyColumn 的 key 必须唯一，重复直接抛异常导致闪退。
                    //
                    // 所以这里分两步：先移除临时消息，再看真实消息在不在。
                    if (real == null) {
                        return@update current.copy(
                            sending = false,
                            messages = current.messages.filterNot { it.id == tempId },
                        )
                    }

                    val withoutTemp = current.messages.filterNot { it.id == tempId }
                    val alreadyThere = withoutTemp.any { it.id == real.id }

                    current.copy(
                        sending = false,
                        messages = if (alreadyThere) withoutTemp else withoutTemp + real,
                    )
                }

                if (real != null) reportReadIfNeeded(listOf(real))
            } catch (e: Exception) {
                // 发送失败。但「HTTP 失败」不等于「消息没发出去」：服务端可能
                // 已经落库并广播成功，只是响应超时 / 连接被掐。那种情况下
                // WS 推送会先到，列表里已经有一条同内容的真实消息了。
                //
                // 这时再把文字塞回输入框，用户会以为没发出去、点一次重发，
                // 对方就收到两遍。所以先确认「服务端是不是其实已经收到了」。
                _state.update { current ->
                    val delivered = current.messages.any {
                        !it.id.startsWith("local-") &&
                            it.senderId == me.id &&
                            it.text == text
                    }
                    if (delivered) {
                        current.copy(
                            sending = false,
                            messages = current.messages.filterNot { it.id == tempId },
                        )
                    } else {
                        current.copy(
                            sending = false,
                            input = text,
                            messages = current.messages.filterNot { it.id == tempId },
                            error = when (e) {
                                is ApiException -> if (e.isAuthError) {
                                    onAuthFailed()
                                    "登录已过期"
                                } else e.displayMessage()
                                is NetworkException -> "发送失败：${e.message}"
                                else -> e.message ?: "发送失败"
                            },
                        )
                    }
                }
            }
        }
    }

    /** 界面侧的错误（比如选图失败）也要能显示在同一个错误条上。 */
    fun reportError(message: String) {
        _state.update { it.copy(error = message) }
    }

    /**
     * 上滑到底时加载更早的一页。
     *
     * 服务端的 `before_seq` 是「只取 seq 严格小于它的消息」，所以拿当前列表
     * 里最小的 seq 当游标，正好接在前面。之前这个函数是空的，超过 50 条的
     * 老会话永远看不到更早的记录——用户会以为聊天记录丢了。
     */
    fun loadMore() {
        if (_state.value.loading || _state.value.loadingMore) return
        if (_state.value.noMoreHistory) return

        val oldestSeq = _state.value.messages
            .firstOrNull { !it.id.startsWith("local-") }
            ?.seq ?: return
        if (oldestSeq <= 1) {
            _state.update { it.copy(noMoreHistory = true) }
            return
        }

        _state.update { it.copy(loadingMore = true) }

        viewModelScope.launch {
            try {
                val response = api.messages(
                    conversationId,
                    beforeSeq = oldestSeq,
                    limit = HISTORY_LIMIT,
                )
                val list = parseMessageList(response)

                _state.update { current ->
                    val merged = (list + current.messages)
                        .distinctBy { it.id }
                        .sortedBy { it.seq }
                    current.copy(
                        loadingMore = false,
                        // 这一页不满，说明到头了，别再请求
                        noMoreHistory = list.size < HISTORY_LIMIT,
                        messages = merged,
                    )
                }
            } catch (e: Exception) {
                _state.update { it.copy(loadingMore = false) }
            }
        }
    }

    // ------------------------------------------------------------------

    private fun onIncomingMessage(message: ChatMessageView) {
        _state.update { current ->
            // 按 id 去重
            if (current.messages.any { it.id == message.id }) return@update current

            // 自己发的消息：WS 推送可能比 HTTP 响应先到。这时列表里有一条
            // 同内容的本地「发送中」消息（id 是 local-<毫秒>，永远不会等于
            // 服务端的 ULID）。直接追加的话，同一句话会显示两遍，直到 HTTP
            // 响应回来才删掉那条临时的。
            //
            // 用「同发送者 + 同文本」认领它：一条消息刚发出时，内容和发送时间
            // 都还没来得及变，这个匹配足够准。
            val pending = current.messages.firstOrNull {
                it.id.startsWith("local-") &&
                    it.senderId == message.senderId &&
                    it.text == message.text
            }
            val withoutPending = if (pending == null) {
                current.messages
            } else {
                current.messages.filterNot { it.id == pending.id }
            }

            current.copy(messages = withoutPending + message)
        }
        reportReadIfNeeded(listOf(message))
        // 收到新消息时清掉「正在输入」
        _state.update { it.copy(typingLabel = null) }
    }

    /** 把「已读到哪」上报给服务端。只在前进时才发。 */
    private fun reportReadIfNeeded(messages: List<ChatMessageView>) {
        val maxSeq = messages.maxOfOrNull { it.seq } ?: return
        if (maxSeq <= lastReportedRead) return
        lastReportedRead = maxSeq

        viewModelScope.launch {
            runCatching { api.markRead(conversationId, maxSeq) }
        }
    }

    /** 显示「对方正在输入」，3 秒后自动消失。 */
    private fun showTyping() {
        _state.update { it.copy(typingLabel = "对方正在输入…") }
        typingClearJob?.cancel()
        typingClearJob = viewModelScope.launch {
            delay(3000)
            _state.update { it.copy(typingLabel = null) }
        }
    }

    /**
     * 界面离开时调。
     *
     * 除了清「正在输入」提示，还要**停掉实时订阅**——不停的话它会在后台
     * 继续收消息并上报已读，把未读数吃掉（见 [onEnter]）。ViewModel 本身
     * 仍然被缓存，所以下次进来 [onEnter] 会重新订阅。
     */
    fun onLeave() {
        typingClearJob?.cancel()
        eventsJob?.cancel()
        eventsJob = null
    }

    /**
     * 用户点了富消息里的某个组件。
     *
     * ## 输入是什么
     *
     * polyfill 拦截点击后跳 `pf://{host}?k=v`，[RichMessageView] 解析出
     * `host` 和全部 query 参数，转成这里的 [type] + [payload]。
     *
     * ```
     * pf://toggle?item=a&value=true
     *   → type = "toggle"
     *   → payload = {item: "a", value: "true"}
     * ```
     *
     * ## 为什么这里要再映射一次
     *
     * `pf://` 的参数名是给 JS 用的（短、好写），服务端期望的是
     * `{item_id, value}` 这种完整名字。映射放在这里，因为：
     *
     * - polyfill 只关心「点到了什么」，不关心服务端的字段名
     * - 服务端的字段名变化只影响这一个函数
     *
     * ## 失败怎么处理
     *
     * **不弹错误条**。富消息的交互失败通常是「消息已冻结」（超过
     * `rich_freeze_after_seconds`）——那时候用户点勾选框没反应是**预期**
     * 行为，弹一个红条反而吓人。只在日志里记一笔。
     */
    fun onRichAction(messageId: String, type: String, payload: Map<String, String>) {
        val (action, body) = when (type) {
            "toggle" -> "toggle_item" to kotlinx.serialization.json.buildJsonObject {
                put("item_id", JsonPrimitive(payload["item"] ?: ""))
                // 字符串 "true" → 布尔 true
                put("value", JsonPrimitive(payload["value"] == "true"))
            }

            "button" -> "button_click" to kotlinx.serialization.json.buildJsonObject {
                put("button_id", JsonPrimitive(payload["id"] ?: ""))
            }

            "form" -> {
                // form_id 兜底。
                //
                // 正常情况下来自 pf-form 的 data-pf-id。但 AI 经常忘写
                // 这个属性——服务端的 require_str 遇到空字符串会直接返回
                // rich.invalid_action（400），用户看到的就是「点了没反应，
                // AI 说没收到」。
                //
                // 用一个固定的兜底值，让「没有 id 的表单」也能提交。
                // 状态会存在 values["form"] 下面，不会和别的表单冲突
                // （一张卡片上极少有两个匿名表单）。
                val formId = payload["id"]?.takeIf { it.isNotBlank() } ?: "form"

                // fields 是 polyfill 用 JSON.stringify 包好的字符串，
                // 这里必须解回对象再发。
                //
                // 之前这里是写死的 JsonObject(emptyMap())，导致
                // **用户填的内容全部丢失**，服务端只能收到空对象。
                val fields = try {
                    kotlinx.serialization.json.Json
                        .parseToJsonElement(payload["fields"] ?: "{}")
                        .jsonObject
                } catch (e: Exception) {
                    Log.w("ChatViewModel", "表单字段不是合法 JSON: ${payload["fields"]}")
                    kotlinx.serialization.json.JsonObject(emptyMap())
                }

                "form_submit" to kotlinx.serialization.json.buildJsonObject {
                    put("form_id", JsonPrimitive(formId))
                    put("fields", fields)
                }
            }

            "input" -> "text_input" to kotlinx.serialization.json.buildJsonObject {
                put("field", JsonPrimitive(payload["field"] ?: ""))
                put("value", JsonPrimitive(payload["value"] ?: ""))
            }

            "select" -> "select_option" to kotlinx.serialization.json.buildJsonObject {
                put("field", JsonPrimitive(payload["field"] ?: ""))
                put(
                    "selected",
                    kotlinx.serialization.json.JsonArray(
                        (payload["selected"] ?: "").split(",").filter { it.isNotBlank() }
                            .map { JsonPrimitive(it) }
                    ),
                )
            }

            else -> {
                Log.w("ChatViewModel", "未知的富消息动作: $type")
                return
            }
        }

        viewModelScope.launch {
            runCatching {
                api.dispatchRichAction(messageId, action, body)
            }.onSuccess { resp ->
                // 把服务端返回的状态写回 ViewModel。
                //
                // 为什么必须写回：界面上的勾选是 WebView 内部的 DOM 状态，
                // ViewModel 里存的那份还是「打开会话时拉到的旧值」。App 切到
                // 后台后系统可能回收 WebView，回来时按 ViewModel 的旧值重建
                // HTML，用户就会看到「刚勾的又变回没勾」。写回之后任何一次
                // 重建都用最新值。
                val updates = parseRichState(resp) + toggleUpdate(type, payload)
                if (updates.isNotEmpty()) {
                    _state.update { st ->
                        st.copy(
                            messages = st.messages.map { m ->
                                if (m.id != messageId) {
                                    m
                                } else {
                                    m.copy(richState = (m.richState ?: emptyMap()) + updates)
                                }
                            },
                        )
                    }
                }
            }.onFailure { e ->
                // 冻结、无权访问这类错误是预期的，不打扰用户
                Log.d("ChatViewModel", "富消息动作未生效（可能是消息已冻结）: ${e.message}")
            }
        }
    }

    /**
     * 兜底：如果服务端响应里没带 state（例如 button_click），至少把用户这次
     * 的意图应用到本地，避免界面和服务端不一致。
     */
    private fun toggleUpdate(type: String, payload: Map<String, String>): Map<String, Boolean> {
        if (type != "toggle") return emptyMap()
        val item = payload["item"] ?: return emptyMap()
        if (item.isBlank()) return emptyMap()
        return mapOf(item to (payload["value"] == "true"))
    }

    /**
     * 从后台切回来时重新拉一次富消息状态。
     *
     * 场景：用户在别的设备/网页上点过卡片，或者系统回收了 WebView 导致本地
     * 渲染落后。重新拉一次让界面和服务端对齐；拉不到就保持现状。
     */
    fun onScreenResumed() {
        val messages = _state.value.messages
        if (messages.any { it.kind == "rich" && it.rich != null }) {
            loadRichStates(messages)
        }
    }

    /** 用户看完错误提示后清掉它。 */
    fun clearError() {
        _state.update { it.copy(error = null) }
    }
}

/** 让编译器知道 [int] / [long] 这些扩展被用到（避免 unused import 警告）。 */
private val unusedHelpers = listOf({ _: JsonObject -> Unit })
