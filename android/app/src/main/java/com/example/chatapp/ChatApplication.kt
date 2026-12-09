package com.example.chatapp

import android.app.Application
import com.example.chatapp.data.ServerConfigStore
import com.example.chatapp.data.SessionStore
import com.example.chatapp.data.remote.ChatApi
import com.example.chatapp.data.remote.HttpClient

/**
 * 应用级的依赖容器。
 *
 * ## 为什么需要它
 *
 * `SessionStore`、`ServerConfigStore`、`HttpClient`、`ChatApi` 都是
 * 「整个 App 只有一份」的东西：
 *
 * - `SessionStore` / `ServerConfigStore` 底层是 DataStore，同一个文件名
 *   只能创建一份实例，否则会抛「DataStore 被多次创建」的异常
 * - `HttpClient` 内部有连接池和线程池，重复创建会浪费资源
 *
 * 所以它们在 Application 启动时创建一次，之后各处通过 [AppGraph] 拿。
 *
 * ## 为什么不用「依赖注入框架」（Hilt / Koin）
 *
 * 现在只有四个对象，手写一个 object 就够了。引入 Hilt 会增加编译期
 * 注解处理和一批样板代码，收益要到几十个依赖时才显现。
 *
 * 如果以后依赖变多，可以把这里换成 Koin（比 Hilt 轻），调用点的
 * `AppGraph.api` 不用改。
 *
 * ## 注意
 *
 * `session` 和 `serverConfig` 需要 `Context`，而 `Application` 是它的
 * 子类，生命周期覆盖整个 App，所以这里持有它们不会内存泄漏。
 */
object AppGraph {

    lateinit var session: SessionStore
        private set

    /** 服务器地址的本地存储。 */
    lateinit var serverConfig: ServerConfigStore
        private set

    lateinit var http: HttpClient
        private set

    lateinit var api: ChatApi
        private set

    private var initialized = false

    /** 在 `Application.onCreate` 里调一次。重复调用无副作用。 */
    fun init(app: Application) {
        if (initialized) return
        val context = app.applicationContext
        session = SessionStore(context)
        serverConfig = ServerConfigStore(context)
        http = HttpClient(session)
        api = ChatApi(http)
        initialized = true
    }
}

/**
 * 自定义 Application。
 *
 * 需要在 `AndroidManifest.xml` 的 `<application>` 上加
 * `android:name=".ChatApplication"`，否则系统会用默认的 Application，
 * 这个类的 `onCreate` 不会执行。
 *
 * ## 为什么不在这里读服务器地址
 *
 * `ServerConfigStore.serverUrl()` 是 `suspend` 函数（DataStore 的读写
 * 都是异步的），而 `onCreate` 不能挂起。
 *
 * 所以地址的读取放在 `RootScreen` 启动时（协程里）。在那之前
 * `BaseUrl.isConfigured` 是 false，界面会先显示加载状态。
 */
class ChatApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        AppGraph.init(this)
    }
}
