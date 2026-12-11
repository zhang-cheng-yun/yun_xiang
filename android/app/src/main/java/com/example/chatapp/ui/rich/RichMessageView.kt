package com.example.chatapp.ui.rich

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.os.Build
import android.util.Log
import android.webkit.JsPromptResult
import android.webkit.WebChromeClient
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import com.example.chatapp.data.model.RichContent
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private const val TAG = "RichView"

/**
 * 渲染一条富消息。
 *
 * ## 结构
 *
 * ```text
 * Compose
 *   └─ AndroidView（高度由 JS 上报决定）
 *        └─ WebView
 *             └─ 拼好的 HTML（服务端的 html/css + 基础样式 + polyfill）
 * ```
 *
 * ## 交互怎么回传
 *
 * polyfill 里把点击变成 `window.prompt('pf:{"a":"toggle","item":"a","value":true}')`，
 * 这里用 [WebChromeClient.onJsPrompt] 接住，解析出动作后调 [onAction]。
 *
 * **为什么不用 `shouldOverrideUrlLoading`**：试过两种，都不行。
 *
 * 1. 自定义 scheme `pf://`：文档说只对 http/https 触发，行为不稳定
 * 2. 假域名 `https://pf.local`：`blockNetworkLoads = true` 时 WebView
 *    不发起网络请求，导航根本走不到拦截
 *
 * `prompt()` 是同步的 JS 内建函数，一定会被 `onJsPrompt` 接住，
 * 不受网络开关和 scheme 限制。
 *
 * ## 为什么要拦 `resize`
 *
 * WebView 不知道内容多高。polyfill 用 ResizeObserver 测量后通过
 * `prompt('pf:{"a":"resize","h":1234}')` 上报，这里更新 `contentHeight`，
 * Compose 据此调整 WebView 的高度。
 *
 * @param messageId 消息 id。用来生成复用去重的 tag
 * @param content 服务端给的富消息内容
 * @param userVars 用户偏好里的 `--pf-*` 变量
 * @param state 交互状态（`item_id → 是否勾选`）。null 表示还没拉或从没交互过
 * @param frozen 是否冻结。true 时页面加了 `pointer-events: none`，点了没反应。
 *               只有最新一条富消息是 false，其余都是 true——
 *               一条聊天记录里可能有几十张卡片，让它们全都能点没意义，
 *               而且每张都要维护 JS 状态、每次交互都要发请求。
 * @param onAction 用户触发了交互。参数是动作类型和载荷
 */
