package com.example.chatapp.ui.profile

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.example.chatapp.data.model.User
import com.example.chatapp.data.model.parseUser
import com.example.chatapp.data.remote.ApiException
import com.example.chatapp.data.remote.ChatApi
import com.example.chatapp.data.remote.NetworkException
import com.example.chatapp.data.remote.obj
import com.example.chatapp.data.remote.str
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class ProfileUiState(
    /** 当前用户（从服务端拉的，不是本地缓存的，保证是最新的）。 */
    val user: User? = null,

    /** 输入框里的显示名。 */
    val displayNameInput: String = "",

    /** 刚选的本地图片（还没上传）。null 表示没换头像。 */
    val pendingAvatarBytes: ByteArray? = null,
    val pendingAvatarContentType: String = "",
    val pendingAvatarFilename: String = "",

    /** 用户点了「删除头像」。 */
    val clearAvatar: Boolean = false,

    val loading: Boolean = true,
    val saving: Boolean = false,
    val uploading: Boolean = false,
    val error: String? = null,
    val notice: String? = null,
) {
    /** 显示名有没有改过。 */
    val displayNameChanged: Boolean
        get() = user != null && displayNameInput.trim() != user.displayName

    /** 头像有没有改过（换新的或删除）。 */
    val avatarChanged: Boolean
        get() = pendingAvatarBytes != null || clearAvatar

    /** 有没有任何改动。 */
    val hasChanges: Boolean
        get() = displayNameChanged || avatarChanged
}

/**
 * 编辑个人资料。
 *
 * ## 头像的两步流程
 *
 * ```
 * 1. 选图片 → 读字节存在本地（不上传）
 * 2. 点「保存」→ 上传文件 → 拿到 /files/xxx → PATCH /api/me 设置 avatar_url
 * ```
 *
 * **为什么不选完立刻上传**：
 *
 * 用户可能选了图片之后又反悔（想换一张、或者干脆不改）。如果每次都立刻上传，
 * 服务端会堆积一堆没被引用的文件。
 *
 * 攒到最后一起提交，只上传真正用到的那个。
 *
 * ## 为什么改完要给上层回调
 *
 * 显示名和头像在多个地方显示（设置页、会话列表、聊天界面）。改完之后
 * `AppViewModel` 里缓存的 user 也要更新，否则其它界面还是旧数据。
 */
