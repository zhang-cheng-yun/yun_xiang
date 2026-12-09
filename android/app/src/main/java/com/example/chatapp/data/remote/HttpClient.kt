package com.example.chatapp.data.remote

import android.util.Log
import com.example.chatapp.data.BaseUrl
import com.example.chatapp.data.SessionStore
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import java.io.IOException
import java.util.concurrent.TimeUnit

/**
 * JSON 解析器。
 *
 * `ignoreUnknownKeys = true` 很重要：服务端加字段时客户端不该崩。
 * `explicitNulls = false` 让 null 字段不出现在序列化结果里，和 JS 的
 * `JSON.stringify` 行为一致（`{"title": null}` 和省略 `title` 在服务端
 * 是等价的，但少发一个字段更省）。
 */
val AppJson: Json = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
    isLenient = true
}

private const val TAG = "ChatHttp"
private val JSON_MEDIA = "application/json; charset=utf-8".toMediaType()

/**
 * HTTP 客户端。
 *
 * 所有请求都走这里，保证三件事一致：
 * 1. 自动带 `Authorization` 头
 * 2. 统一解析错误响应成 [ApiException]
 * 3. 统一把网络异常包成 [NetworkException]
 *
 * ## 和 JS 版 `api.js` 的对应关系
 *
 * JS 的 `request(method, path, body)` 对应这里的 [request]。
 * `describeError` 对应 [parseError]。
 * `getToken` / `setSession` / `clearSession` 对应 [SessionStore]。
 */
class HttpClient(private val session: SessionStore) {

    private val client: OkHttpClient = OkHttpClient.Builder()
        // 连不上时的超时。10 秒对局域网够用；太短会在模拟器冷启动时误报。
        .connectTimeout(10, TimeUnit.SECONDS)
        // 读超时。图片上传可能慢，给 60 秒。
        .readTimeout(60, TimeUnit.SECONDS)
        .writeTimeout(60, TimeUnit.SECONDS)
        // 失败自动重试一次（比如模拟器刚启动网络还没好）
        .retryOnConnectionFailure(true)
        .build()

    /**
     * 发一次请求。
     *
     * @param method GET / POST / PUT / DELETE
     * @param path   以 `/` 开头的路径，比如 `/api/me`
     * @param body   JSON 请求体。GET 和 DELETE 通常传 null
     * @return 解析后的 JSON 对象
     * @throws ApiException 服务端返回 4xx/5xx
     * @throws NetworkException 连不上、超时
     */
    suspend fun request(
        method: String,
        path: String,
        body: JsonObject? = null,
    ): JsonObject = withContext(Dispatchers.IO) {
        val url = BaseUrl.http + path
        val token = session.token()

        val requestBody: RequestBody? = when {
            body != null -> body.toString().toRequestBody(JSON_MEDIA)
            // POST/DELETE 即使没有 body，也要给一个空 body：
            // OkHttp 的 POST 必须带 body，null 会抛异常。
            method == "POST" || method == "PUT" || method == "DELETE" ->
                "{}".toRequestBody(JSON_MEDIA)
            else -> null
        }

        val builder = Request.Builder().url(url).method(method, requestBody)
        if (!token.isNullOrEmpty()) {
            builder.header("Authorization", "Bearer $token")
        }

        Log.d(TAG, "$method $url")

        val response: Response = try {
            client.newCall(builder.build()).execute()
        } catch (e: IOException) {
            throw NetworkException("连不上服务器（${BaseUrl.http}）", e)
        }

        response.use { parse(it, method, url) }
    }

    /**
     * 对一个**完整的** URL 发 GET 请求，不带 token。
     *
     * ## 为什么需要它
     *
     * 「服务器设置」界面要在**保存之前**测试地址能不能连。这时候
     * [BaseUrl] 里还是旧地址（或者空的），用 [request] 会打到错误的
     * 服务器上。
     *
     * 所以这个方法直接接收完整 URL，不经过 [BaseUrl]。
     *
     * 不带 token 是因为 `/health` 是公开接口，而且这时候用户可能
     * 还没登录。
     *
     * @param url 完整 URL，比如 `http://127.0.0.1:8001/health`
     */
    suspend fun getAbsolute(url: String): JsonObject = withContext(Dispatchers.IO) {
        Log.d(TAG, "GET $url (探测)")

        val request = Request.Builder().url(url).get().build()

        val response: Response = try {
            client.newCall(request).execute()
        } catch (e: IOException) {
            throw NetworkException("连不上 $url", e)
        }

        response.use { parse(it, "GET", url) }
    }

