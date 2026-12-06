package com.example.chatapp.data.remote

import android.util.Log
import com.example.chatapp.data.BaseUrl
import com.example.chatapp.data.SessionStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.util.concurrent.TimeUnit

private const val TAG = "ChatSocket"

/** 重连退避的上限：15 秒。 */
private const val MAX_BACKOFF_MS = 15_000L

/** 心跳间隔：25 秒。太短浪费电，太长中间设备可能掐断连接。 */
private const val HEARTBEAT_MS = 25_000L

/**
 * WebSocket 连接状态。
 *
 * 界面用这个状态显示「在线」「重连中」之类的提示。
 */
enum class SocketStatus {
    /** 正在建立连接 */
    Connecting,

    /** 已连上且认证通过（收到过 `ready`） */
    Online,

    /** 断线中，等一会儿重连 */
    Reconnecting,

    /** 主动断开（用户退出登录）或还没开始 */
    Offline,

    /** 认证失败（token 无效）。重连也没用，要重新登录 */
    AuthFailed,
}

/**
 * WebSocket 客户端。
 *
 * ## 和 JS 版 `ws.js` 的对应关系
 *
 * 逻辑一样，只是 Kotlin 用协程做延时。
 *
 * ## 为什么重连不用 OkHttp 自带的重试
 *
 * OkHttp 的 `retryOnConnectionFailure` 只管「TCP 建连失败」，不管
 * 「连上后对端关闭」。而我们要处理的是后者——服务器重启、网络切换。
 *
 * ## 断线期间的消息
 *
 * 服务端**不会**补发断线期间的事件（broadcast 会丢）。所以
 * `onStatus(Online)` 之后，调用方要自己拉一次历史补齐。
 * 这一步由 `ChatRepository` 负责。
 */
