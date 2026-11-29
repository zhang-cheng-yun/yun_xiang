package com.example.chatapp.data

/**
 * 当前连接的服务器地址。
 *
 * ## 为什么这里是个「可变的全局变量」
 *
 * 服务器地址有四种可能，而且**会变**：
 *
 * ```
 * http://10.0.2.2:8001                          模拟器（宿主机回环）
 * http://192.168.1.12:8001                       局域网（同一 WiFi）
 * http://[2409:xxxx:...:88f2]:8001     直连公网 IPv6
 * http://chat.example.com:8001                  域名（推荐，地址变了也不用改）
 * ```
 *
 * 硬编码的话，每次地址变了都要改代码、重新打包、重新安装。
 * 所以地址存在 [ServerConfigStore] 里，启动时读出来调用 [set]。
 *
 * `@Volatile` 是因为 [set] 在主线程调用，而 [http] 会被 OkHttp 的
 * 后台线程读取。没有它，后台线程可能读到旧值。
 *
 * ## 「未配置」状态
 *
 * 首次安装时不知道用户要连哪里。这时候 [isConfigured] 是 false，
 * 界面显示一个「填服务器地址」的页面。
 *
 * **不要给一个假的默认值**（比如 `10.0.2.2`）——那样用户会看到
 * 「连不上服务器」，而不是「我还没配地址」，排查方向完全错了。
 */
object BaseUrl {

    @Volatile
    private var configured: String? = null

    /** 是否已经配置过地址。 */
    val isConfigured: Boolean
        get() = !configured.isNullOrBlank()

    /** 当前地址。未配置时返回空字符串（调用方应该先查 [isConfigured]）。 */
    val http: String
        get() = configured.orEmpty()

    /** 设置地址。传进来的值应该已经过 [ServerConfigStore.normalizeServerUrl] 规范化。 */
    fun set(url: String) {
        configured = url.trimEnd('/')
    }

    /** 清空（「重置服务器」时用）。 */
    fun reset() {
        configured = null
    }

    /**
     * WebSocket 地址。
     *
     * 把 `http` 换成 `ws`、`https` 换成 `wss`。
     * 和 JS 的 `location.protocol === "https:" ? "wss" : "ws"` 一个意思。
     */
    val ws: String
        get() = http.replace("https://", "wss://").replace("http://", "ws://") + "/api/ws"

    /**
     * 把服务端返回的相对路径（`/files/xxx`）拼成完整 URL。
     *
     * 服务端返回的图片地址是相对路径，客户端要自己拼。已经带协议的
     * 就直接返回（防止某些情况下服务端给了绝对地址）。
     */
    fun absolute(path: String): String =
        when {
            path.startsWith("http://") || path.startsWith("https://") -> path
            http.isEmpty() -> path
            else -> http + path
        }

    /** 给调试日志和「关于」页用的简短描述。 */
    val environment: String
        get() = if (isConfigured) http else "未配置"
}
