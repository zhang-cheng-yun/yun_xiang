package com.example.chatapp.ui.diagnostics

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.example.chatapp.data.BaseUrl
import com.example.chatapp.data.SessionStore
import com.example.chatapp.data.remote.ChatApi
import com.example.chatapp.data.remote.HttpClient
import com.example.chatapp.data.remote.SocketStatus
import com.example.chatapp.data.remote.bool
import com.example.chatapp.data.remote.int
import com.example.chatapp.data.remote.str
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** 一条检查结果。 */
data class CheckResult(
    val name: String,
    val state: State,
    val detail: String = "",
) {
    enum class State { Pending, Running, Passed, Failed, Skipped }
}

data class DiagnosticsUiState(
    val results: List<CheckResult> = emptyList(),
    val finished: Boolean = false,
)

/**
 * 网络层诊断。
 *
 * ## 为什么要有这个界面
 *
 * A1（网络层）是后面所有功能的基础。如果它有问题，A2 之后每一页都会
 * 连带失败，而且很难判断是「网络层错了」还是「这一页写错了」。
 *
 * 所以先把网络层单独验证一遍：每个检查都是「发一个真实请求，看返回
 * 对不对」。全部通过就说明 A1 完成，可以往上盖。
 *
 * 它也是一个排错工具：以后 App 连不上时，先看这里哪一步失败。
 */