class ProfileViewModel(
    private val api: ChatApi,
    private val onAuthFailed: () -> Unit,
    /** 保存成功后把新用户信息交回上层。 */
    private val onProfileUpdated: (User) -> Unit,
) : ViewModel() {

    private val _state = MutableStateFlow(ProfileUiState())
    val state: StateFlow<ProfileUiState> = _state.asStateFlow()

    /** 从服务端拉最新资料。 */
    fun load() {
        _state.update { it.copy(loading = true, error = null) }

        viewModelScope.launch {
            try {
                val response = api.me()
                val user = parseUser(response["user"])
                if (user == null) {
                    _state.update { it.copy(loading = false, error = "服务器返回的用户信息不完整") }
                    return@launch
                }
                _state.update {
                    it.copy(
                        loading = false,
                        user = user,
                        displayNameInput = user.displayName,
                        error = null,
                    )
                }
            } catch (e: NetworkException) {
                _state.update { it.copy(loading = false, error = "连不上服务器：${e.message}") }
            } catch (e: ApiException) {
                if (e.isAuthError) onAuthFailed()
                else _state.update { it.copy(loading = false, error = e.displayMessage()) }
            } catch (e: Exception) {
                _state.update { it.copy(loading = false, error = e.message ?: "加载失败") }
            }
        }
    }

    fun onDisplayNameChange(value: String) {
        _state.update { it.copy(displayNameInput = value, notice = null, error = null) }
    }

    /** 用户选了新头像（还没上传）。 */
    fun onAvatarPicked(bytes: ByteArray, contentType: String, filename: String) {
        _state.update {
            it.copy(
                pendingAvatarBytes = bytes,
                pendingAvatarContentType = contentType,
                pendingAvatarFilename = filename,
                // 选了新头像，就取消「删除头像」的意图
                clearAvatar = false,
                notice = null,
                error = null,
            )
        }
    }

    /** 用户点了「删除头像」。 */
    fun onClearAvatar() {
        _state.update {
            it.copy(
                pendingAvatarBytes = null,
                clearAvatar = true,
                notice = null,
                error = null,
            )
        }
    }

    /** 撤销本地的头像改动。 */
    fun onRevertAvatar() {
        _state.update {
            it.copy(
                pendingAvatarBytes = null,
                clearAvatar = false,
                notice = null,
                error = null,
            )
        }
    }

    /**
     * 保存。
     *
     * 三步，任何一步失败就停：
     *
     * ```
     * 1. 有新头像 → 上传 → 拿到 /files/xxx
     * 2. PATCH display_name（如果改了）
     * 3. PATCH avatar_url（如果改了）
     * ```
     *
     * **为什么第 2、3 步分开调**：服务端支持一次传两个字段（我们已经测过），
     * 分开只是为了「错误信息更具体」——如果失败了，能知道是名字的问题还是
     * 头像的问题。
     */
    fun save() {
        val current = _state.value
        if (!current.hasChanges || current.saving || current.uploading) return

        val newName = current.displayNameInput.trim()
        if (current.displayNameChanged && newName.isEmpty()) {
            _state.update { it.copy(error = "显示名不能为空") }
            return
        }

        viewModelScope.launch {
            try {
                // 第一步：有新头像就上传
                var avatarUrl: String? = null
                val bytes = current.pendingAvatarBytes
                if (bytes != null) {
                    _state.update { it.copy(uploading = true) }
                    val uploaded = api.uploadFile(
                        bytes,
                        current.pendingAvatarContentType,
                        current.pendingAvatarFilename,
                    )
                    avatarUrl = uploaded.str("url") ?: uploaded.str("id")?.let { "/files/$it" }
                    _state.update { it.copy(uploading = false) }

                    if (avatarUrl.isNullOrEmpty()) {
                        _state.update {
                            it.copy(error = "上传成功但服务器没返回文件地址")
                        }
                        return@launch
                    }
                } else if (current.clearAvatar) {
                    // 空串表示清空（服务端把空串和 null 都当作清空）
                    avatarUrl = ""
                }

                _state.update { it.copy(saving = true) }

                // 第二步和第三步合并成一次请求（服务端支持）
                val displayName = if (current.displayNameChanged) newName else null
                val response = api.updateProfile(
                    displayName = displayName,
                    avatarUrl = avatarUrl,
                )

                val updated = parseUser(response["user"])
                _state.update { s ->
                    s.copy(
                        saving = false,
                        user = updated ?: s.user,
                        displayNameInput = updated?.displayName ?: s.displayNameInput,
                        pendingAvatarBytes = null,
                        clearAvatar = false,
                        notice = "已保存",
                    )
                }

                if (updated != null) {
                    onProfileUpdated(updated)
                }
            } catch (e: ApiException) {
                if (e.isAuthError) {
                    onAuthFailed()
                    return@launch
                }
                _state.update {
                    it.copy(
                        saving = false,
                        uploading = false,
                        error = when (e.code) {
                            "auth.invalid_display_name" -> e.displayMessage()
                            "file.unsupported_image" -> "这个文件不是支持的图片格式"
                            "file.too_large" -> "图片太大了（上限 50 MB）"
                            else -> e.displayMessage()
                        },
                    )
                }
            } catch (e: NetworkException) {
                _state.update {
                    it.copy(saving = false, uploading = false, error = "保存失败：${e.message}")
                }
            } catch (e: Exception) {
                _state.update {
                    it.copy(saving = false, uploading = false, error = e.message ?: "保存失败")
                }
            }
        }
    }

    fun clearNotice() {
        _state.update { it.copy(notice = null) }
    }

    fun clearError() {
        _state.update { it.copy(error = null) }
    }
}
