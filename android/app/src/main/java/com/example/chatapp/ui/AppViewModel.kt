package com.example.chatapp.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.example.chatapp.data.BaseUrl
import com.example.chatapp.data.ServerConfigStore
import com.example.chatapp.data.SessionStore
import com.example.chatapp.data.model.User
import com.example.chatapp.data.model.toUser
import com.example.chatapp.data.model.userToJson
import com.example.chatapp.data.remote.ChatApi
import com.example.chatapp.data.remote.ChatSocket
import com.example.chatapp.data.remote.SocketStatus
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject

/**
 * 全局登录状态。
 *
 * 界面根据它决定显示登录页还是主界面。
 */
sealed interface AppState {
    /** 启动中，还在读本地存储。这时候显示一个加载指示。 */
    data object Loading : AppState

    /**
     * 还没配服务器地址。
     *
     * 首次安装时是这个状态。用户填完地址、验证能连上之后才进登录页。
     */
    data object ServerNeeded : AppState

    /** 没登录（或者 token 失效了）。 */
    data object LoggedOut : AppState

    /** 已登录。 */
    data class LoggedIn(val user: User) : AppState
}

/**
 * 应用级 ViewModel。
 *
 * ## 它管三件事
 *
 * 1. **当前是否登录、登录的是谁**
 * 2. **WebSocket 连接的生命周期**（登录后连，退出时断）
 * 3. **把实时事件广播给所有界面**
 *
 * ## 为什么 WebSocket 放在这里
 *
 * 聊天和会话列表都需要实时事件：
 * - 会话列表：收到新消息要更新「最后一条消息」和未读数
 * - 聊天界面：收到新消息要插到列表末尾
 *
 * 如果每个界面自己连一个 WebSocket，服务端会看到同一个用户开了 N 条连接，
 * 而且每个界面都要自己处理重连。放在这里连一次，事件通过 [events] 广播。
 *
 * ## 事件流的缓冲
 *
 * `MutableSharedFlow(extraBufferCapacity = 64)`：
 * - 没有订阅者时事件直接丢弃（不阻塞）
 * - 有订阅者时缓冲 64 条，界面来得及处理
 *
 * 64 是经验值：一次网络抖动最多积压十几条消息，
 * 64 足够覆盖，又不会占太多内存。
 */
