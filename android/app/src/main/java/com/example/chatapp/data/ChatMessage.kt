package com.example.chatapp.data

/**
 * 一条聊天消息的模型。
 *
 * 现在数据来自 ViewModel 里的假数据。
 * 将来接后端时，这个类会被扩展成和后端 JSON 字段对应的形式，
 * 由网络层（Retrofit / kotlinx.serialization）反序列化得到。
 *
 * 字段说明：
 *  - id         消息唯一 ID，用于列表 diff 和去重（WebSocket 可能重复推送同一条）
 *  - senderName 发送者显示名
 *  - content    消息正文
 *  - timestamp  毫秒时间戳，用于排序和显示时间
 *  - isMine     是否是自己发的，决定气泡靠左还是靠右
 */
data class ChatMessage(
    val id: String,
    val senderName: String,
    val content: String,
    val timestamp: Long,
    val isMine: Boolean
)
