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
        get() = isAuthFailureCode(code)

    /** 服务端给的补充提示。没有就是 null。 */
    val hint: String?
        get() = details["hint"]

    /** 给用户看的完整文案：有 hint 就拼在后面。 */
    fun displayMessage(): String = if (hint != null) "$message（$hint）" else message
}

/**
 * 「登录态失效」判定。HTTP 和 WebSocket **共用这一份**。
 *
 * 之前两边各写各的：HTTP 只认 `auth.token*`，WebSocket 认 `auth.*`。
 * 服务端只要新增一个 `auth.session_expired` 之类的码，就会出现
 * 「HTTP 请求跳回登录页、WebSocket 掉线却不跳」这种只在某条通道复现的差异。
 *
 * 认的码只有三个令牌相关的（缺失/无效/过期），外加 `auth.agent_cannot_login`
 * （拿 agent token 当人类账号用）。
 *
 * 不认 `auth.credentials_invalid`（密码错）——那是登录页自己的错误，
 * 不该触发「已登录但掉线」的逻辑。
 */
internal fun isAuthFailureCode(code: String?): Boolean =
    code != null && (code.startsWith("auth.token") || code == "auth.agent_cannot_login")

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
