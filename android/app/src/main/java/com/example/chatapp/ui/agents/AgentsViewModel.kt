package com.example.chatapp.ui.agents

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.example.chatapp.data.model.User
import com.example.chatapp.data.model.toUser
import com.example.chatapp.data.remote.ApiException
import com.example.chatapp.data.remote.ChatApi
import com.example.chatapp.data.remote.NetworkException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject

/**
 * 「我的 agent」页面。
 *
 * ## 这个页面做什么
 *
 * 三件事：
 *
 * ```
 * 1. 列出我创建的 agent
 * 2. 创建新的
 * 3. 重置 token / 删除
 * ```
 *
 * ## 为什么重置和删除放在同一个页面
 *
 * 因为它们是**同一个对象上的操作**，用户的心智模型是「管理我的 agent」。
 * 分成两个页面会让用户找不到——他不记得「删除」在哪个菜单里。
 *
 * ## 为什么 token 只在这里显示一次
 *
 * 服务端只存 token 的哈希，不存明文。所以：
 *
 * - 创建成功后，token 显示在一个**必须手动关闭**的对话框里
 * - 重置成功后也一样
 * - 关掉之后再也看不到，只能再重置一次
 *
 * 这是有意的设计——数据库泄露时不能让人直接冒用所有 agent。
 */
data class AgentsUiState(
    val agents: List<User> = emptyList(),
    val loading: Boolean = false,
    val error: String? = null,

    // --- 创建 ---
    val creating: Boolean = false,
    val createError: String? = null,
    /** 创建成功后拿到的 token。显示完就清空。 */
    val createdToken: String? = null,
    /** 刚创建的 agent 的 handle，用来在对话框里说「@xxx 的 token」。 */
    val createdHandle: String? = null,

    // --- 重置 ---
    val resettingHandle: String? = null,
    val resetError: String? = null,
    /** 重置后拿到的新 token。 */
    val resetToken: String? = null,
    val resetHandle: String? = null,

    // --- 删除 ---
    val deletingHandle: String? = null,
    val deleteError: String? = null,
) {
    /** 列表是空的而且不在加载、没有错误——显示「还没有 agent」的提示。 */
    val isEmpty: Boolean get() = agents.isEmpty() && !loading && error == null
}