class AppViewModel(
    private val session: SessionStore,
    private val serverConfig: ServerConfigStore,
    private val api: ChatApi,
) : ViewModel() {

    private val _state = MutableStateFlow<AppState>(AppState.Loading)
    val state: StateFlow<AppState> = _state.asStateFlow()

    /** WebSocket 连接状态。界面用它显示「在线 / 重连中」。 */
    private val _socketStatus = MutableStateFlow(SocketStatus.Offline)
    val socketStatus: StateFlow<SocketStatus> = _socketStatus.asStateFlow()

    /** 服务端推来的实时事件（`message.created` / `typing` / `read.updated` 等）。 */
    private val _events = MutableSharedFlow<JsonObject>(extraBufferCapacity = 64)
    val events: SharedFlow<JsonObject> = _events.asSharedFlow()

    /**
     * 「连接刚从断开变回在线」的通知。
     *
     * 断线期间的消息服务端不会补发（它只推给当时在线的连接）。所以重连成功
     * 之后，打开着的聊天页必须自己再拉一次历史，否则那段时间的消息永远不见。
     *
     * 之前 `ChatSocket` 的注释写「这一步由 ChatRepository 负责」，但仓库里
     * 根本没有这个类——没人补拉。
     */
    private val _resync = MutableSharedFlow<Unit>(extraBufferCapacity = 1)
    val resync: SharedFlow<Unit> = _resync.asSharedFlow()

    private var socket: ChatSocket? = null

    /**
     * 启动时读本地存储，决定初始状态。
     *
     * 在 `RootScreen` 的 `LaunchedEffect` 里调一次。
     *
     * 顺序很重要：
     *
     * ```
     * 1. 先读服务器地址 → 没有就显示「填地址」页面
     * 2. 把地址设进 BaseUrl（之后的 HTTP / WebSocket 都用它）
     * 3. 再读 token    → 没有就显示登录页
     * 4. 都齐了 → 进主界面
     * ```
     *
     * 第 1 步必须在第 3 步之前：没有地址的话，就算本地有 token 也没用，
     * 任何请求都会打到一个空的 URL 上。
     */
    fun bootstrap() {
        viewModelScope.launch {
            // 第一步：服务器地址
            val serverUrl = serverConfig.serverUrl()
            if (serverUrl.isNullOrEmpty()) {
                _state.value = AppState.ServerNeeded
                return@launch
            }
            BaseUrl.set(serverUrl)

            // 第二步：登录状态
            val token = session.token()
            val userJson = session.userJson()

            if (token.isNullOrEmpty() || userJson.isNullOrEmpty()) {
                _state.value = AppState.LoggedOut
                return@launch
            }

            val user = runCatching {
                Json.parseToJsonElement(userJson).jsonObject.toUser()
            }.getOrNull()

            if (user != null) {
                _state.value = AppState.LoggedIn(user)
                connectSocket()
            } else {
                // 存的内容坏了（换版本、手动改过）。清掉，重新登录。
                session.clear()
                _state.value = AppState.LoggedOut
            }
        }
    }

    /**
     * 用户在「服务器设置」里保存了新地址。
     *
     * 地址变了之后要：
     * 1. 断掉旧连接（旧地址的 WebSocket 没意义了）
     * 2. 更新 [BaseUrl]
     * 3. 清掉登录状态（旧 token 是旧服务器发的，新服务器不认）
     * 4. 显示登录页
     */
    fun onServerConfigured(url: String) {
        viewModelScope.launch {
            socket?.disconnect()
            socket = null
            _socketStatus.value = SocketStatus.Offline
            BaseUrl.set(url)
            session.clear()
            _state.value = AppState.LoggedOut
        }
    }

    /**
     * 登录或注册成功后调。
     *
     * @param token 服务端返回的 token
     * @param userJson 服务端返回的 `user` 对象的原始 JSON
     */
    fun onLoggedIn(token: String, userJson: String) {
        viewModelScope.launch {
            session.save(token, userJson)
            val user = runCatching {
                Json.parseToJsonElement(userJson).jsonObject.toUser()
            }.getOrNull()

            if (user != null) {
                _state.value = AppState.LoggedIn(user)
                connectSocket()
            } else {
                _state.value = AppState.LoggedOut
            }
        }
    }

    /**
     * token 失效时调（任何请求返回 401）。
     *
     * 断掉 WebSocket，清掉本地会话，切回登录页。
     */
    fun onAuthFailed() {
        viewModelScope.launch {
            socket?.disconnect()
            socket = null
            session.clear()
            _state.value = AppState.LoggedOut
        }
    }

    /**
     * 用户在「编辑资料」里改完显示名或头像后调。
     *
     * 要同时更新两个地方：
     * 1. `_state`（界面立刻刷新）
     * 2. 本地存储（下次启动还是新资料，不用等网络）
     *
     * 注意：**不重连 WebSocket**。改资料不影响连接，重连反而会丢消息。
     */
    fun updateUser(user: User) {
        val current = _state.value
        if (current !is AppState.LoggedIn) return

        val updated = current.copy(user = user)
        _state.value = updated

        viewModelScope.launch {
            runCatching {
                // JsonObject 的 toString() 直接就是 JSON 文本，
                // 字段名和 toUser() 的解析一一对应，读的时候能原样还原
                session.updateUserJson(userToJson(user).toString())
            }
        }
    }

    /**
     * 主动退出登录。
     *
     * 先通知服务端作废 token（尽力而为，失败也继续），再清本地。
     */
    fun logout() {
        viewModelScope.launch {
            socket?.disconnect()
            socket = null
            runCatching { api.logout() }
            session.clear()
            _state.value = AppState.LoggedOut
        }
    }

    /**
     * 发「正在输入」。
     *
     * 界面在用户打字时调。没连上时静默丢弃。
     */
    fun sendTyping(conversationId: String) {
        socket?.sendTyping(conversationId)
    }

    // ------------------------------------------------------------------

    private fun connectSocket() {
        // 已经连上就什么都不做。
        if (socket != null && _socketStatus.value == SocketStatus.Online) return

        // 其它情况一律「丢掉旧的、重建一条」。
        //
        // 为什么不能只判断 `socket != null`：认证失败（比如 App 启动时还没有
        // token、或者 token 过期）之后，`ChatSocket` 内部会把 `closedByUser`
        // 置成 true，那条连接不会自己重连；而 `socket` 字段仍然非空。用户随后
        // 登录，走到这里就会被旧的判断挡掉，结果**登录之后一直没有实时消息**，
        // 只有杀掉进程重启（`socket` 字段随进程清空）才恢复。
        socket?.disconnect()
        socket = null

        val newSocket = ChatSocket(
            session = session,
            scope = viewModelScope,
            onStatus = { status ->
                val wasOnline = _socketStatus.value == SocketStatus.Online
                _socketStatus.value = status
                // 从「不在线」变成「在线」= 刚刚重连成功，通知界面补拉历史
                if (status == SocketStatus.Online && !wasOnline) {
                    _resync.tryEmit(Unit)
                }
            },
            onEvent = { event ->
                // tryEmit 不阻塞：如果缓冲区满（界面处理不过来），丢一条。
                // 丢一条推送不是灾难——客户端重连后会拉历史补齐。
                _events.tryEmit(event)
            },
        )
        socket = newSocket
        newSocket.connect()
    }
}