    /**
     * 上传原始字节。
     *
     * 和普通请求的区别：请求体就是文件内容，不是 JSON。
     * `X-Filename` 要 percent-encode——HTTP 头只能放 ASCII，
     * 中文文件名直接塞进去会被 OkHttp 拒绝。
     */
    suspend fun upload(
        path: String,
        bytes: ByteArray,
        contentType: String,
        filename: String,
    ): JsonObject = withContext(Dispatchers.IO) {
        val url = BaseUrl.http + path
        val token = session.token()

        val mediaType = (contentType.ifEmpty { "application/octet-stream" }).toMediaType()
        val body = bytes.toRequestBody(mediaType)

        val builder = Request.Builder()
            .url(url)
            .post(body)
            .header("Content-Type", contentType)
            .header("X-Filename", java.net.URLEncoder.encode(filename, "UTF-8"))

        if (!token.isNullOrEmpty()) {
            builder.header("Authorization", "Bearer $token")
        }

        Log.d(TAG, "POST $url (${bytes.size} 字节, $filename)")

        val response: Response = try {
            client.newCall(builder.build()).execute()
        } catch (e: IOException) {
            throw NetworkException("上传失败：连不上服务器", e)
        }

        response.use { parse(it, "POST", url) }
    }

    /** 下载原始字节（取图片用）。不需要登录。 */
    suspend fun download(url: String): ByteArray = withContext(Dispatchers.IO) {
        val response = try {
            client.newCall(Request.Builder().url(url).get().build()).execute()
        } catch (e: IOException) {
            throw NetworkException("下载失败：连不上服务器", e)
        }

        response.use {
            if (!it.isSuccessful) {
                throw ApiException(
                    code = "file.not_found",
                    message = "文件不存在（${it.code}）",
                    status = it.code,
                )
            }
            it.body?.bytes() ?: throw NetworkException("下载失败：响应为空")
        }
    }

    /**
     * 解析响应。
     *
     * 三种情况：
     * - 2xx 且是 JSON → 返回对象
     * - 4xx/5xx → 抛 [ApiException]，带上 code/message/details
     * - 不是 JSON（比如代理返回的 HTML 错误页）→ 抛 [ApiException]，code 是 `http.bad_response`
     */
    private fun parse(response: Response, method: String, url: String): JsonObject {
        val text = response.body?.string().orEmpty()

        if (!response.isSuccessful) {
            Log.w(TAG, "$method $url → ${response.code} $text")
            throw parseError(text, response.code)
        }

        if (text.isBlank()) return buildJsonObject { }

        return try {
            AppJson.parseToJsonElement(text).jsonObject
        } catch (e: Exception) {
            // 响应不是 JSON 对象。可能是数组，也可能是纯文本。
            Log.w(TAG, "$method $url → 解析失败: ${text.take(200)}")
            throw ApiException(
                code = "http.bad_response",
                message = "服务器返回了无法解析的内容",
                status = response.code,
            )
        }
    }

    /**
     * 把错误响应转成 [ApiException]。
     *
     * 平台的格式是 `{code, message, details}`。`details` 里可能有 `hint`。
     */
    private fun parseError(text: String, status: Int): ApiException {
        if (text.isBlank()) {
            return ApiException(null, "服务器没有返回内容（$status）", status)
        }

        return try {
            val root = AppJson.parseToJsonElement(text).jsonObject
            val code = root["code"]?.jsonPrimitive?.contentOrNull
            val message = root["message"]?.jsonPrimitive?.contentOrNull
                ?: "请求失败（$status）"

            // details 是对象，值可能是字符串或数字。只取字符串值。
            val details: Map<String, String> = root["details"]?.let { element ->
                runCatching {
                    element.jsonObject.mapNotNull { (k, v) ->
                        v.jsonPrimitive.contentOrNull?.let { k to it }
                    }.toMap()
                }.getOrNull()
            }.orEmpty()

            ApiException(code, message, status, details)
        } catch (e: Exception) {
            // 不是 JSON。把原始内容放进 message，方便排查。
            ApiException(null, "请求失败（$status）：${text.take(200)}", status)
        }
    }
}

