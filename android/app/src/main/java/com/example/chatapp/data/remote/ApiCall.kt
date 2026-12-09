package com.example.chatapp.data.remote

import kotlinx.coroutines.CancellationException

/**
 * 跑一次 API 调用，把三类失败统一成「一条给人看的文案 + 要不要重新登录」。
 *
 * ## 为什么要有这个函数
 *
 * 全 App 之前有 21 组手写的三连 catch：
 *
 * ```kotlin
 * } catch (e: NetworkException) {
 *     ... "连不上服务器：${e.message}"
 * } catch (e: ApiException) {
 *     if (e.isAuthError) onAuthFailed() else ...
 * } catch (e: Exception) {
 *     ... e.message ?: "未知错误"
 * }
 * ```
 *
 * 问题不是多写了多少行，而是每组里都藏着一句
 * `if (e.isAuthError) onAuthFailed()`——**漏抄一处，那个页面在 token 过期
 * 之后就一直停在一句「请求失败（401）」，不会跳回登录页**。而且
 * 「连不上服务器」这句文案重复了 13 次，改一次措辞要改 13 个地方。
 *
 * ## 用法
 *
 * ```kotlin
 * viewModelScope.launch {
 *     _state.update { it.copy(loading = true, error = null) }
 *     val response = runApi(
 *         onError = { msg -> _state.update { it.copy(loading = false, error = msg) } },
 *         onAuthFailed = onAuthFailed,
 *     ) { api.preferences() } ?: return@launch
 *
 *     // 到这里说明拿到了响应，成功分支写在下面
 *     _state.update { it.copy(loading = false, preferences = parse(response)) }
 * }
 * ```
 *
 * ## 为什么 `block` 只包 API 调用，不包解析
 *
 * 解析出错说明代码有 bug（响应形状和预期不符），不该被当成「网络错误」
 * 提示给用户，也不该被静默吞掉。所以调用方把解析放在 `runApi` 之外，
 * 让它按普通异常冒出来。
 *
 * @return 成功时返回结果；失败时返回 null，并且已经调用过对应回调。
 */
suspend fun <T> runApi(
    onError: (String) -> Unit,
    onAuthFailed: () -> Unit,
    block: suspend () -> T,
): T? = try {
    block()
} catch (e: NetworkException) {
    onError("连不上服务器：${e.message}")
    null
} catch (e: ApiException) {
    if (e.isAuthError) onAuthFailed() else onError(e.displayMessage())
    null
} catch (e: CancellationException) {
    // 协程被取消（页面销毁、viewModelScope 清掉）不是错误，必须原样抛出，
    // 否则会被当成「未知错误」显示出来，而且取消语义丢了。
    throw e
} catch (e: Exception) {
    onError(e.message ?: "未知错误")
    null
}
