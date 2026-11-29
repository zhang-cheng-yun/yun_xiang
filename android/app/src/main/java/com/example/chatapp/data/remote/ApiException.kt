package com.example.chatapp.data.remote

/**
 * 一次请求失败。
 *
 * 服务端的错误响应统一是 `{"code": "...", "message": "...", "details": {...}}`。
 * 这里把三样都保留：
 *
 * - `code` 是稳定的机器可读标识（比如 `auth.token_expired`），代码里按它判断
 * - `message` 是给人读的中文说明，直接显示给用户
 * - `details` 里可能有 `hint` 字段，是补充提示
 *
 * 为什么不用异常的子类区分错误类型：
 * 平台有 56 个错误码，写 56 个异常类没有意义。业务代码要区分的是
 * 「token 失效了要重新登录」和「其他错误」，这两类的判断都是看 `code`
 * 前缀，一个字段就够了。
 */
class ApiException(
    val code: String?,
    override val message: String,
    val status: Int = 0,
    val details: Map<String, String> = emptyMap(),
) : Exception(message) {

    /** 是不是 token 相关的错误（失效/过期/缺失）。这类要跳回登录页。 */
    val isAuthError: Boolean
        get() = code != null && code.startsWith("auth.token")

    /** 服务端给的补充提示。没有就是 null。 */
    val hint: String?
        get() = details["hint"]

    /** 给用户看的完整文案：有 hint 就拼在后面。 */
    fun displayMessage(): String = if (hint != null) "$message（$hint）" else message
}

/**
 * 网络层失败（连不上、超时、DNS 失败）。
 *
 * 和服务端返回的业务错误分开：前者是「环境问题」，后者是「你请求得不对」。
 * 界面上提示的措辞也不同。
 */
class NetworkException(
    override val message: String,
    cause: Throwable? = null,
) : Exception(message, cause)
