package com.example.chatapp.ui.conversations

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.example.chatapp.data.model.ConversationSummary
import com.example.chatapp.data.model.User
import com.example.chatapp.ui.common.UserAvatar

/**
 * 会话列表。
 *
 * ## 显示什么
 *
 * 每一项显示：标题（群名 / 对方名字）、最后一条消息、未读数。
 * 这些**全是服务端算好的**（`display_title` / `last_message` / `unread_count`），
 * 客户端不自己拼。
 *
 * ## 已解散的群
 *
 * 群被解散后，行上会显示一个「已解散」标签并整体变淡。点进去仍然能看
 * 历史消息，但发不出话（服务端返回 `conv.dissolved`）。
 *
 * ## 左滑删除
 *
 * 左滑露出「删除」按钮，点了弹确认框。两种删除的语义不同：
 *
 * - **普通会话** → 删除聊天记录。会话从列表消失，对方再发消息时会回来。
 * - **已解散的群** → 删除会话。永久移除，不会回来。
 *
 * 为什么已解散的群用另一种删除：它不会有新消息（服务端拒绝发送），
 * 所以「有新消息就回来」的机制对它没有意义，留着只会越堆越多。
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ConversationListScreen(
    vm: ConversationListViewModel,
    me: User,
    onLogout: () -> Unit,
    onOpenConversation: (ConversationSummary) -> Unit,
    /** 点右上角「+」创建群聊。 */
    onCreateGroup: () -> Unit = {},
) {
    val state by vm.state.collectAsStateWithLifecycle()

    LaunchedEffect(Unit) {
        vm.load()
    }

    // 待确认删除的会话。null 表示没有弹窗。
    var pendingDelete by remember { mutableStateOf<ConversationSummary?>(null) }
    // 操作失败时的提示
    var deleteError by remember { mutableStateOf<String?>(null) }

    val currentOnError by rememberUpdatedState<(String) -> Unit> { msg -> deleteError = msg }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Column {
                        Text("会话", style = MaterialTheme.typography.titleLarge)
                        Text(
                            text = me.label,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                },
                actions = {
                    IconButton(onClick = { vm.refresh() }) {
                        Icon(Icons.Default.Refresh, contentDescription = "刷新")
                    }
                    IconButton(onClick = onCreateGroup) {
                        Icon(Icons.Default.Add, contentDescription = "创建群聊")
                    }
                    TextButton(onClick = onLogout) {
                        Text("退出")
                    }
                },
            )
        }
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            when {
                state.initialLoading -> {
                    CircularProgressIndicator(Modifier.align(Alignment.Center))
                }

                state.error != null && state.conversations.isEmpty() -> {
                    Column(
                        modifier = Modifier.align(Alignment.Center).padding(24.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            text = state.error!!,
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        Spacer(Modifier.height(12.dp))
                        TextButton(onClick = { vm.refresh(initial = true) }) {
                            Text("重试")
                        }
                    }
                }

                state.conversations.isEmpty() -> {
                    Column(
                        modifier = Modifier.align(Alignment.Center).padding(24.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            "还没有任何会话",
                            style = MaterialTheme.typography.bodyLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "点右上角「+」建一个群，或者让朋友拉你进群",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }

                else -> {
                    LazyColumn(modifier = Modifier.fillMaxSize()) {
                        items(state.conversations, key = { it.id }) { conversation ->
                            SwipeableConversationRow(
                                conversation = conversation,
                                onClick = { onOpenConversation(conversation) },
                                onRequestDelete = { pendingDelete = conversation },
                            )
                            HorizontalDivider(
                                modifier = Modifier.padding(start = 72.dp),
                                thickness = 0.5.dp,
                            )
                        }
                    }
                }
            }
        }
    }

    // ---------- 删除确认 ----------
    pendingDelete?.let { target ->
        val isDissolvedGroup = target.dissolved
        AlertDialog(
            onDismissRequest = { pendingDelete = null },
            title = {
                Text(if (isDissolvedGroup) "删除这个群？" else "删除聊天记录？")
            },
            text = {
                Column {
                    if (isDissolvedGroup) {
                        Text("「${target.displayTitle}」已经解散，删了就不会再出现了。")
                    } else {
                        Text("「${target.displayTitle}」的聊天记录会从你的列表里消失。")
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "对方那边不受影响。如果有人再发消息，会话会重新出现，" +
                                "但之前的记录仍然看不到。",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    val id = target.id
                    pendingDelete = null
                    if (isDissolvedGroup) {
                        vm.deleteConversation(id, currentOnError)
                    } else {
                        vm.deleteMessages(id, currentOnError)
                    }
                }) {
                    Text("删除", color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = {
                TextButton(onClick = { pendingDelete = null }) { Text("取消") }
            },
        )
    }

    deleteError?.let { msg ->
        AlertDialog(
            onDismissRequest = { deleteError = null },
            title = { Text("删除失败") },
            text = { Text(msg) },
            confirmButton = {
                TextButton(onClick = { deleteError = null }) { Text("好") }
            },
        )
    }
}

/**
 * 可以左滑删除的会话行。
 *
 * ## 为什么 `confirmValueChange` 返回 false
 *
 * `SwipeToDismissBox` 的默认行为是「滑到位就把内容移除」。我们需要的
 * 是「滑出来露出删除按钮，点了再弹确认框」——所以这里直接返回 `false`
 * 阻止移除，只把「用户想删」这个意图传出去。
 *
 * ## 为什么还要手动 reset
 *
 * `confirmValueChange` 返回 `false` 只是**拒绝这次状态变更**，但那一行
 * 会停在滑开的位置不回弹。后果是所有滑过的行都保持打开、右侧露出红色
 * 背景，而且后续滑动会落到错误的行上。
 *
 * 所以滑动触发后用一个 `LaunchedEffect` 把状态复位。
 */
/**
 * 可以左滑删除的会话行。
 *
 * ## 为什么不用 Material3 的 SwipeToDismissBox
 *
 * 试过两种写法，都不行：
 *
 * 1. `confirmValueChange` 返回 `false` —— 只拒绝「移除」这个动作，行会
 *    停在滑开的位置不回弹。所有滑过的行都保持打开。
 * 2. 加 `LaunchedEffect` / `snapTo(Settled)` 手动复位 —— 状态是
 *    `rememberSaveable` 保存的，进程重建后它先把旧状态恢复回来，
 *    `LaunchedEffect` 的执行时机压不住它。杀进程重启 App 后一打开列表
 *    还是所有行都露着红色背景。
 *
 * 所以这里自己用 `offset` + 手势实现。状态放在普通 `remember` 里，
 * 不会被持久化，行为是确定的。
 *
 * ## 交互
 *
 * - 向右拖动超过 60dp → 松手后停在「删除」按钮露出 88dp 的位置
 * - 不足 60dp → 弹回原位
 * - 停在露出状态时点任意位置 → 弹确认框
 */
@Composable
private fun SwipeableConversationRow(
    conversation: ConversationSummary,
    onClick: () -> Unit,
    onRequestDelete: () -> Unit,
) {
    // 拖动偏移量（负数表示往左推）。0 = 闭合。
    var offsetX by remember(conversation.id) { mutableFloatStateOf(0f) }
    val density = LocalDensity.current
    val revealPx = with(density) { REVEAL_WIDTH.toPx() }
    val thresholdPx = with(density) { 60.dp.toPx() }

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .pointerInput(conversation.id) {
                detectHorizontalDragGestures(
                    onDragEnd = {
                        // 拖过阈值就停在露出状态，否则弹回
                        offsetX = if (offsetX < -thresholdPx) -revealPx else 0f
                    },
                    onHorizontalDrag = { _, dragAmount ->
                        // 只允许往左（负方向），最多推到 revealPx
                        offsetX = (offsetX + dragAmount).coerceIn(-revealPx, 0f)
                    },
                )
            },
    ) {
        // 底层：删除按钮。内容盖在上面，往左推才露出来。
        Box(
            modifier = Modifier
                .matchParentSize()
                .background(MaterialTheme.colorScheme.errorContainer)
                .padding(end = 24.dp),
            contentAlignment = Alignment.CenterEnd,
        ) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text(
                    text = if (conversation.dissolved) "删除群" else "删除记录",
                    color = MaterialTheme.colorScheme.onErrorContainer,
                    style = MaterialTheme.typography.labelLarge,
                )
            }
        }

        // 上层：会话行，靠 offset 移动
        Box(
            modifier = Modifier
                .offset { IntOffset(offsetX.roundToInt(), 0) }
                .background(MaterialTheme.colorScheme.surface)
                .clickable {
                    if (offsetX != 0f) {
                        // 已经滑开：这次点击当作「确认删除」
                        onRequestDelete()
                        offsetX = 0f
                    } else {
                        onClick()
                    }
                },
        ) {
            ConversationRow(conversation = conversation)
        }
    }

    // 点外面（比如切到别的行）时自动收起
    LaunchedEffect(conversation.id) {
        // 列表数据变化时不强制收起，只在初次进入时确保是闭合的
        if (offsetX != 0f) offsetX = 0f
    }
}

