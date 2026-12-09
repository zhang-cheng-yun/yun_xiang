package com.example.chatapp.ui.friends

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.example.chatapp.data.model.ConversationSummary
import com.example.chatapp.data.model.Friend
import com.example.chatapp.data.model.FriendRequest
import com.example.chatapp.data.model.parseConversationSummary
import com.example.chatapp.data.model.parseFriendList
import com.example.chatapp.data.model.parseFriendRequests
import com.example.chatapp.data.remote.ApiException
import com.example.chatapp.data.remote.ChatApi
import com.example.chatapp.data.remote.runApi
import com.example.chatapp.data.remote.NetworkException
import com.example.chatapp.data.remote.str
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class FriendsUiState(
    val loading: Boolean = true,
    val friends: List<Friend> = emptyList(),
    val incoming: List<FriendRequest> = emptyList(),
    val outgoing: List<FriendRequest> = emptyList(),
    val error: String? = null,
    /** 操作结果提示（比如「已发送申请」）。 */
    val toast: String? = null,
    /** 正在处理某个申请（禁用按钮）。 */
    val busyRequestId: String? = null,
    /** 正在打开某个好友的私聊（显示转圈）。 */
    val openingFriendId: String? = null,
)

/**
 * 好友管理。
 *
 * ## 三块数据
 *
 * - `friends`：已经是好友的人
 * - `incoming`：别人发给我的申请（可以同意/拒绝）
 * - `outgoing`：我发出去的申请（可以撤回）
 *
 * 三块一起加载，一次刷新全部更新。分开加载会让界面出现「好友有了但申请还没出来」
 * 的中间状态，不如一次性换掉。
 *
 * ## 加好友的输入格式
 *
 * 必须带 `@`。这和服务端的 `user.handle_needs_at` 一致。
 * 界面上会提示，本地也先检查一遍，避免明显不合法的请求打出去。
 */
class FriendsViewModel(
    private val api: ChatApi,
    private val onAuthFailed: () -> Unit,
) : ViewModel() {

    private val _state = MutableStateFlow(FriendsUiState())
    val state: StateFlow<FriendsUiState> = _state.asStateFlow()

    fun load() {
        _state.update { it.copy(loading = true, error = null) }

        viewModelScope.launch {
            val (friendsResp, incomingResp, outgoingResp) = runApi(
                onError = { msg -> _state.update { it.copy(loading = false, error = msg) } },
                onAuthFailed = onAuthFailed,
            ) {
                Triple(api.friends(), api.incomingRequests(), api.outgoingRequests())
            } ?: return@launch

            _state.update {
                it.copy(
                    loading = false,
                    friends = parseFriendList(friendsResp),
                    incoming = parseFriendRequests(incomingResp),
                    outgoing = parseFriendRequests(outgoingResp),
                    error = null,
                )
            }
        }
    }

    /** 发好友申请。`query` 可以是 `@alice` 或用户 ID。 */
    fun sendRequest(query: String, message: String?) {
        val trimmed = query.trim()
        if (trimmed.isEmpty()) {
            _state.update { it.copy(toast = "请输入 @用户名") }
            return
        }
        // 本地先检查 @ 前缀，省一次网络往返
        if (!trimmed.startsWith("@")) {
            _state.update { it.copy(toast = "用户名要以 @ 开头，比如 @alice") }
            return
        }

        viewModelScope.launch {
            val toastOnError: (String) -> Unit = { msg -> _state.update { it.copy(toast = msg) } }

            // 先把 @handle 换成 user_id
            val found = runApi(onError = toastOnError, onAuthFailed = onAuthFailed) {
                api.findUser(trimmed)
            } ?: return@launch

            val userId = com.example.chatapp.data.remote.objOf(found["user"])?.str("id")
            if (userId.isNullOrEmpty()) {
                _state.update { it.copy(toast = "找不到这个用户") }
                return@launch
            }

            runApi(onError = toastOnError, onAuthFailed = onAuthFailed) {
                api.sendFriendRequest(userId, message?.trim()?.ifEmpty { null })
            } ?: return@launch

            _state.update { it.copy(toast = "申请已发送") }
            load()
        }
    }

    fun accept(requestId: String) = actOnRequest(requestId) { api.acceptFriendRequest(it) }

    fun reject(requestId: String) = actOnRequest(requestId) { api.rejectFriendRequest(it) }

    fun withdraw(requestId: String) = actOnRequest(requestId) { api.withdrawFriendRequest(it) }

    private fun actOnRequest(requestId: String, action: suspend (String) -> Unit) {
        _state.update { it.copy(busyRequestId = requestId) }

        viewModelScope.launch {
            runApi(
                onError = { msg ->
                    _state.update { it.copy(busyRequestId = null, toast = msg) }
                },
                onAuthFailed = onAuthFailed,
            ) { action(requestId) } ?: return@launch

            _state.update { it.copy(busyRequestId = null) }
            load()
        }
    }

    /** 删好友。 */
    fun removeFriend(userId: String) {
        viewModelScope.launch {
            runApi(
                onError = { msg -> _state.update { it.copy(toast = msg) } },
                onAuthFailed = onAuthFailed,
            ) { api.removeFriend(userId) } ?: return@launch

            _state.update { it.copy(toast = "已删除好友") }
            load()
        }
    }

    /**
     * 和某个好友开始私聊。
     *
     * 服务端对「已经存在的私聊」会直接返回那一条（不重复创建），
     * 所以这里不用先查有没有。
     *
     * 成功时通过 [onOpenConversation] 回调把会话交给上层去打开。
     */
    fun openDirectChat(friend: Friend) {
        _state.update { it.copy(openingFriendId = friend.user.id) }

        viewModelScope.launch {
            val response = runApi(
                onError = { msg ->
                    _state.update { it.copy(openingFriendId = null, toast = msg) }
                },
                onAuthFailed = onAuthFailed,
            ) {
                api.createConversation(
                    kind = "direct",
                    title = null,
                    memberIds = listOf(friend.user.id),
                )
            } ?: return@launch

            // 响应是 {conversation: {...}}，字段比列表项少：
            // 没有 display_title / peer / last_message / unread_count。
            // 所以解析出来之后要用好友信息补齐，否则聊天界面标题会显示「会话」。
            val parsed = parseConversationSummary(response)
            val summary = parsed?.copy(
                displayTitle = friend.user.displayName,
                peer = friend.user,
            ) ?: run {
                // 兜底：响应里连 conversation 都没有
                val conv = com.example.chatapp.data.remote.objOf(response["conversation"])
                val id = conv?.str("id")
                if (id == null) null
                else ConversationSummary(
                    id = id,
                    kind = "direct",
                    title = null,
                    displayTitle = friend.user.displayName,
                    peer = friend.user,
                    lastMessageText = null,
                    lastMessageSeq = 0L,
                    unreadCount = 0,
                    myRole = "member",
                )
            }

            _state.update { it.copy(openingFriendId = null) }

            if (summary != null) {
                onOpenConversation?.invoke(summary)
            } else {
                _state.update { it.copy(toast = "建会话成功但响应格式不对") }
            }
        }
    }

    /** 由 RootScreen 注入：建好私聊后打开聊天界面。 */
    var onOpenConversation: ((ConversationSummary) -> Unit)? = null

    /** 用户看完提示后清掉。 */
    fun clearToast() {
        _state.update { it.copy(toast = null) }
    }
}
