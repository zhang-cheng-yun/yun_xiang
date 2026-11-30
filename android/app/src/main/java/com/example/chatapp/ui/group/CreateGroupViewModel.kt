package com.example.chatapp.ui.group

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.example.chatapp.data.model.User
import com.example.chatapp.data.model.parseFriendList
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

/**
 * 建群页面。
 *
 * ## 为什么只能从好友里选
 *
 * 服务端的群聊**不要求好友关系**（谁都能被拉进群）。但客户端只列好友，
 * 因为：
 *
 * 1. App 里没有「按 @用户名搜人」的入口（只有好友页有）
 * 2. 建群时直接输别人的 @用户名 很容易打错，而且打错了对方会收到一个
 *    莫名其妙的群
 * 3. 实际使用中「建群」几乎总是拉熟人
 *
 * 想拉非好友，可以先进群再邀请（邀请接口也是同一个，服务端不区分）。
 *
 * ## 为什么最少选 2 个
 *
 * 服务端要求群至少 3 人（含自己），所以这边至少选 2 个好友。
 * 前端先拦一道，用户不用等一次网络往返才知道不行。
 */
data class CreateGroupUiState(
    val title: String = "",
    val friends: List<User> = emptyList(),
    /** 选中的好友 id。 */
    val selected: Set<String> = emptySet(),
    val loading: Boolean = false,
    val creating: Boolean = false,
    val error: String? = null,
    /** 创建成功后拿到的会话 id。界面据此关闭自己并进入聊天。 */
    val createdId: String? = null,
    val createdTitle: String? = null,
) {
    /** 能不能点「创建」。 */
    val canCreate: Boolean
        get() = title.isNotBlank() && selected.size >= 2 && !creating

    /** 群里一共几个人（含自己）。 */
    val totalMembers: Int get() = selected.size + 1
}

class CreateGroupViewModel(
    private val api: ChatApi,
    private val onAuthFailed: () -> Unit,
) : ViewModel() {

    private val _state = MutableStateFlow(CreateGroupUiState())
    val state: StateFlow<CreateGroupUiState> = _state.asStateFlow()

    init {
        loadFriends()
    }

    private fun loadFriends() {
        _state.update { it.copy(loading = true, error = null) }
        viewModelScope.launch {
            try {
                val response = api.friends()
                // parseFriendList 返回 List<Friend>，这里只要里面的 user
                val list = parseFriendList(response).map { it.user }
                _state.update { it.copy(loading = false, friends = list, error = null) }
            } catch (e: ApiException) {
                if (e.isAuthError) {
                    onAuthFailed()
                    return@launch
                }
                _state.update { it.copy(loading = false, error = e.displayMessage()) }
            } catch (e: NetworkException) {
                _state.update { it.copy(loading = false, error = e.message) }
            } catch (e: Exception) {
                _state.update { it.copy(loading = false, error = "读取好友失败：${e.message}") }
            }
        }
    }

    fun refresh() = loadFriends()

    fun setTitle(value: String) {
        // 群名上限 50 字符（服务端 TITLE_MAX）。这里也截一下，
        // 免得用户输入很长再被拒。
        _state.update { it.copy(title = value.take(50), error = null) }
    }

    fun toggle(userId: String) {
        _state.update { s ->
            val next = if (userId in s.selected) s.selected - userId else s.selected + userId
            s.copy(selected = next, error = null)
        }
    }

    fun create() {
        val s = _state.value
        if (!s.canCreate) return

        _state.update { it.copy(creating = true, error = null) }
        viewModelScope.launch {
            try {
                val response = api.createConversation(
                    kind = "group",
                    title = s.title.trim(),
                    memberIds = s.selected.toList(),
                )
                val conversation = response.obj("conversation")
                val id = conversation?.str("id")

                _state.update {
                    it.copy(
                        creating = false,
                        createdId = id,
                        createdTitle = conversation?.str("title") ?: s.title.trim(),
                    )
                }
            } catch (e: ApiException) {
                if (e.isAuthError) {
                    onAuthFailed()
                    return@launch
                }
                _state.update { it.copy(creating = false, error = friendly(e)) }
            } catch (e: NetworkException) {
                _state.update { it.copy(creating = false, error = e.message) }
            } catch (e: Exception) {
                _state.update { it.copy(creating = false, error = "创建失败：${e.message}") }
            }
        }
    }

    /** 界面消费完「创建成功」后清掉，避免重组时重复导航。 */
    fun consumeCreated() {
        _state.update { it.copy(createdId = null, createdTitle = null) }
    }

    fun clearError() {
        _state.update { it.copy(error = null) }
    }
}

/**
 * 把建群时可能遇到的错误翻译成人话。
 *
 * 这几个错误用户基本不会遇到（前端已经拦了），但万一被绕过
 * （比如好友列表过期、对方账号被删），提示要说得清楚。
 */
private fun friendly(e: ApiException): String = when (e.code) {
    "conv.group_too_small" -> "群至少要有 3 个人（你加上 2 个好友）"
    "conv.group_full" -> "群人数已达上限（50 人）"
    "conv.invalid_group" -> "群名不合要求：不能为空，最长 50 个字符"
    "user.not_found" -> "有好友的账号已不存在，刷新好友列表后重试"
    "conv.agent_cannot_own" -> "agent 不能当群主"
    else -> e.displayMessage()
}
