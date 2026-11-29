package com.example.chatapp.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map

private const val STORE_NAME = "chat_server"
private val Context.serverDataStore: DataStore<Preferences> by preferencesDataStore(STORE_NAME)

/**
 * 服务器地址的本地存储。
 *
 * ## 为什么要可配置
 *
 * 服务器地址有四种可能形式，而且**会变**：
 *
 * ```
 * http://10.0.2.2:8001                         模拟器
 * http://192.168.1.12:8001                      局域网（同一 WiFi）
 * http://[2409:xxxx:...]:8001    直连 IPv6
 * http://chat.example.com:8001                 域名（推荐）
 * ```
 *
 * 如果硬编码在代码里，每次地址变了都要重新编译、重新安装。
 * 存成本地配置之后，改一下就能用。
 *
 * ## 为什么默认值是空的
 *
 * 首次打开时不知道用户要连哪里（局域网？IPv6？域名？）。
 * 给一个错误的默认值（比如 `10.0.2.2`）会让用户以为「App 坏了」，
 * 而不是「我还没配地址」。
 *
 * 所以默认空，界面上明确要求填。
 */
class ServerConfigStore(private val context: Context) {

    private object Keys {
        val SERVER_URL = stringPreferencesKey("server_url")
    }

    /** 内存缓存。`null` 表示「还没读过」，不是「没配置」。 */
    @Volatile
    private var cached: String? = null

    @Volatile
    private var loaded = false

    /**
     * 读当前配置的服务器地址。没配置时返回 null。
     *
     * 第一次调用读磁盘，之后读内存。
     */
    suspend fun serverUrl(): String? {
        if (loaded) return cached

        val stored = context.serverDataStore.data.map { it[Keys.SERVER_URL] }.first()
        cached = stored?.takeIf { it.isNotBlank() }
        loaded = true
        return cached
    }

    /** 保存。传进来的值会先规范化（补 scheme、去末尾斜杠）。 */
    suspend fun save(url: String) {
        val normalized = normalizeServerUrl(url) ?: return
        context.serverDataStore.edit { prefs ->
            prefs[Keys.SERVER_URL] = normalized
        }
        cached = normalized
        loaded = true
    }

    /** 清空（退出登录时不清，只有用户手动「重置」才清）。 */
    suspend fun clear() {
        context.serverDataStore.edit { prefs ->
            prefs.remove(Keys.SERVER_URL)
        }
        cached = null
        loaded = true
    }

    companion object {
        /**
         * 规范化用户输入的服务器地址。
         *
         * 处理这几种情况：
         *
         * ```
         * 10.0.2.2:8001                    → http://10.0.2.2:8001
         * 192.168.1.12:8001/                → http://192.168.1.12:8001
         * https://chat.example.com/        → https://chat.example.com
         * [2001:db8::1]:8001              → http://[2001:db8::1]:8001
         * http://[2001:db8::1]:8001/      → http://[2001:db8::1]:8001
         * ```
         *
         * 返回 null 表示这个地址不合法。
         */
        fun normalizeServerUrl(input: String): String? {
            val trimmed = input.trim()
            if (trimmed.isEmpty()) return null

            // 没写 scheme 就补 http://
            // 注意：不能用「包含 ://」判断，因为 IPv6 地址里有冒号
            val withScheme = when {
                trimmed.startsWith("http://", ignoreCase = true) -> trimmed
                trimmed.startsWith("https://", ignoreCase = true) -> trimmed
                else -> "http://$trimmed"
            }

            // 去掉末尾的斜杠（但保留只有一个 "/" 的根路径）
            val noTrailingSlash = withScheme.trimEnd('/')
            if (noTrailingSlash == "http:" || noTrailingSlash == "https:") return null

            // 用 URI 解析验证格式
            return try {
                val uri = java.net.URI(noTrailingSlash)
                val host = uri.host ?: return null
                if (host.isBlank()) return null

                // 端口可选。默认端口就不写
                val port = uri.port
                val scheme = uri.scheme.lowercase()
                when {
                    port > 0 -> "$scheme://$host:$port"
                    else -> "$scheme://$host"
                }
            } catch (e: Exception) {
                null
            }
        }

        /**
         * 校验并返回错误说明。合法时返回 null。
         *
         * 和 [normalizeServerUrl] 分开是因为界面要显示「哪里不对」，
         * 而不只是「不合法」。
         */
        fun validate(input: String): String? {
            val trimmed = input.trim()
            if (trimmed.isEmpty()) return "请输入服务器地址"

            val withScheme = if (trimmed.contains("://")) trimmed else "http://$trimmed"
            return try {
                val uri = java.net.URI(withScheme.trimEnd('/'))
                when {
                    uri.scheme !in listOf("http", "https") ->
                        "只支持 http:// 或 https://"
                    uri.host.isNullOrBlank() ->
                        "地址里没有主机名。IPv6 地址要加方括号，比如 [::1]:8001"
                    else -> null
                }
            } catch (e: Exception) {
                "地址格式不对。示例：http://192.168.1.12:8001 或 http://[2001:db8::1]:8001"
            }
        }
    }
}
