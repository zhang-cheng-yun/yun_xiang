package com.example.chatapp.ui.common

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable

/**
 * 二次确认对话框。
 *
 * ## 为什么要有这个组件
 *
 * 全 App 之前有 18 个手写的 `AlertDialog`，但形状只有两种：
 *
 * - 确认类（有「取消 + 确认」，确认按钮在危险操作时标红）
 * - 提示类（只有一个「知道了」，见 [MessageDialog]）
 *
 * 18 份手写的代价不是多写了多少行，而是**改样式要改 18 处**：比如想给危险
 * 操作的确认按钮加一个「强调边框」，或者想统一把按钮文案从「确定」改成「确认」，
 * 手写版本就会漏掉几个页面。
 *
 * ## 用法
 *
 * ```kotlin
 * pendingKick?.let { member ->
 *     ConfirmDialog(
 *         title = "移出「${member.user.displayName}」？",
 *         body = "对方会从群成员列表里消失，但历史消息保留。",
 *         confirmText = "移出",
 *         danger = true,
 *         onConfirm = { vm.kick(member.user.id); pendingKick = null },
 *         onDismiss = { pendingKick = null },
 *     )
 * }
 * ```
 *
 * @param danger 确认按钮是否标红。用于删除、踢人、解散这类不可撤销的操作；
 *   把群主转让出去、撤销管理员这类可以再改回来的操作不用标红。
 */
@Composable
fun ConfirmDialog(
    title: String,
    body: String,
    confirmText: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    danger: Boolean = false,
    dismissText: String = "取消",
) {
    ConfirmDialog(
        title = title,
        body = { Text(body) },
        confirmText = confirmText,
        onConfirm = onConfirm,
        onDismiss = onDismiss,
        danger = danger,
        dismissText = dismissText,
    )
}

/**
 * 同上，但正文可以是一段自定义内容（多行、带颜色、带小字说明）。
 *
 * 比如「转让群主」要把后果逐条列出来，「解散群」要区分正文和脚注——这些用
 * 一个 String 表达不了，又不能因此再手写一遍 AlertDialog。
 */
@Composable
fun ConfirmDialog(
    title: String,
    body: @Composable () -> Unit,
    confirmText: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    danger: Boolean = false,
    dismissText: String = "取消",
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = body,
        confirmButton = {
            TextButton(onClick = onConfirm) {
                Text(
                    confirmText,
                    color = if (danger) {
                        MaterialTheme.colorScheme.error
                    } else {
                        MaterialTheme.colorScheme.primary
                    },
                )
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text(dismissText) }
        },
    )
}

/**
 * 单条提示对话框（只有「知道了」）。
 *
 * 用于「操作失败」「这个功能怎么用」这类不需要选择、只需要确认已读的通知。
 */
@Composable
fun MessageDialog(
    title: String,
    text: String,
    onDismiss: () -> Unit,
    confirmText: String = "知道了",
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(text) },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text(confirmText) }
        },
    )
}
