package com.example.chatapp.ui.login

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.example.chatapp.data.remote.ChatApi
import com.example.chatapp.data.remote.NetworkException
import com.example.chatapp.data.remote.str
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** 登录页的两个模式。 */
enum class AuthMode { Login, Register }

data class LoginUiState(
    val mode: AuthMode = AuthMode.Login,
    val handle: String = "",
    val password: String = "",
    /** 注册时的显示名。登录时不用。 */
    val displayName: String = "",
    val loading: Boolean = false,
    /** 错误提示。null 表示没有错误。 */
    val error: String? = null,
    /** 登录成功。携带 token 和用户 JSON，交给 AppViewModel 保存。 */
    val success: LoginSuccess? = null,
)

data class LoginSuccess(val token: String, val userJson: String)

/**
 * 登录/注册页的状态。
 *
 * ## 为什么不把 token 存这里
 *
 * 这个 ViewModel 只负责「发请求、显示错误」。存 token 是 AppViewModel 的
 * 事——那样退出登录、token 失效这些逻辑只需要在一个地方处理。
 */
class LoginViewModel(private val api: ChatApi) : ViewModel() {

    private val _state = MutableStateFlow(LoginUiState())
    val state: StateFlow<LoginUiState> = _state.asStateFlow()

    fun switchMode(mode: AuthMode) {
        _state.update { it.copy(mode = mode, error = null) }
    }

    fun onHandleChange(value: String) {
        _state.update { it.copy(handle = value, error = null) }
    }

    fun onPasswordChange(value: String) {
        _state.update { it.copy(password = value, error = null) }
    }

    fun onDisplayNameChange(value: String) {
        _state.update { it.copy(displayName = value, error = null) }
    }

    /**
     * 提交。
     *
     * 登录和注册的流程一样：发请求 → 拿到 token → 交给上层。
     * 注册成功后服务端**不返回 token**（需要再登录一次），所以注册分支
     * 要自动接着调一次登录。这样用户点一次「注册」就进去了。
     */
    fun submit() {
        val current = _state.value
        if (current.loading) return

        // 本地先做一次基本校验，避免明显不合法的请求打出去
        val handle = current.handle.trim()
        if (handle.isEmpty()) {
            _state.update { it.copy(error = "请输入用户名") }
            return
        }
        if (current.password.isEmpty()) {
            _state.update { it.copy(error = "请输入密码") }
            return
        }

        _state.update { it.copy(loading = true, error = null) }

        viewModelScope.launch {
            try {
                if (current.mode == AuthMode.Register) {
                    api.register(
                        handle = handle,
                        password = current.password,
                        displayName = current.displayName.trim().ifEmpty { null },
                    )
                    // 注册成功后自动登录
                }

                val response = api.login(handle, current.password)
                val token = response.str("token")
                val userJson = response["user"]?.toString()

                if (token.isNullOrEmpty() || userJson.isNullOrEmpty()) {
                    _state.update {
                        it.copy(loading = false, error = "服务器返回的数据不完整")
                    }
                    return@launch
                }

                _state.update {
                    it.copy(loading = false, success = LoginSuccess(token, userJson))
                }
            } catch (e: NetworkException) {
                _state.update {
                    it.copy(
                        loading = false,
                        error = "${e.message}。检查服务器是否在跑、地址是否正确。",
                    )
                }
            } catch (e: com.example.chatapp.data.remote.ApiException) {
                // 业务错误：用户名被占用、密码错误、注册已关闭等
                val message = when (e.code) {
                    "auth.handle_taken" -> "这个用户名已经被占用了"
                    "auth.credentials_invalid" -> "用户名或密码不正确"
                    "auth.registration_closed" -> "注册已关闭，请联系管理员"
                    "auth.invalid_handle" -> "用户名不合法（3-32 个字符，字母数字下划线）"
                    "auth.invalid_password" -> "密码太短（至少要 8 个字符）"
                    else -> e.displayMessage()
                }
                _state.update { it.copy(loading = false, error = message) }
            } catch (e: Exception) {
                _state.update {
                    it.copy(loading = false, error = e.message ?: "未知错误")
                }
            }
        }
    }

    /** 上层处理完 `success` 后调，避免重复触发。 */
    fun consumeSuccess() {
        _state.update { it.copy(success = null) }
    }
}
