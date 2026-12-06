package com.example.chatapp.ui.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.example.chatapp.data.BaseUrl
import com.example.chatapp.data.remote.ApiException
import com.example.chatapp.data.remote.ChatApi
import com.example.chatapp.data.remote.NetworkException
import com.example.chatapp.data.remote.SocketStatus
import com.example.chatapp.data.remote.arrayOf
import com.example.chatapp.data.remote.objOf
import com.example.chatapp.data.remote.str
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject

/** 被授权的 agent。 */
data class GrantedAgent(
    val id: String,
    val handle: String,
    val displayName: String,
)

data class SettingsUiState(
    val loading: Boolean = true,
    val error: String? = null,
    /** 提示消息（"已保存" / "已授权" 等）。 */
    val notice: String? = null,

    /** 所有偏好键。 */
    val preferenceKeys: List<String> = emptyList(),
    /** 当前编辑的键。 */
    val selectedKey: String = "style.pf_vars",
    /** 当前编辑的 JSON 文本。 */
    val valueText: String = "",
    val saving: Boolean = false,

    /** 已授权的 agent。 */
    val grants: List<GrantedAgent> = emptyList(),
    val granting: Boolean = false,

    /** WebSocket 连接状态（「关于」里显示）。 */
    val socketStatus: SocketStatus = SocketStatus.Offline,
)

/**
 * 设置页。
 *
 * ## 三块内容
 *
 * 1. **偏好**：键值对的 JSON 编辑。富消息的 `var(--pf-*)` 从这里读
 * 2. **授权**：我授权了哪些 agent 读我的偏好，可以撤销
 * 3. **关于**：服务器地址、连接状态
 *
 * ## 为什么偏好用「原始 JSON 文本框」而不是表单
 *
 * 偏好的值是任意 JSON（可能嵌套）。要做成表单得先定义每个键的结构，
 * 而键是开放的（`style.*` / `ai.*` / `ui.*`），没法穷举。
 *
 * 文本框 + 本地 JSON 校验是最直接的做法。解析失败时能指出具体位置，
 * 比服务端返回一个笼统的 `pref.invalid` 有用。
 */