/** `jsonPrimitive.contentOrNull` 的简写：元素不是基本类型时返回 null。 */
private val kotlinx.serialization.json.JsonPrimitive.contentOrNull: String?
    get() = if (this is kotlinx.serialization.json.JsonNull) null else content

/** 构造 JSON 对象的语法糖：`json { "a" to "b" }` 这种写法太啰嗦，用这个。 */
fun jsonBody(block: kotlinx.serialization.json.JsonObjectBuilder.() -> Unit): JsonObject =
    buildJsonObject(block)

// ---------------------------------------------------------------------------
// 读取 JSON 的辅助函数
//
// 这些函数接收「可能为 null 的 JsonElement」，内部做类型检查和转换。
// 好处是 UI 层读字段时不用写 try/catch：类型不对就得到 null，不会抛异常。
// ---------------------------------------------------------------------------

/** 把一个 JsonElement 当对象读。不是对象时返回 null。 */
fun objOf(element: kotlinx.serialization.json.JsonElement?): JsonObject? =
    element?.let { runCatching { it.jsonObject }.getOrNull() }

/** 把一个 JsonElement 当对象数组读。不是数组时返回空列表。 */
fun arrayOf(element: kotlinx.serialization.json.JsonElement?): List<JsonObject> =
    element?.let {
        runCatching {
            (it as kotlinx.serialization.json.JsonArray).mapNotNull { item ->
                runCatching { item.jsonObject }.getOrNull()
            }
        }.getOrNull()
    }.orEmpty()

/** 把一个 JsonElement 当长整数读。不是数字时返回 null。 */
fun longOf(element: kotlinx.serialization.json.JsonElement?): Long? =
    element?.let { runCatching { it.jsonPrimitive.content.toLong() }.getOrNull() }

/** 把一个 JsonElement 当字符串读。是 JSON null 时返回 null。 */
fun stringOf(element: kotlinx.serialization.json.JsonElement?): String? =
    element?.let {
        if (it is kotlinx.serialization.json.JsonNull) null
        else runCatching { it.jsonPrimitive.content }.getOrNull()
    }

/** 读取可空字符串字段。 */
fun JsonObject.str(key: String): String? = stringOf(this[key])

/** 读取可空整数字段。 */
fun JsonObject.int(key: String): Int? =
    this[key]?.let { runCatching { it.jsonPrimitive.content.toInt() }.getOrNull() }

/** 读取可空长整数字段。 */
fun JsonObject.long(key: String): Long? =
    this[key]?.let { runCatching { it.jsonPrimitive.content.toLong() }.getOrNull() }

/** 读取布尔字段，缺失时返回 false。 */
fun JsonObject.bool(key: String): Boolean =
    this[key]?.let { runCatching { it.jsonPrimitive.content.toBoolean() }.getOrNull() } ?: false

/** 读取嵌套对象。 */
fun JsonObject.obj(key: String): JsonObject? =
    this[key]?.let { runCatching { it.jsonObject }.getOrNull() }

/** 读取对象数组。 */
fun JsonObject.array(key: String): List<JsonObject> =
    this[key]?.let { element ->
        runCatching {
            (element as kotlinx.serialization.json.JsonArray).mapNotNull {
                runCatching { it.jsonObject }.getOrNull()
            }
        }.getOrNull()
    }.orEmpty()

/** 让 `put` 能接受 null：null 时不写这个键。 */
fun kotlinx.serialization.json.JsonObjectBuilder.putIfNotNull(key: String, value: String?) {
    if (value != null) put(key, value)
}