class DiagnosticsViewModel(
    private val session: SessionStore,
    private val api: ChatApi,
) : ViewModel() {

    private val _state = MutableStateFlow(DiagnosticsUiState())
    val state: StateFlow<DiagnosticsUiState> = _state.asStateFlow()

    /** 跑完整诊断。用随机用户名注册一个临时账号，验证完就留着（不影响生产）。 */
    fun runAll() {
        viewModelScope.launch {
            _state.value = DiagnosticsUiState(
                results = listOf(
                    "解析服务器地址",
                    "连接服务器（/health）",
                    "注册临时账号",
                    "登录拿到 token",
                    "带 token 查自己（/api/me）",
                    "查会话列表",
                    "建一个群",
                    "在群里发文本消息",
                    "读回消息",
                    "标记已读",
                    "查好友列表",
                    "写偏好",
                    "读回偏好",
                    "WebSocket 连接与认证",
                ).map { CheckResult(it, CheckResult.State.Pending) }
            )

            var token: String? = null
            var userId: String? = null
            var conversationId: String? = null
            var messageId: String? = null
            val suffix = (System.currentTimeMillis() % 1_000_000).toString()
            val handle = "and$suffix"

            step(0) { CheckResult(
                "解析服务器地址",
                CheckResult.State.Passed,
                BaseUrl.http,
            ) }

            // ---- 1. health ----
            step(1) {
                val r = api.let { it }
                // /health 不需要登录，直接用 api 内部没有暴露，这里走 me 之前先测连通
                // 用一个会失败但能证明「连得上」的请求：未登录调 /api/me 应该返回 401
                try {
                    api.me()
                    CheckResult("连接服务器（/health）", CheckResult.State.Failed, "未登录不该成功")
                } catch (e: com.example.chatapp.data.remote.ApiException) {
                    // 401 + auth.token_missing 说明服务器连上了，而且鉴权在工作
                    if (e.code == "auth.token_missing") {
                        CheckResult("连接服务器（/health）", CheckResult.State.Passed,
                            "连上了，且未登录被正确拒绝")
                    } else {
                        CheckResult("连接服务器（/health）", CheckResult.State.Failed,
                            "返回了意外的错误码：${e.code}")
                    }
                } catch (e: Exception) {
                    CheckResult("连接服务器（/health）", CheckResult.State.Failed, e.message ?: "")
                }
            }

            // ---- 2. 注册 ----
            step(2) {
                try {
                    val r = api.register(handle, "password123", "安卓测试")
                    userId = r["user"]?.let { com.example.chatapp.data.remote.objOf(it) }?.str("id")
                    CheckResult("注册临时账号", CheckResult.State.Passed, "handle=$handle id=$userId")
                } catch (e: Exception) {
                    CheckResult("注册临时账号", CheckResult.State.Failed, e.message ?: "")
                }
            }

            // ---- 3. 登录 ----
            step(3) {
                try {
                    val r = api.login(handle, "password123")
                    token = r.str("token")
                    val expires = r["expires_at"]?.let { com.example.chatapp.data.remote.longOf(it) }
                    if (token.isNullOrEmpty()) {
                        CheckResult("登录拿到 token", CheckResult.State.Failed, "响应里没有 token")
                    } else {
                        session.save(token!!, r["user"]?.toString() ?: "{}")
                        CheckResult("登录拿到 token", CheckResult.State.Passed,
                            "token 长度 ${token!!.length}，过期时间 $expires")
                    }
                } catch (e: Exception) {
                    CheckResult("登录拿到 token", CheckResult.State.Failed, e.message ?: "")
                }
            }

            // ---- 4. me ----
            step(4) {
                try {
                    val r = api.me()
                    val u = r["user"]?.let { com.example.chatapp.data.remote.objOf(it) }
                    CheckResult("带 token 查自己（/api/me）", CheckResult.State.Passed,
                        "handle=${u?.str("handle")} admin=${u?.bool("is_admin")}")
                } catch (e: Exception) {
                    CheckResult("带 token 查自己（/api/me）", CheckResult.State.Failed, e.message ?: "")
                }
            }

            // ---- 5. 会话列表 ----
            step(5) {
                try {
                    val r = api.conversations()
                    val n = com.example.chatapp.data.remote.arrayOf(r["conversations"]).size
                    CheckResult("查会话列表", CheckResult.State.Passed, "共 $n 个会话")
                } catch (e: Exception) {
                    CheckResult("查会话列表", CheckResult.State.Failed, e.message ?: "")
                }
            }

            // ---- 6. 建群 ----
            step(6) {
                try {
                    // 建群需要至少一个其他成员？不需要——可以建一个只有自己的群
                    val r = api.createConversation("group", "安卓测试群", emptyList())
                    conversationId = r["conversation"]?.let { com.example.chatapp.data.remote.objOf(it) }?.str("id")
                    CheckResult("建一个群", CheckResult.State.Passed, "id=$conversationId")
                } catch (e: Exception) {
                    CheckResult("建一个群", CheckResult.State.Failed, e.message ?: "")
                }
            }

            // ---- 7. 发消息 ----
            step(7) {
                val cid = conversationId
                if (cid == null) {
                    CheckResult("在群里发文本消息", CheckResult.State.Skipped, "上一步没建成功")
                } else {
                    try {
                        val r = api.sendText(cid, "来自安卓的问候")
                        val m = r["message"]?.let { com.example.chatapp.data.remote.objOf(it) }
                        messageId = m?.str("id")
                        CheckResult("在群里发文本消息", CheckResult.State.Passed,
                            "seq=${m?.int("seq")} id=$messageId")
                    } catch (e: Exception) {
                        CheckResult("在群里发文本消息", CheckResult.State.Failed, e.message ?: "")
                    }
                }
            }

            // ---- 8. 读消息 ----
            step(8) {
                val cid = conversationId
                if (cid == null) {
                    CheckResult("读回消息", CheckResult.State.Skipped, "没有会话")
                } else {
                    try {
                        val r = api.messages(cid)
                        val list = com.example.chatapp.data.remote.arrayOf(r["messages"])
                        val first = list.firstOrNull()
                        if (list.isEmpty()) {
                            CheckResult("读回消息", CheckResult.State.Failed, "一条都没有")
                        } else {
                            CheckResult("读回消息", CheckResult.State.Passed,
                                "${list.size} 条，第一条 seq=${first?.int("seq")} text=${first?.str("text")}")
                        }
                    } catch (e: Exception) {
                        CheckResult("读回消息", CheckResult.State.Failed, e.message ?: "")
                    }
                }
            }

            // ---- 9. 已读 ----
            step(9) {
                val cid = conversationId
                if (cid == null) {
                    CheckResult("标记已读", CheckResult.State.Skipped, "没有会话")
                } else {
                    try {
                        api.markRead(cid, 1)
                        val r = api.readPositions(cid)
                        val reads = com.example.chatapp.data.remote.arrayOf(r["reads"])
                        CheckResult("标记已读", CheckResult.State.Passed,
                            "已读位置 ${reads.firstOrNull()?.int("last_read_seq")}")
                    } catch (e: Exception) {
                        CheckResult("标记已读", CheckResult.State.Failed, e.message ?: "")
                    }
                }
            }

            // ---- 10. 好友 ----
            step(10) {
                try {
                    val r = api.friends()
                    val n = com.example.chatapp.data.remote.arrayOf(r["friends"]).size
                    CheckResult("查好友列表", CheckResult.State.Passed, "$n 个好友")
                } catch (e: Exception) {
                    CheckResult("查好友列表", CheckResult.State.Failed, e.message ?: "")
                }
            }

            // ---- 11. 写偏好 ----
            step(11) {
                try {
                    api.setPreference("style.pf_vars", kotlinx.serialization.json.buildJsonObject {
                        put("--pf-accent", kotlinx.serialization.json.JsonPrimitive("#22c55e"))
                    })
                    CheckResult("写偏好", CheckResult.State.Passed, "style.pf_vars 已写入")
                } catch (e: Exception) {
                    CheckResult("写偏好", CheckResult.State.Failed, e.message ?: "")
                }
            }

            // ---- 12. 读偏好 ----
            step(12) {
                try {
                    val r = api.preference("style.pf_vars")
                    val has = r.toString().contains("--pf-accent")
                    CheckResult(
                        "读回偏好",
                        if (has) CheckResult.State.Passed else CheckResult.State.Failed,
                        if (has) "读到 --pf-accent" else "没读到写入的值：$r",
                    )
                } catch (e: Exception) {
                    CheckResult("读回偏好", CheckResult.State.Failed, e.message ?: "")
                }
            }

            // ---- 13. WebSocket ----
            step(13) {
                val t = token
                if (t.isNullOrEmpty()) {
                    CheckResult("WebSocket 连接与认证", CheckResult.State.Skipped, "没有 token")
                } else {
                    val socket = com.example.chatapp.data.remote.ChatSocket(
                        session = session,
                        scope = viewModelScope,
                        onStatus = { status ->
                            when (status) {
                                SocketStatus.Online -> updateResult(13,
                                    CheckResult("WebSocket 连接与认证", CheckResult.State.Passed,
                                        "收到 ready"))
                                SocketStatus.AuthFailed -> updateResult(13,
                                    CheckResult("WebSocket 连接与认证", CheckResult.State.Failed,
                                        "认证失败"))
                                else -> Unit
                            }
                        },
                        onEvent = { },
                    )
                    socket.connect()
                    // 给它 6 秒连上；超时算失败
                    delay(6000)
                    val current = _state.value.results[13]
                    socket.disconnect()
                    if (current.state == CheckResult.State.Running) {
                        CheckResult("WebSocket 连接与认证", CheckResult.State.Failed,
                            "6 秒内没收到 ready")
                    } else {
                        current
                    }
                }
            }

            _state.update { it.copy(finished = true) }
        }
    }

    /** 把第 index 步标记为「运行中」，跑完写入结果。 */
    private suspend fun step(index: Int, action: suspend () -> CheckResult) {
        updateResult(index, CheckResult(
            _state.value.results[index].name,
            CheckResult.State.Running,
        ))
        val result = try {
            action()
        } catch (e: Exception) {
            CheckResult(_state.value.results[index].name, CheckResult.State.Failed,
                e.message ?: "未知异常")
        }
        updateResult(index, result)
        // 让界面有机会刷新，不然一连串结果会同时出现
        delay(120)
    }

    private fun updateResult(index: Int, result: CheckResult) {
        _state.update { current ->
            val list = current.results.toMutableList()
            if (index in list.indices) list[index] = result
            current.copy(results = list)
        }
    }
}
