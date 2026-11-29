package com.example.chatapp.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map

/** DataStore 的文件名。改它会读到旧数据，谨慎。 */
private const val STORE_NAME = "chat_session"

private val Context.sessionDataStore: DataStore<Preferences> by preferencesDataStore(STORE_NAME)

/**
 * 登录会话的本地存储。
 *
 * 存两样东西：token 和当前用户信息（JSON）。
 *
 * ## 为什么存用户信息
 *
 * App 启动时要判断「是否已登录」。如果只存 token，就得先发一个 `/api/me`
 * 请求才知道 token 还有效——那意味着每次冷启动都要等一次网络请求才能显示
 * 界面。存了用户信息就能立刻显示界面，`/api/me` 放到后台异步校验。
 *
 * ## 为什么用 DataStore 而不是 SharedPreferences
 *
 * SharedPreferences 的读写在主线程，而且第一次读会阻塞到文件解析完。
 * DataStore 是异步的（suspend + Flow），不会卡住界面。代价是 API 稍复杂。
 *
 * ## 为什么在内存里缓存
 *
 * 每个 HTTP 请求都要读 token。每次都走 DataStore 会触发磁盘读。所以在
 * 第一次读之后缓存到内存，只有 `save` / `clear` 时更新缓存。
 */
class SessionStore(private val context: Context) {

    private object Keys {
        val TOKEN = stringPreferencesKey("token")
        val USER_JSON = stringPreferencesKey("user_json")
    }

    /** 内存缓存。`null` 表示「还没读过」，不是「没有 token」。 */
    @Volatile
    private var cachedToken: String? = null

    @Volatile
    private var loaded = false

    /**
     * 读 token。没有登录时返回 null。
     *
     * 第一次调用会读磁盘，之后读内存。
     */
    suspend fun token(): String? {
        if (loaded) return cachedToken

        val stored = context.sessionDataStore.data
            .map { it[Keys.TOKEN] }
            .first()

        cachedToken = stored
        loaded = true
        return stored
    }

    /** 读缓存的用户 JSON。没有时返回 null。 */
    suspend fun userJson(): String? =
        context.sessionDataStore.data.map { it[Keys.USER_JSON] }.first()

    /**
     * 只更新用户信息，不动 token。
     *
     * 用户改了显示名或头像之后调这个。token 没变（改资料不影响登录状态），
     * 所以不用走 [save] 重新存一遍 token。
     */
    suspend fun updateUserJson(userJson: String) {
        context.sessionDataStore.edit { prefs ->
            prefs[Keys.USER_JSON] = userJson
        }
    }

    /**
     * 保存登录会话。
     *
     * `userJson` 是服务端返回的 `user` 对象的原始 JSON，原样存下来，
     * 读的时候再反序列化。这样加字段不用改存储层。
     */
    suspend fun save(token: String, userJson: String) {
        context.sessionDataStore.edit { prefs ->
            prefs[Keys.TOKEN] = token
            prefs[Keys.USER_JSON] = userJson
        }
        cachedToken = token
        loaded = true
    }

    /** 清空。退出登录时调。 */
    suspend fun clear() {
        context.sessionDataStore.edit { prefs ->
            prefs.remove(Keys.TOKEN)
            prefs.remove(Keys.USER_JSON)
        }
        cachedToken = null
        loaded = true
    }
}
