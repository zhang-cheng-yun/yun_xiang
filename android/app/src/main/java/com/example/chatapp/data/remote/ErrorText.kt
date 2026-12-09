package com.example.chatapp.data.remote

/**
 * 错误码 → 给用户看的中文。**全 App 只有这一份。**
 *
 * ## 为什么需要这层翻译
 *
 * 服务端的 `message` 字段已经是中文（比如「群人数已达上限」），但它写的是
 * **平台视角**的话。同一个错误码在不同页面，用户需要的信息不一样：
 *
 * - 在「建群」页，`conv.group_full` 要提醒「你选中的人太多了，去掉几个」
 * - 在「群详情」页，要提醒「这个群满了，进不去了」
 *
 * 所以这里给的是**面向用户的一句话**，不是服务端原文。没有定制文案的码
 * 直接回落到服务端的 `message`（它本身也是中文，够用）。
 *
 * ## 之前是什么样
 *
 * 三个 ViewModel 各自写了一份 `when (code)`：AgentsViewModel 的
 * `ApiException.friendly()`、GroupDetailViewModel 的 `friendlyAction()`、
 * CreateGroupViewModel 的 `friendly()`。其中 `conv.group_full` 那一句在两处
 * **逐字重复**，`user.not_found` 也在两处各写了一遍、措辞还不一样。
 *
 * 合成一份之后，新增错误码只需要在 [friendly] 里加一行；漏加也只是回落到
 * 服务端原文，不会再出现「同一个错误在两个页面两句话」。
 */
fun ApiException.friendly(): String = when (code) {
    // ---- 账号 ----
    "auth.handle_taken" -> "这个用户名已经被占用了，换一个"
    "auth.invalid_password" -> "重置密码不符合要求（8 位以上）"
    "auth.invalid_handle" -> "用户名格式不对：3-32 个字符，只能用字母、数字、下划线、连字符"
    "user.not_found" -> "找不到这个用户（可能已被删除）"
    "user.handle_needs_at" -> "用户名要以 @ 开头"

    // ---- agent ----
    "agent.quota_exceeded" -> "你的 agent 数量已达上限。删除一个不用的再试"
    "agent.not_owner" -> "你不是这个 agent 的创建者，不能操作它"
    "agent.not_an_agent" -> "目标不是 agent 账号"
    "agent.agent_cannot_create_agent" -> "agent 不能再创建 agent"
    "conv.agent_not_yours" -> "这个 agent 不是你的，只有它的创建者能邀请它"

    // ---- 群 ----
    "conv.group_too_small" -> "群至少要有 3 个人（你加上 2 个好友）"
    "conv.group_full" -> "群人数已达上限（50 人）"
    "conv.invalid_group" -> "群名不合要求：不能为空，最长 50 个字符"
    "conv.agent_cannot_own" -> "agent 不能当群主"
    "conv.cannot_rename" -> "只有群主和管理员能改群名"
    "conv.cannot_kick" -> "你不能移出这个人（可能是群主，或者你的权限不够）"
    "conv.cannot_invite" -> "你不能拉人进这个群"
    "conv.cannot_dissolve" -> "只有群主能解散"
    "conv.not_owner" -> "只有群主能做这个操作"
    "conv.not_admin" -> "需要管理员权限"
    "conv.not_member" -> "你不在这个会话里"
    "conv.owner_must_transfer" -> "群主退群前必须先把群主转给别人"
    "conv.dissolved" -> "这个群已经被解散了"

    // ---- 好友 ----
    "friend.already_friends" -> "你们已经是好友了"
    "friend.request_exists" -> "已经发过申请了，等对方处理"
    "friend.cannot_self" -> "不能加自己为好友"
    "friend.required" -> "你们还不是好友，先发申请"

    // ---- 文件 ----
    "file.unsupported_image" -> "这个文件不是支持的图片格式"
    "file.too_large" -> "图片太大了（上限 50 MB）"

    // ---- 偏好 ----
    "pref.grant_target_not_agent" -> "只能授权给 agent，不能授权给人的账号"

    else -> displayMessage()
}