class ChatSocket(
    private val session: SessionStore,
    private val scope: CoroutineScope,
    private val onStatus: (SocketStatus) -> Unit,
    private val onEvent: (JsonObject) -> Unit,
) {

    private val client = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.MILLISECONDS) // WebSocket 不设读超时
        .retryOnConnectionFailure(true)
        .build()

    private var socket: WebSocket? = null
    private var reconnectJob: Job? = null
    private var heartbeatJob: Job? = null

    /** 用户主动关闭了。为 true 时不再自动重连。 */
    @Volatile
    private var closedByUser = false

    /** 连续重连次数，用来算退避时间。收到 `ready` 时归零。 */
    @Volatile
    private var attempt = 0

    /** 连接当前是否可用。发心跳和 typing 前检查。 */
    @Volatile
    private var online = false

    /**
     * 最后一次收到服务端任何消息的时间。
     *
     * 心跳用它判断连接是不是「半开」：移动网络切换、NAT 悄悄丢包时，TCP
     * 写得出但收不到，`readTimeout = 0` 又不会报超时，`onFailure` 也就
     * 永远不触发。没有这个时间戳的话，客户端会一直显示「已连接」却什么
     * 都收不到。
     */
    @Volatile
    private var lastSeenAt = 0L

    /** 开始连接。重复调用无副作用。 */
    fun connect() {
        if (socket != null) return
        closedByUser = false
        attempt = 0
        open()
    }

    /** 主动断开。退出登录、应用切到后台（可选）时调。 */
    fun disconnect() {
        closedByUser = true
        online = false
        reconnectJob?.cancel()
        heartbeatJob?.cancel()
        socket?.close(1000, "client closing")
        socket = null
        onStatus(SocketStatus.Offline)
    }

    /**
     * 发「正在输入」。
     *
     * 没连上时静默丢弃——这只是个提示，不值得报错。
     */
    fun sendTyping(conversationId: String) {
        if (!online) return
        val payload = buildJsonObject {
            put("type", "typing")
            put("conversation_id", conversationId)
        }
        socket?.send(payload.toString())
    }

    // ------------------------------------------------------------------

    private fun open() {
        if (closedByUser) return
        onStatus(SocketStatus.Connecting)

        // token 要在后台读（DataStore 是 suspend）。
        // 用 launch 包一层，读完之后再建连接。
        scope.launch {
            val token = session.token()
            if (token.isNullOrEmpty()) {
                onStatus(SocketStatus.AuthFailed)
                return@launch
            }
            if (closedByUser) return@launch

            val request = Request.Builder().url(BaseUrl.ws).build()
            socket = client.newWebSocket(request, Listener(token))
        }
    }

    /**
     * OkHttp 的回调。
     *
     * 注意：这些回调跑在 OkHttp 的**后台线程**，不是主线程。
     * 所以 `onEvent` / `onStatus` 的调用方要自己切线程（ViewModel 里用
     * `viewModelScope` 就自动在主线程）。
     */
    private inner class Listener(private val token: String) : WebSocketListener() {

        override fun onOpen(webSocket: WebSocket, response: Response) {
            Log.d(TAG, "已连接，发认证")
            // 连上后第一件事：认证。服务端收到后回 `ready`。
            val auth = buildJsonObject {
                put("type", "auth")
                put("token", token)
            }
            webSocket.send(auth.toString())
        }

        override fun onMessage(webSocket: WebSocket, text: String) {
            val payload = runCatching {
                AppJson.parseToJsonElement(text) as JsonObject
            }.getOrNull() ?: run {
                Log.w(TAG, "收到无法解析的消息: ${text.take(200)}")
                return
            }

            when (payload["type"]?.jsonPrimitive?.content) {
                "ready" -> {
                    Log.i(TAG, "认证通过")
                    attempt = 0
                    online = true
                    lastSeenAt = System.currentTimeMillis()
                    onStatus(SocketStatus.Online)
                    startHeartbeat()
                }

                "error" -> {
                    val code = payload["code"]?.jsonPrimitive?.content
                    Log.w(TAG, "服务端报错: $code")
                    online = false
                    if (code != null && code.startsWith("auth.")) {
                        // 认证失败，重连也没用
                        closedByUser = true
                        onStatus(SocketStatus.AuthFailed)
                    } else {
                        // 其它错误：连接本身可能还好，但状态已经不可信。
                        // 关掉它，让 onClosed 走正常的重连退避——之前这里只把
                        // online 置 false、既不关也不重连，客户端会一直以为
                        // 「未连接」却占着这条死连接。
                        onStatus(SocketStatus.Offline)
                        socket?.close(1000, "server error")
                    }
                }

                "pong" -> lastSeenAt = System.currentTimeMillis()

                else -> {
                    // 任何一条服务端消息都说明链路还活着
                    lastSeenAt = System.currentTimeMillis()
                    onEvent(payload)
                }
            }
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            Log.d(TAG, "对端关闭: $code $reason")
            webSocket.close(1000, null)
        }

        override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
            Log.d(TAG, "已关闭: $code $reason")
            handleDisconnect()
        }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            // 连不上、网络断了、服务器重启——都会走这里。
            // 这是最常见的路径，不当作错误打 error 日志。
            Log.d(TAG, "连接失败: ${t.message}")
            handleDisconnect()
        }
    }

    private fun handleDisconnect() {
        online = false
        heartbeatJob?.cancel()
        socket = null

        if (closedByUser) {
            onStatus(SocketStatus.Offline)
            return
        }

        onStatus(SocketStatus.Reconnecting)
        reconnectJob?.cancel()
        reconnectJob = scope.launch {
            attempt += 1
            // 和 JS 版一致的退避：1, 2, 4, 8, 15, 15, ...
            val delayMs = minOf(1000L shl minOf(attempt - 1, 4), MAX_BACKOFF_MS)
            Log.d(TAG, "第 $attempt 次重连，等 ${delayMs}ms")
            delay(delayMs)
            if (scope.isActive && !closedByUser) open()
        }
    }

    private fun startHeartbeat() {
        heartbeatJob?.cancel()
        lastSeenAt = System.currentTimeMillis()
        heartbeatJob = scope.launch {
            while (isActive) {
                delay(HEARTBEAT_MS)
                if (!online) continue

                // 看门狗：连续 3 个心跳周期一条服务端消息都没收到，就判定
                // 这条连接已经半开。主动关掉它，onClosed 会走正常的重连退避；
                // 不判的话客户端永远等不到 onFailure。
                val silentFor = System.currentTimeMillis() - lastSeenAt
                if (silentFor > HEARTBEAT_MS * 3) {
                    Log.w(TAG, "心跳超时：${silentFor}ms 没收到任何消息，重连")
                    socket?.close(1000, "heartbeat timeout")
                    return@launch
                }

                socket?.send("""{"type":"ping"}""")
            }
        }
    }
}