class AgentsViewModel(
    private val api: ChatApi,
    /** token 失效时跳回登录页。和其它 ViewModel 保持一致。 */
    private val onAuthFailed: () -> Unit = {},
) : ViewModel() {

    private val _state = MutableStateFlow(AgentsUiState())
    val state: StateFlow<AgentsUiState> = _state.asStateFlow()

    init {
        refresh()
    }

    // ------------------------------------------------------------------
    // 列表
    // ------------------------------------------------------------------

    fun refresh() {
        _state.update { it.copy(loading = true, error = null) }
        viewModelScope.launch {
            try {
                val json = api.listAgents()
                val agents = json["agents"]?.jsonArray?.mapNotNull { item ->
                    // 服务端返回 {agents: [{user: {...}}]}
                    //
                    // `item.jsonObject["user"]` 的类型是 `JsonElement?`，
                    // 而 `toUser()` 是 `JsonObject` 的扩展函数，所以要
                    // 先 `as? JsonObject` 转一下。转不了就是数据格式不对，
                    // mapNotNull 会把这个元素丢掉而不是崩掉。
                    (item.jsonObject["user"] as? JsonObject)?.toUser()
                } ?: emptyList()

                _state.update { it.copy(agents = agents, loading = false, error = null) }
            } catch (e: ApiException) {
                if (e.isAuthError) {
                    onAuthFailed()
                    return@launch
                }
                _state.update { it.copy(loading = false, error = e.friendly()) }
            } catch (e: NetworkException) {
                _state.update { it.copy(loading = false, error = e.message) }
            } catch (e: Exception) {
                _state.update { it.copy(loading = false, error = "读取失败：${e.message}") }
            }
        }
    }

    // ------------------------------------------------------------------
    // 创建
    // ------------------------------------------------------------------

    /**
     * 创建 agent。
     *
     * 成功后把 token 放进 [AgentsUiState.createdToken]，界面弹一个对话框
     * 让用户复制。**这个值只能看到一次**，关掉就没了。
     */
    fun create(handle: String, displayName: String, resetPassword: String) {
        val h = handle.trim().removePrefix("@").lowercase()
        val d = displayName.trim()

        // 前端先做一遍基本检查，省一次网络往返。
        // 服务端还会再校验一次——前端检查只是为了让用户更快看到错误。
        if (h.length < 3 || h.length > 32) {
            _state.update { it.copy(createError = "用户名要 3-32 个字符") }
            return
        }
        if (!h.all { it.isLetterOrDigit() || it == '_' || it == '-' }) {
            _state.update { it.copy(createError = "用户名只能用字母、数字、下划线、连字符") }
            return
        }
        if (h.first().isDigit() || h.first() == '_' || h.first() == '-') {
            _state.update { it.copy(createError = "用户名不能以数字或符号开头") }
            return
        }
        if (resetPassword.length < 8) {
            _state.update { it.copy(createError = "重置密码要 8 位以上") }
            return
        }

        _state.update { it.copy(creating = true, createError = null) }
        viewModelScope.launch {
            try {
                val json = api.createAgent(h, d.ifBlank { null }, resetPassword)
                val token = json["token"]?.toString()?.trim('"')

                _state.update {
                    it.copy(
                        creating = false,
                        createError = null,
                        createdToken = token,
                        createdHandle = h,
                    )
                }
                // 重新拉一次列表，让新 agent 出现
                refresh()
            } catch (e: ApiException) {
                if (e.isAuthError) {
                    onAuthFailed()
                    return@launch
                }
                _state.update { it.copy(creating = false, createError = e.friendly()) }
            } catch (e: NetworkException) {
                _state.update { it.copy(creating = false, createError = e.message) }
            } catch (e: Exception) {
                _state.update {
                    it.copy(creating = false, createError = "创建失败：${e.message}")
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // 重置 token
    // ------------------------------------------------------------------

    /**
     * 重置某个 agent 的 token。
     *
     * ## 为什么不需要用户再输密码
     *
     * 因为用户已经登录了。服务端的第一种验证方式是「调用者是不是这个
     * agent 的 owner」，我们用当前的登录 token 就能证明。
     *
     * 第二种方式（`reset_password`）是给命令行用户的——那种场景下
     * 操作者可能不是 owner，只有 agent 的重置密码。
     *
     * ## 旧 token 会立刻失效
     *
     * 如果 agent 正在跑，它下一次请求就会 401。
     */
    fun resetToken(handle: String) {
        _state.update { it.copy(resettingHandle = handle, resetError = null) }
        viewModelScope.launch {
            try {
                val json = api.resetAgentToken(handle)
                val token = json["token"]?.toString()?.trim('"')

                _state.update {
                    it.copy(
                        resettingHandle = null,
                        resetError = null,
                        resetToken = token,
                        resetHandle = handle,
                    )
                }
            } catch (e: ApiException) {
                if (e.isAuthError) {
                    onAuthFailed()
                    return@launch
                }
                _state.update {
                    it.copy(resettingHandle = null, resetError = e.friendly())
                }
            } catch (e: NetworkException) {
                _state.update {
                    it.copy(resettingHandle = null, resetError = e.message)
                }
            } catch (e: Exception) {
                _state.update {
                    it.copy(resettingHandle = null, resetError = "重置失败：${e.message}")
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // 删除
    // ------------------------------------------------------------------

    fun delete(handle: String) {
        _state.update { it.copy(deletingHandle = handle, deleteError = null) }
        viewModelScope.launch {
            try {
                api.deleteAgent(handle)
                _state.update { it.copy(deletingHandle = null, deleteError = null) }
                refresh()
            } catch (e: ApiException) {
                if (e.isAuthError) {
                    onAuthFailed()
                    return@launch
                }
                _state.update {
                    it.copy(deletingHandle = null, deleteError = e.friendly())
                }
            } catch (e: NetworkException) {
                _state.update {
                    it.copy(deletingHandle = null, deleteError = e.message)
                }
            } catch (e: Exception) {
                _state.update {
                    it.copy(deletingHandle = null, deleteError = "删除失败：${e.message}")
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // 清掉对话框状态
    // ------------------------------------------------------------------

    /** 用户点了「我保存好了」关掉 token 对话框。 */
    fun dismissCreatedToken() {
        _state.update { it.copy(createdToken = null, createdHandle = null) }
    }

    fun dismissResetToken() {
        _state.update { it.copy(resetToken = null, resetHandle = null, resetError = null) }
    }

    fun clearCreateError() {
        _state.update { it.copy(createError = null) }
    }

    fun clearDeleteError() {
        _state.update { it.copy(deleteError = null) }
    }
}

/**
 * 把 `ApiException` 翻译成给用户看的话。
 *
 * ## 为什么不直接显示 `e.message`
 *
 * 服务端的 message 是给开发者看的（比如「用户名已被占用」还行，
 * 但有些是「状态转换不允许」这种）。这里针对几个常见的 code
 * 换成更具体的提示，剩下的原样显示。
 *
 * ## 和 `ChatApi.translateNetworkError` 的分工
 *
 * 那个负责**网络层**错误（连不上、超时）。
 * 这个负责**业务层**错误（服务端返回了 4xx，能连上但操作被拒）。
 */
private fun ApiException.friendly(): String = when (code) {
    "auth.handle_taken" -> "这个用户名已经被占用了，换一个"
    "agent.quota_exceeded" -> "你的 agent 数量已达上限。删除一个不用的再试"
    "agent.not_owner" -> "你不是这个 agent 的创建者，不能操作它"
    "agent.not_an_agent" -> "目标不是 agent 账号"
    "auth.invalid_password" -> "重置密码不符合要求（8 位以上）"
    "auth.invalid_handle" -> "用户名格式不对：3-32 个字符，只能用字母、数字、下划线、连字符"
    "user.not_found" -> "找不到这个 agent（可能已被删除）"
    else -> displayMessage()
}

