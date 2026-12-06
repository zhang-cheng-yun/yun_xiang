package com.example.chatapp.ui.group

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.example.chatapp.data.model.User
import com.example.chatapp.data.model.parseFriendList
import com.example.chatapp.data.model.parseUser
import com.example.chatapp.data.remote.ApiException
import com.example.chatapp.data.remote.ChatApi
import com.example.chatapp.data.remote.NetworkException
import com.example.chatapp.data.remote.arrayOf
import com.example.chatapp.data.remote.long
import com.example.chatapp.data.remote.obj
import com.example.chatapp.data.remote.str
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject

/**
 * 群成员。`membership.role` 决定界面上显示什么操作按钮。
 */
data class GroupMember(
    val user: User,
    val role: String,
    val joinedAt: Long,
    val leftAt: Long?,
) {
    /** 还在群里吗。退群的人保留在成员列表里（历史消息要显示他们的名字）。 */
    val isActive: Boolean get() = leftAt == null

    val isOwner: Boolean get() = role == "owner"
    val isAdmin: Boolean get() = role == "admin"
}

/**
 * 群详情页。
 *
 * ## 三种权限，界面上按钮不同
 *
 * ```text
 * 群主   能邀请、踢任何人（除自己）、改群名、设/撤管理员、转让、解散、退群
 * 管理员 能邀请、踢普通成员、改群名、退群
 * 成员   能邀请、退群
 * ```
 *
 * `canXxx` 属性集中算这些，界面只读不改。
 */
data class GroupDetailUiState(
    /** 当前用户 id。用来判断「哪一行是我」。 */
    val myId: String = "",
    val title: String = "",
    val members: List<GroupMember> = emptyList(),
    /** 我自己的角色。 */
    val myRole: String = "member",
    val loading: Boolean = true,
    val error: String? = null,

    /** 邀请面板用的候选好友。 */
    val candidates: List<User> = emptyList(),
    val loadingCandidates: Boolean = false,

    /** 正在执行某个操作（显示转圈）。 */
    val busy: Boolean = false,
    /** 操作失败提示。 */
    val actionError: String? = null,

    /** 退群成功后置 true，界面据此退出。 */
    val left: Boolean = false,
    /** 解散成功后置 true。 */
    val dissolved: Boolean = false,
) {
    val iAmOwner: Boolean get() = myRole == "owner"
    val iAmAdmin: Boolean get() = myRole == "admin"
    /** 群主或管理员。 */
    val canManage: Boolean get() = iAmOwner || iAmAdmin

    /** 能改群名（群主 + 管理员）。 */
    val canRename: Boolean get() = canManage

    /** 能踢人（群主 + 管理员）。 */
    val canKick: Boolean get() = canManage

    /** 能解散（只有群主）。 */
    val canDissolve: Boolean get() = iAmOwner

    /** 能设/撤管理员（只有群主）。 */
    val canSetRole: Boolean get() = iAmOwner

    val activeMembers: List<GroupMember> get() = members.filter { it.isActive }

    /** 按角色排序：群主 → 管理员 → 成员。 */
    val sortedMembers: List<GroupMember>
        get() = members.sortedBy {
            when {
                !it.isActive -> 3
                it.isOwner -> 0
                it.isAdmin -> 1
                else -> 2
            }
        }
}