@SuppressLint("SetJavaScriptEnabled")
@Composable
fun RichMessageView(
    messageId: String,
    content: RichContent,
    modifier: Modifier = Modifier,
    userVars: Map<String, String> = emptyMap(),
    state: Map<String, Boolean>? = null,
    frozen: Boolean = false,
    onAction: (type: String, payload: Map<String, String>) -> Unit = { _, _ -> },
    /**
     * 内容量出真实高度（或高度变化）时回调。
     *
     * 聊天页拿它来「等卡片长到最终高度后再贴底」。没有这个回调，进入会话
     * 时会按 200dp 的占位高度滚到底，等真实高度到达就停在半路了。
     */
    onHeightChanged: () -> Unit = {},
) {
    // 深色模式：FollowSystem 时由 WebView 自己处理，这里只在明确要深色时注入
    val dark = (LocalConfiguration.current.uiMode and
        android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
        android.content.res.Configuration.UI_MODE_NIGHT_YES

    // 初始高度：给个合理值避免闪一下。JS 上报后立即覆盖
    var contentHeight by remember(content.html) { mutableIntStateOf(200) }

    // state / frozen 变化时要重新拼 HTML 并重新加载页面——
    // 否则勾选框还是旧的、冻结也不生效。
    val html = remember(content, userVars, dark, state, frozen) {
        RichHtml.build(content, userVars, dark, state, frozen)
    }

    // 最新的回调。用 rememberUpdatedState 包住，避免 client 捕获旧值
    val currentOnAction by androidx.compose.runtime.rememberUpdatedState(onAction)
    val currentOnHeightChanged by androidx.compose.runtime.rememberUpdatedState(onHeightChanged)
    // 高度 setter 也要用最新的，否则复用时改到旧的 state
    val setHeight by androidx.compose.runtime.rememberUpdatedState<(Int) -> Unit> { h ->
        // 只有真的变化才回调：WebView 加载过程中会重复上报同一个高度，
        // 每次都通知外面会让聊天页反复贴底、做无用滚动。
        if (h > 0 && h != contentHeight) {
            contentHeight = h
            currentOnHeightChanged()
        }
    }

    AndroidView(
        modifier = modifier
            .fillMaxWidth()
            .height(contentHeight.dp),

        // factory 只做「和具体消息无关」的初始化。
        //
        // 凡是和「这条消息」有关的东西（client、回调、内容）都不能放这里：
        // factory 只在**第一次**调用，复用的 WebView 不会走它。
        factory = { ctx ->
            WebView(ctx).apply {
                configureForRichContent()
            }
        },

        // onReset 是开启池化的开关（官方文档：提供非 null 的 onReset
        // 就能让 LazyColumn 复用 View）。
        //
        // 这里只清理，**不 destroy**——销毁了就不能复用。
        onReset = { webView ->
            // 取消还在跑的加载和 JS
            webView.stopLoading()
            // 清空内容，避免复用时闪现上一条消息
            webView.loadUrl("about:blank")
            // 内部滚动位置会残留（比如表格横向滚过）
            webView.scrollTo(0, 0)
            // tag 清掉，下次 update 一定会重新加载
            webView.tag = null
            Log.d(TAG, "WebView 回收进池")
        },

        // 每次「绑定到某条消息」（包括复用）都会走这里。
        //
        // 三条必须做的事：
        // 1. **重绑 client**——factory 里绑的会捕获旧回调，
        //    复用后会点到上一条消息的 onAction 上
        // 2. **内容变了才重新加载**——用 tag 去重
        // 3. 高度上报的回调要指向当前的 contentHeight
        update = { webView ->
            webView.webViewClient = WebViewClient()
            webView.webChromeClient = makeChromeClient(
                onHeight = { h -> setHeight(h) },
                onAction = { type, payload -> currentOnAction(type, payload) },
            )

            // tag 用「消息 id + HTML 哈希」：
            // - 只用 HTML 哈希的话，两条内容相同的消息会互相跳过加载
            // - 只用消息 id 的话，state 变化（勾选状态更新）不会触发重新加载
            val tag = "$messageId#${html.hashCode()}"
            if (webView.tag != tag) {
                webView.tag = tag
                Log.d(TAG, "加载内容: $messageId")
                webView.loadDataWithBaseURL(null, html, "text/html", "utf-8", null)
            }
        },

        // 注意：**不提供 onRelease**。
        //
        // 如果要在这里 destroy，池化就失效了——View 还是被销毁。
        // WebView 的最终释放交给进程退出或者系统回收。
    )
}

/**
 * 构造 WebChromeClient。
 *
 * ## 为什么抽成独立函数而不是内联
 *
 * 它必须在 **update** 里创建（不能放 factory），因为要捕获当前的
 * 回调和高度 setter。抽出来让 update 那段代码更清楚。
 *
 * ## onConsoleMessage 是干什么的
 *
 * 把页面里的 `console.log/warn/error` 转发到 logcat（tag `RichViewJS`）。
 * 排查渲染问题全靠它——没有这个，polyfill 没跑起来时完全看不出原因。
 */
private fun makeChromeClient(
    onHeight: (Int) -> Unit,
    onAction: (String, Map<String, String>) -> Unit,
): WebChromeClient = object : WebChromeClient() {

    override fun onConsoleMessage(msg: android.webkit.ConsoleMessage): Boolean {
        val level = when (msg.messageLevel()) {
            android.webkit.ConsoleMessage.MessageLevel.ERROR -> Log.ERROR
            android.webkit.ConsoleMessage.MessageLevel.WARNING -> Log.WARN
            else -> Log.DEBUG
        }
        Log.println(level, "RichViewJS", "${msg.message()} (${msg.lineNumber()})")
        return true
    }

    override fun onJsPrompt(
        view: WebView,
        url: String?,
        message: String?,
        defaultValue: String?,
        result: JsPromptResult,
    ): Boolean {
        if (message == null || !message.startsWith(RichPolyfill.PROMPT_PREFIX)) {
            return false
        }
        // 立刻回应，避免 JS 一直在等
        result.confirm("")

        val json = message.removePrefix(RichPolyfill.PROMPT_PREFIX)
        val obj = try {
            org.json.JSONObject(json)
        } catch (e: Exception) {
            Log.w(TAG, "桥接消息不是合法 JSON: $json")
            return true
        }

        val action = obj.optString("a")
        val payload = mutableMapOf<String, String>()
        obj.keys().forEach { key ->
            if (key == "a") return@forEach
            val v = obj.opt(key)
            payload[key] = when (v) {
                null, org.json.JSONObject.NULL -> ""
                is Boolean -> v.toString()
                else -> v.toString()
            }
        }

        when (action) {
            // 高度上报：不发交互，只调整布局
            "resize" -> {
                payload["h"]?.toIntOrNull()?.let { h ->
                    if (h > 0) onHeight(h)
                }
            }
            "toggle", "button", "form", "input", "select" -> {
                Log.d(TAG, "富消息交互: $action $payload")
                onAction(action, payload)
            }
            else -> Log.w(TAG, "未知的桥接动作: $action")
        }
        return true
    }
}

/**
 * WebView 的安全和性能配置。
 *
 * ## 每一项为什么这么设
 *
 * | 配置 | 值 | 理由 |
 * |---|---|---|
 * | `javaScriptEnabled` | true | 平台组件需要 JS 才能响应点击 |
 * | `blockNetworkLoads` | **true** | 关键：脚本不能外发数据。服务端已过滤 HTML，这是第二道防线 |
 * | `allowFileAccess` | false | 不能读本地文件 |
 * | `allowContentAccess` | false | 不能读 ContentProvider |
 * | `domStorageEnabled` | false | 不需要，少一个持久化面 |
 * | `setSupportZoom` | false | 卡片不需要缩放，避免误触 |
 * | `cacheMode` | LOAD_NO_CACHE | 每次都是新内容 |
 *
 * `blockNetworkLoads = true` 意味着连 `pf-image` 的 `/files/...` 也加载不了。
 * 这是**有意为之**：图片消息是独立的 `kind: "image"`，不走富消息。
 * 如果以后要在卡片里嵌图，改成 false 但要给 WebView 配 OkHttp 的
 * `shouldInterceptRequest` 白名单（只放行自己的域名）。
 */
@SuppressLint("SetJavaScriptEnabled")
private fun WebView.configureForRichContent() {
    setBackgroundColor(Color.TRANSPARENT)

    settings.apply {
        javaScriptEnabled = true
        blockNetworkLoads = true
        allowFileAccess = false
        allowContentAccess = false
        domStorageEnabled = false
        databaseEnabled = false
        setSupportZoom(false)
        builtInZoomControls = false
        displayZoomControls = false
        // 图片要能加载。
        //
        // 之前这里设的是 false，导致 `pf-image` 和 CSS 的
        // `background-image: url(data:...)` 全部显示成破图——
        // **包括内联的 data URI**，因为它跟网络无关，
        // 这一项是纯粹的「加载不加载图片」开关。
        //
        // 注意：`blockNetworkLoads` 还是 true，所以只能加载内联的
        // data URI。要让 `pf-image` 引用 `/files/...` 的站内图片，
        // 得放开网络并用 shouldInterceptRequest 做白名单（还没做，
        // 见 docs/roadmap.md）。
        loadsImagesAutomatically = true
        mediaPlaybackRequiresUserGesture = true
        cacheMode = android.webkit.WebSettings.LOAD_NO_CACHE
        // 字体大小跟随系统设置，但卡片排版以 CSS 为准
        textZoom = 100
    }

    // 深色模式：API 29+ 用系统自动反色（force dark），更早的版本靠 CSS 变量
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        val nightMode = resources.configuration.uiMode and
            android.content.res.Configuration.UI_MODE_NIGHT_MASK
        if (nightMode == android.content.res.Configuration.UI_MODE_NIGHT_YES) {
            runCatching {
                // ALGORITHMIC = 让 WebView 自动反色
                android.webkit.WebSettings::class.java
                    .getMethod("setForceDark", Int::class.javaPrimitiveType)
                    .invoke(settings, 1)
            }
        }
    }
}