class SettingsViewModel(
    private val api: ChatApi,
    private val onAuthFailed: () -> Unit,
) : ViewModel() {

    private val _state = MutableStateFlow(SettingsUiState())
    val state: StateFlow<SettingsUiState> = _state.asStateFlow()

    /** 服务器地址（「关于」里显示）。 */
    val serverUrl: String get() = BaseUrl.http

    fun load() {
        _state.update { it.copy(loading = true, error = null) }

        viewModelScope.launch {
            try {
                val prefs = api.preferences()
                val grants = api.grants()

                val prefMap = objOf(prefs["preferences"])
                val keys = prefMap?.keys?.toList().orEmpty()

                // 服务端返回 {items: [{id, handle, display_name}], agents: [id], agent_ids: [id]}。
                // 优先用 items（有名字），没有就退回 agents 的 ID。
                val granted = parseGrantedAgents(grants)

                val selected = _state.value.selectedKey
                val currentValue = prefMap?.get(selected)?.let { prettyJson(it.toString()) } ?: "{}"

                _state.update {
                    it.copy(
                        loading = false,
                        preferenceKeys = keys,
                        valueText = currentValue,
                        grants = granted,
                        error = null,
                    )
                }
            } catch (e: NetworkException) {
                _state.update { it.copy(loading = false, error = "连不上服务器：${e.message}") }
            } catch (e: ApiException) {
                if (e.isAuthError) onAuthFailed()
                else _state.update { it.copy(loading = false, error = e.displayMessage()) }
            } catch (e: Exception) {
                _state.update { it.copy(loading = false, error = e.message ?: "未知错误") }
            }
        }
    }

    /** 切换正在编辑的键。 */
    fun selectKey(key: String) {
        _state.update { it.copy(selectedKey = key, notice = null, error = null) }
        loadKeyValue(key)
    }

    private fun loadKeyValue(key: String) {
        viewModelScope.launch {
            val text = try {
                val response = api.preference(key)
                response["value"]?.let { prettyJson(it.toString()) } ?: "{}"
            } catch (e: Exception) {
                "{}"
            }
            // 只写回「还是当前这个键」的值。
            //
            // 弱网下快速点两个键时，A 的响应可能比 B 晚到：不判断的话，
            // 文本框里会显示 A 的内容而标题是 B，再点保存就把 A 的配置
            // 写进 B（B 的原配置被覆盖）。
            _state.update { current ->
                if (current.selectedKey == key) current.copy(valueText = text) else current
            }
        }
    }

    fun onValueChange(text: String) {
        _state.update { it.copy(valueText = text, notice = null, error = null) }
    }

    /**
     * 保存偏好。
     *
     * 先本地解析一遍 JSON——解析失败直接提示，不发请求。
     */
    fun save() {
        val key = _state.value.selectedKey
        val text = _state.value.valueText

        val parsed = try {
            Json.parseToJsonElement(text).jsonObject
        } catch (e: Exception) {
            _state.update { it.copy(error = "JSON 格式不对：${e.message}") }
            return
        }

        _state.update { it.copy(saving = true, error = null, notice = null) }

        viewModelScope.launch {
            try {
                api.setPreference(key, parsed)
                _state.update { it.copy(saving = false, notice = "已保存") }
                load()
            } catch (e: ApiException) {
                if (e.isAuthError) onAuthFailed()
                else _state.update { it.copy(saving = false, error = e.displayMessage()) }
            } catch (e: Exception) {
                _state.update { it.copy(saving = false, error = e.message ?: "保存失败") }
            }
        }
    }

    /** 删除当前键。 */
    fun deleteCurrent() {
        val key = _state.value.selectedKey
        viewModelScope.launch {
            try {
                api.deletePreference(key)
                _state.update { it.copy(valueText = "{}", notice = "已删除 $key") }
                load()
            } catch (e: ApiException) {
                if (e.isAuthError) onAuthFailed()
                else _state.update { it.copy(error = e.displayMessage()) }
            } catch (e: Exception) {
                _state.update { it.copy(error = e.message ?: "删除失败") }
            }
        }
    }

    /**
     * 授权某个 agent 读我的偏好。
     *
     * `query` 是 `@helper` 或 ID。带 `@` 时先查用户换 ID。
     */
    fun grant(query: String) {
        val trimmed = query.trim()
        if (trimmed.isEmpty()) {
            _state.update { it.copy(error = "请输入 agent 的 @用户名") }
            return
        }

        _state.update { it.copy(granting = true, error = null, notice = null) }

        viewModelScope.launch {
            try {
                // 已经是 ID（ULID，26 位大写字母数字）就直接用
                val agentId = if (trimmed.startsWith("@")) {
                    val found = api.findUser(trimmed)
                    objOf(found["user"])?.str("id")
                } else {
                    trimmed
                }

                if (agentId.isNullOrEmpty()) {
                    _state.update { it.copy(granting = false, error = "找不到这个用户") }
                    return@launch
                }

                api.grantPreference(agentId)
                _state.update { it.copy(granting = false, notice = "已授权") }
                load()
            } catch (e: ApiException) {
                val message = when (e.code) {
                    "pref.grant_target_not_agent" -> "只能授权给 agent，不能授权给人的账号"
                    "user.not_found" -> "找不到这个用户"
                    "user.handle_needs_at" -> "用户名要以 @ 开头"
                    else -> e.displayMessage()
                }
                _state.update { it.copy(granting = false, error = message) }
            } catch (e: Exception) {
                _state.update { it.copy(granting = false, error = e.message ?: "授权失败") }
            }
        }
    }

    fun revoke(agentId: String) {
        viewModelScope.launch {
            try {
                api.revokePreference(agentId)
                _state.update { it.copy(notice = "已撤销授权") }
                load()
            } catch (e: ApiException) {
                if (e.isAuthError) onAuthFailed()
                else _state.update { it.copy(error = e.displayMessage()) }
            } catch (e: Exception) {
                _state.update { it.copy(error = e.message ?: "撤销失败") }
            }
        }
    }

    /** 更新连接状态（由 RootScreen 同步进来）。 */
    fun updateSocketStatus(status: SocketStatus) {
        _state.update { it.copy(socketStatus = status) }
    }

    fun clearNotice() {
        _state.update { it.copy(notice = null) }
    }

    fun clearError() {
        _state.update { it.copy(error = null) }
    }

    // ------------------------------------------------------------------

    /** 解析 `/api/preferences/grants` 的响应。 */
    private fun parseGrantedAgents(grants: JsonObject): List<GrantedAgent> {
        // 优先：items 里有名字
        val items = arrayOf(grants["items"])
        if (items.isNotEmpty()) {
            return items.mapNotNull { item ->
                val id = item.str("id") ?: return@mapNotNull null
                GrantedAgent(
                    id = id,
                    handle = item.str("handle") ?: "",
                    displayName = item.str("display_name") ?: (item.str("handle") ?: id),
                )
            }
        }

        // 退路：只有 ID 数组
        val idArray = grants["agents"] as? JsonArray
            ?: grants["agent_ids"] as? JsonArray
            ?: return emptyList()

        return idArray.mapNotNull { element ->
            val id = runCatching { (element as JsonPrimitive).content }.getOrNull()
                ?: return@mapNotNull null
            GrantedAgent(id = id, handle = "", displayName = id.take(8) + "…")
        }
    }

    /** 把 JSON 排成带缩进的样子，方便编辑。 */
    private fun prettyJson(raw: String): String = try {
        val element = Json.parseToJsonElement(raw)
        val pretty = Json { prettyPrint = true; prettyPrintIndent = "  " }
        pretty.encodeToString(JsonElement.serializer(), element)
    } catch (e: Exception) {
        raw
    }
}