/** 滑开后露出的宽度。 */
private val REVEAL_WIDTH = 88.dp

/**
 * 会话行。
 *
 * **不带 `clickable`**——点击由外层的 [SwipeableConversationRow] 统一处理。
 * 这里再挂一个 `clickable` 会把点击事件吃掉，导致「滑开状态下点一下应该
 * 弹确认框」失效。
 */
@Composable
private fun ConversationRow(conversation: ConversationSummary) {
    // 已解散的群整体变淡：视觉上一眼能看出「这个不能用了」
    val rowAlpha = if (conversation.dissolved) 0.55f else 1f

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 12.dp)
            .alpha(rowAlpha),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // 头像：群聊用图标，私聊优先用对方设置的头像，没设置就显示首字
        UserAvatar(
            user = conversation.peer,
            isGroup = conversation.isGroup,
            size = 44.dp,
        )

        Spacer(Modifier.width(14.dp))

        Column(modifier = Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = conversation.displayTitle,
                    style = MaterialTheme.typography.bodyLarge,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )

                if (conversation.dissolved) {
                    Spacer(Modifier.width(6.dp))
                    DissolvedTag()
                }

                if (conversation.unreadCount > 0 && !conversation.dissolved) {
                    Spacer(Modifier.width(8.dp))
                    UnreadBadge(conversation.unreadCount)
                }
            }

            Spacer(Modifier.height(3.dp))

            Text(
                text = if (conversation.dissolved) {
                    // 解散后最后一条消息没什么意义了，直接说清楚状态
                    "群已解散，点击查看历史"
                } else {
                    conversation.lastMessageText ?: "还没有消息"
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** 「已解散」小标签。 */
@Composable
private fun DissolvedTag() {
    Box(
        modifier = Modifier
            .background(
                color = MaterialTheme.colorScheme.surfaceVariant,
                shape = RoundedCornerShape(4.dp),
            )
            .padding(horizontal = 6.dp, vertical = 2.dp),
    ) {
        Text(
            text = "已解散",
            fontSize = 10.sp,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun UnreadBadge(count: Int) {
    Box(
        modifier = Modifier
            .size(20.dp)
            .background(MaterialTheme.colorScheme.error, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = if (count > 99) "99+" else count.toString(),
            color = MaterialTheme.colorScheme.onError,
            fontSize = 11.sp,
            fontWeight = FontWeight.Medium,
        )
    }
}
