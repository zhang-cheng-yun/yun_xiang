package com.example.chatapp.ui.server

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.example.chatapp.data.ServerConfigStore
import com.example.chatapp.data.remote.ChatApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class ServerUiState(
    /** 输入框的内容。 */
    val input: String = "",
    /** 保存中。 */
    val saving: Boolean = false,
    /** 测试中。 */
    val testing: Boolean = false,
    /** 测试结果。null 表示还没测过。 */
    val testResult: TestResult? = null,
    /** 输入校验错误。 */
    val validationError: String? = null,
    /** 当前已保存的地址（用来显示在输入框下面）。 */
    val savedUrl: String? = null,
)

sealed interface TestResult {
    data class Success(val version: String) : TestResult
    data class Failure(val reason: String) : TestResult
}

/**
 * 服务器地址设置。
 *
 * ## 为什么要有「测试连接」
 *
 * 用户填的地址可能错在十几个地方：
 *
 * - 端口写错（8000 而不是 8001）
 * - IPv6 忘了加方括号
 * - IPv4 地址是内网 IP，手机不在同一个 WiFi
 * - 服务器没启动
 * - 防火墙挡住
 * - 域名还没生效
 *
 * 如果只能「保存然后回登录页试」，用户每错一次就要往返一次，而且
 * 登录失败的错误信息（「连不上服务器」）不告诉他具体原因。
 *
 * 「测试连接」直接打 `/health`（一个不需要登录的接口），
 * 能连上就说明「网络通了」，连不上就说明「地址或网络有问题」。
 * 这一步把问题范围缩小了一半。
 */
class ServerViewModel(
    private val store: ServerConfigStore,
    private val api: ChatApi,
) : ViewModel() {

    private val _state = MutableStateFlow(ServerUiState())
    val state: StateFlow<ServerUiState> = _state.asStateFlow()

    /** 读当前已保存的地址，填进输入框。 */
    fun load() {
        viewModelScope.launch {
            val saved = store.serverUrl()
            _state.update {
                it.copy(input = saved ?: it.input, savedUrl = saved)
            }
        }
    }

    fun onInputChange(text: String) {
        _state.update {
            it.copy(
                input = text,
                // 用户一开始改，就清掉上次的测试结果和错误
                testResult = null,
                validationError = null,
            )
        }
    }

    /** 测一次 `/health`。不保存，只是验证。 */
    fun test() {
        val raw = _state.value.input
        val error = ServerConfigStore.validate(raw)
        if (error != null) {
            _state.update { it.copy(validationError = error) }
            return
        }

        val normalized = ServerConfigStore.normalizeServerUrl(raw)
        if (normalized == null) {
            _state.update { it.copy(validationError = "地址格式不对") }
            return
        }

        _state.update { it.copy(testing = true, testResult = null, validationError = null) }

        viewModelScope.launch {
            val result = api.healthAt(normalized)
            _state.update { it.copy(testing = false, testResult = result) }
        }
    }

    /**
     * 保存并生效。
     *
     * 保存后调用 [onSaved]，由上层切到登录页或主界面。
     */
    fun save(onSaved: (String) -> Unit) {
        val raw = _state.value.input
        val error = ServerConfigStore.validate(raw)
        if (error != null) {
            _state.update { it.copy(validationError = error) }
            return
        }

        val normalized = ServerConfigStore.normalizeServerUrl(raw)
        if (normalized == null) {
            _state.update { it.copy(validationError = "地址格式不对") }
            return
        }

        _state.update { it.copy(saving = true, validationError = null) }

        viewModelScope.launch {
            store.save(normalized)
            _state.update { it.copy(saving = false, savedUrl = normalized) }
            onSaved(normalized)
        }
    }
}