class GroupDetailViewModel(
    private val conversationId: String,
    private val api: ChatApi,
    private val myUserId: String,
    private val onAuthFailed: () -> Unit,
) : ViewModel() {

    private val _state = MutableStateFlow(GroupDetailUiState(myId = myUserId))
    val state: StateFlow<GroupDetailUiState> = _state.asStateFlow()

    init {
        load()
    }

    /**
     * 拉会话详情。
     *
     * ## 为什么不用 parseMemberMap
     *
     * `parseMemberMap` 返回 `Map<String, User>`，丢了 membership（角色、
     * 加入时间）——而群详情页最需要的恰恰是角色。所以这里自己解析。
     */
    fun load() {
        _state.update { it.copy(loading = true, error = null) }
        viewModelScope.launch {
            try {
                val response = api.conversation(conversationId)
                val title = response.obj("conversation")?.str("title") ?: ""
                val members = parseMembers(response)

                val mine = members.firstOrNull { it.user.id == myUserId }
                _state.update {
                    it.copy(
                        loading = false,
                        error = null,
                        title = title,
                        members = members,
                        myRole = mine?.role ?: "member",
                    )
                }
            } catch (e: ApiException) {
                if (e.isAuthError) {
                    onAuthFailed()
                    return@launch
                }
                _state.update { it.copy(loading = false, error = e.displayMessage()) }
            } catch (e: NetworkException) {
                _state.update { it.copy(loading = false, error = e.message) }
            } catch (e: Exception) {
                _state.update { it.copy(loading = false, error = "读取失败：${e.message}") }
            }
        }
    }

    private fun parseMembers(root: JsonObject): List<GroupMember> {
        val out = mutableListOf<GroupMember>()
        for (item in arrayOf(root["members"])) {
            // parseUser 接受 JsonElement?，直接用
            val user = parseUser(item["user"]) ?: continue
            val ms = item.obj("membership") ?: continue
            out.add(
                GroupMember(
                    user = user,
                    role = ms.str("role") ?: "member",
                    joinedAt = ms.long("joined_at") ?: 0L,
                    // JSON null 时 long() 返回 null，正好表示「还在群里」
                    leftAt = ms.long("left_at"),
                )
            )
        }
        return out
    }

    // ------------------------------------------------------------------
    // 邀请
    // ------------------------------------------------------------------

    /** 打开邀请面板时加载候选好友（已在群里的排除掉）。 */
    fun loadCandidates() {
        _state.update { it.copy(loadingCandidates = true) }
        viewModelScope.launch {
            try {
                val response = api.friends()
                val inGroup = _state.value.members.filter { it.isActive }.map { it.user.id }.toSet()
                val list = parseFriendList(response)
                    .map { it.user }
                    .filter { it.id !in inGroup }
                _state.update { it.copy(loadingCandidates = false, candidates = list) }
            } catch (e: Exception) {
                _state.update { it.copy(loadingCandidates = false, candidates = emptyList()) }
            }
        }
    }

    fun invite(userId: String) {
        runAction {
            api.inviteMember(conversationId, userId)
            // 邀请成功后从候选里移除，并重新拉成员列表
            _state.update { it.copy(candidates = it.candidates.filterNot { u -> u.id == userId }) }
            load()
        }
    }

    // ------------------------------------------------------------------
    // 管理
    // ------------------------------------------------------------------

    fun rename(newTitle: String) {
        val t = newTitle.trim()
        if (t.isEmpty()) {
            _state.update { it.copy(actionError = "群名不能为空") }
            return
        }
        runAction {
            api.renameConversation(conversationId, t)
            _state.update { it.copy(title = t) }
        }
    }

    fun kick(userId: String) {
        runAction {
            api.kickMember(conversationId, userId)
            load()
        }
    }

    fun setRole(userId: String, role: String) {
        runAction {
            api.setRole(conversationId, userId, role)
            load()
        }
    }

    fun leave() {
        runAction {
            api.leaveConversation(conversationId)
            _state.update { it.copy(left = true) }
        }
    }

    /**
     * 界面已经处理完「退出 / 解散」并离开。
     *
     * 这两个标记是一次性的导航信号，不是状态。ViewModel 会被缓存，不清掉的话
     * 下次进同一个群会立刻再次触发「弹回列表」。
     */
    fun acknowledgeExit() {
        _state.update { it.copy(left = false, dissolved = false) }
    }

    fun dissolve() {
        runAction {
            api.dissolveConversation(conversationId)
            _state.update { it.copy(dissolved = true) }
        }
    }

    /**
     * 跑一个会改状态的操作。
     *
     * 统一的 busy / error 处理：操作期间显示转圈，失败时把错误放到
     * `actionError` 让界面弹提示。避免每个操作重复写一遍 catch。
     */
    private fun runAction(block: suspend () -> Unit) {
        _state.update { it.copy(busy = true, actionError = null) }
        viewModelScope.launch {
            try {
                block()
                _state.update { it.copy(busy = false) }
            } catch (e: ApiException) {
                if (e.isAuthError) {
                    onAuthFailed()
                    return@launch
                }
                _state.update { it.copy(busy = false, actionError = friendlyAction(e)) }
            } catch (e: NetworkException) {
                _state.update { it.copy(busy = false, actionError = e.message) }
            } catch (e: Exception) {
                _state.update { it.copy(busy = false, actionError = "操作失败：${e.message}") }
            }
        }
    }

    fun clearActionError() {
        _state.update { it.copy(actionError = null) }
    }
}

/**
 * 把管理操作的错误码翻译成人话。
 */
private fun friendlyAction(e: ApiException): String = when (e.code) {
    "conv.cannot_rename" -> "只有群主和管理员能改群名"
    "conv.cannot_kick" -> "你不能移出这个人（可能是群主，或者你的权限不够）"
    "conv.not_owner" -> "只有群主能做这个操作"
    "conv.not_admin" -> "需要管理员权限"
    "conv.owner_must_transfer" -> "群主退群前必须先把群主转给别人"
    "conv.group_full" -> "群人数已达上限（50 人）"
    "conv.agent_not_yours" -> "这个 agent 不是你的，只有它的创建者能邀请它"
    "conv.cannot_dissolve" -> "只有群主能解散"
    "conv.dissolved" -> "这个群已经被解散了"
    else -> e.displayMessage()
}
