package com.example.chatapp.ui.conversations

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.example.chatapp.data.model.ConversationSummary
import com.example.chatapp.data.model.parseConversationList
import com.example.chatapp.data.remote.ApiException
import com.example.chatapp.data.remote.ChatApi
import com.example.chatapp.data.remote.NetworkException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class ConversationsUiState(
    val loading: Boolean = false,
    /** 首次加载中（列表还空着）。用来区分「下拉刷新」和「第一次进来」。 */
    val initialLoading: Boolean = true,
    val conversations: List<ConversationSummary> = emptyList(),
    val error: String? = null,
)

/**
 * 会话列表。
 *
 * ## 现在只做「读」
 *
 * 建会话、加好友这些操作在 A5。现在先把列表显示出来，
 * 证明能从服务端拿到正确数据。
 *
 * ## 什么时候刷新
 *
 * - 进入界面时（[load]）
 * - 用户下拉（[refresh]）
 * - A3 之后收到 WebSocket 的 `message.created` 也会触发刷新
 */
class ConversationListViewModel(private val api: ChatApi) : ViewModel() {

    private val _state = MutableStateFlow(ConversationsUiState())
    val state: StateFlow<ConversationsUiState> = _state.asStateFlow()

    /** token 失效时通知上层切回登录页。 */
    var onAuthFailed: (() -> Unit)? = null

    fun load() {
        if (_state.value.loading) return
        refresh(initial = _state.value.conversations.isEmpty())
    }

    fun refresh(initial: Boolean = false) {
        _state.update { it.copy(loading = true, initialLoading = initial, error = null) }

        viewModelScope.launch {
            try {
                val response = api.conversations()
                val list = parseConversationList(response)
                _state.update {
                    it.copy(
                        loading = false,
                        initialLoading = false,
                        conversations = list,
                        error = null,
                    )
                }
            } catch (e: NetworkException) {
                _state.update {
                    it.copy(
                        loading = false,
                        initialLoading = false,
                        error = "连不上服务器：${e.message}",
                    )
                }
            } catch (e: ApiException) {
                if (e.isAuthError) {
                    onAuthFailed?.invoke()
                } else {
                    _state.update {
                        it.copy(
                            loading = false,
                            initialLoading = false,
                            error = e.displayMessage(),
                        )
                    }
                }
            } catch (e: Exception) {
                _state.update {
                    it.copy(
                        loading = false,
                        initialLoading = false,
                        error = e.message ?: "未知错误",
                    )
                }
            }
        }
    }

    /**
     * 删除聊天记录。
     *
     * 服务端只把「隐藏到当前 seq」记下来，消息本身不删。删完后会话
     * 从列表消失；对方再发消息时会话自动回来。
     *
     * ## 为什么先从本地移除再刷新
     *
     * 服务端返回成功到列表刷新之间有个空档（网络往返）。如果只等刷新，
     * 用户会看到那一行「删了又回来了一下」。先本地移除，视觉上是即时的。
     *
     * @param onError 失败时的提示。成功时不回调。
     */
    fun deleteMessages(conversationId: String, onError: (String) -> Unit) {
        // 先从列表里拿掉，动画才是即时的
        _state.update { current ->
            current.copy(conversations = current.conversations.filterNot { it.id == conversationId })
        }

        viewModelScope.launch {
            try {
                api.hideMessages(conversationId)
            } catch (e: NetworkException) {
                onError("连不上服务器：${e.message}")
                refresh()
            } catch (e: ApiException) {
                if (e.isAuthError) onAuthFailed?.invoke() else onError(e.displayMessage())
                refresh()
            } catch (e: Exception) {
                onError(e.message ?: "未知错误")
                refresh()
            }
        }
    }

    /**
     * 删除会话（只对已解散的群有效）。
     *
     * 和 [deleteMessages] 的区别：这个不会因为新消息而回来。
     * 服务端会拒绝未解散的群（`conv.not_dissolved`），所以这里只在
     * 已解散的行上提供这个入口。
     */
    fun deleteConversation(conversationId: String, onError: (String) -> Unit) {
        _state.update { current ->
            current.copy(conversations = current.conversations.filterNot { it.id == conversationId })
        }

        viewModelScope.launch {
            try {
                api.hideConversation(conversationId)
            } catch (e: NetworkException) {
                onError("连不上服务器：${e.message}")
                refresh()
            } catch (e: ApiException) {
                if (e.isAuthError) onAuthFailed?.invoke() else onError(e.displayMessage())
                refresh()
            } catch (e: Exception) {
                onError(e.message ?: "未知错误")
                refresh()
            }
        }
    }
}
