package com.example.chatapp.ui.friends

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.PersonAdd
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.example.chatapp.data.model.Friend
import com.example.chatapp.data.model.FriendRequest
import com.example.chatapp.data.model.User

/**
 * 好友管理。
 *
 * ## 三个页签
 *
 * - **好友**：已经是好友的人。点一下直接开私聊
 * - **收到**：别人发来的申请。可以同意 / 拒绝
 * - **发出**：我发出去的申请。可以撤回
 *
 * ## 加好友
 *
 * 顶部的输入框要填 `@用户名`。带 `@` 是因为用户名和显示名在纯文本里
 * 长得一样，不区分的话用户会把显示名当用户名填，然后得到「找不到用户」。
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FriendsScreen(vm: FriendsViewModel) {
    val state by vm.state.collectAsStateWithLifecycle()
    val snackbar = remember { SnackbarHostState() }

    var tab by remember { mutableStateOf(0) }
    var addInput by remember { mutableStateOf("") }
    var addMessage by remember { mutableStateOf("") }
    var showAddDialog by remember { mutableStateOf(false) }

    // 删除好友的确认
    var removing by remember { mutableStateOf<Friend?>(null) }

    LaunchedEffect(Unit) {
        vm.load()
    }

    // 操作结果提示
    LaunchedEffect(state.toast) {
        state.toast?.let {
            snackbar.showSnackbar(it)
            vm.clearToast()
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("好友") },
                actions = {
                    IconButton(onClick = { showAddDialog = true }) {
                        Icon(Icons.Default.PersonAdd, contentDescription = "加好友")
                    }
                },
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            // 三个页签
            TabRow(selectedTabIndex = tab) {
                Tab(
                    selected = tab == 0,
                    onClick = { tab = 0 },
                    text = { Text("好友 (${state.friends.size})") },
                )
                Tab(
                    selected = tab == 1,
                    onClick = { tab = 1 },
                    text = {
                        val pending = state.incoming.count { it.isPending }
                        Text(if (pending > 0) "收到 ($pending)" else "收到")
                    },
                )
                Tab(
                    selected = tab == 2,
                    onClick = { tab = 2 },
                    text = { Text("发出 (${state.outgoing.size})") },
                )
            }

            Box(modifier = Modifier.fillMaxSize()) {
                when {
                    state.loading -> CircularProgressIndicator(Modifier.align(Alignment.Center))

                    state.error != null -> Column(
                        modifier = Modifier.align(Alignment.Center).padding(24.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            state.error!!,
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        Spacer(Modifier.height(8.dp))
                        TextButton(onClick = vm::load) { Text("重试") }
                    }

                    tab == 0 -> FriendList(
                        friends = state.friends,
                        openingId = state.openingFriendId,
                        onOpen = { vm.openDirectChat(it) },
                        onRemove = { removing = it },
                    )

                    tab == 1 -> RequestList(
                        requests = state.incoming,
                        busyId = state.busyRequestId,
                        emptyText = "没有收到的申请",
                        primaryLabel = "同意",
                        secondaryLabel = "拒绝",
                        onPrimary = { vm.accept(it) },
                        onSecondary = { vm.reject(it) },
                    )

                    else -> RequestList(
                        requests = state.outgoing,
                        busyId = state.busyRequestId,
                        emptyText = "没有发出的申请",
                        primaryLabel = "撤回",
                        secondaryLabel = null,
                        onPrimary = { vm.withdraw(it) },
                        onSecondary = null,
                    )
                }
            }
        }
    }

    // 加好友对话框
    if (showAddDialog) {
        AlertDialog(
            onDismissRequest = { showAddDialog = false },
            title = { Text("加好友") },
            text = {
                Column {
                    OutlinedTextField(
                        value = addInput,
                        onValueChange = { addInput = it },
                        label = { Text("对方的用户名") },
                        placeholder = { Text("@alice") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Spacer(Modifier.height(12.dp))
                    OutlinedTextField(
                        value = addMessage,
                        onValueChange = { addMessage = it },
                        label = { Text("附言（可选）") },
                        placeholder = { Text("我是…") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Spacer(Modifier.height(8.dp))
                    Text(
                        "要带 @，比如 @alice。@ 后面是登录用的用户名，不是显示名。",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        vm.sendRequest(addInput, addMessage.ifBlank { null })
                        addInput = ""
                        addMessage = ""
                        showAddDialog = false
                    },
                ) { Text("发送申请") }
            },
            dismissButton = {
                TextButton(onClick = { showAddDialog = false }) { Text("取消") }
            },
        )
    }

    // 删除确认
    removing?.let { friend ->
        AlertDialog(
            onDismissRequest = { removing = null },
            title = { Text("删除好友") },
            text = { Text("删除后你们不能再新建私聊（已有的私聊和消息还在）。确认删除 ${friend.user.displayName}？") },
            confirmButton = {
                TextButton(
                    onClick = {
                        vm.removeFriend(friend.user.id)
                        removing = null
                    },
                ) { Text("删除") }
            },
            dismissButton = {
                TextButton(onClick = { removing = null }) { Text("取消") }
            },
        )
    }
}

@Composable
private fun FriendList(
    friends: List<Friend>,
    openingId: String?,
    onOpen: (Friend) -> Unit,
    onRemove: (Friend) -> Unit,
) {
    if (friends.isEmpty()) {
        EmptyHint("还没有好友", "点右上角的 + 加一个")
        return
    }

    LazyColumn(modifier = Modifier.fillMaxSize()) {
        items(friends, key = { it.user.id }) { friend ->
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(enabled = openingId == null) { onOpen(friend) }
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Avatar(friend.user)

                Spacer(Modifier.width(14.dp))

                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = friend.user.displayName,
                        style = MaterialTheme.typography.bodyLarge,
                        fontWeight = FontWeight.Medium,
                    )
                    Text(
                        text = "@${friend.user.handle}" +
                            if (friend.user.isAgent) " · AI" else "",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                if (openingId == friend.user.id) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(20.dp),
                        strokeWidth = 2.dp,
                    )
                } else {
                    TextButton(onClick = { onRemove(friend) }) { Text("删除") }
                }
            }
            HorizontalDivider(modifier = Modifier.padding(start = 72.dp), thickness = 0.5.dp)
        }
    }
}

@Composable
private fun RequestList(
    requests: List<FriendRequest>,
    busyId: String?,
    emptyText: String,
    primaryLabel: String,
    secondaryLabel: String?,
    onPrimary: (String) -> Unit,
    onSecondary: ((String) -> Unit)?,
) {
    if (requests.isEmpty()) {
        EmptyHint(emptyText, null)
        return
    }

    LazyColumn(modifier = Modifier.fillMaxSize()) {
        items(requests, key = { it.id }) { request ->
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 12.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    request.other?.let { Avatar(it) }

                    Spacer(Modifier.width(12.dp))

                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = request.other?.displayName ?: "未知用户",
                            style = MaterialTheme.typography.bodyLarge,
                            fontWeight = FontWeight.Medium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = request.other?.let { "@${it.handle}" } ?: "",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }

                    Text(
                        text = request.statusLabel,
                        style = MaterialTheme.typography.bodySmall,
                        color = when (request.status) {
                            "pending" -> MaterialTheme.colorScheme.primary
                            "accepted" -> Color(0xFF2E7D32)
                            "rejected", "withdrawn" -> MaterialTheme.colorScheme.onSurfaceVariant
                            else -> MaterialTheme.colorScheme.onSurfaceVariant
                        },
                    )
                }

                if (!request.message.isNullOrBlank()) {
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = "「${request.message}」",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                // 只有待处理的才能操作
                if (request.isPending) {
                    Spacer(Modifier.height(6.dp))
                    Row(horizontalArrangement = Arrangement.End, modifier = Modifier.fillMaxWidth()) {
                        if (busyId == request.id) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(20.dp),
                                strokeWidth = 2.dp,
                            )
                        } else {
                            if (secondaryLabel != null && onSecondary != null) {
                                TextButton(onClick = { onSecondary(request.id) }) {
                                    Text(secondaryLabel)
                                }
                            }
                            TextButton(onClick = { onPrimary(request.id) }) {
                                Text(primaryLabel)
                            }
                        }
                    }
                }
            }
            HorizontalDivider(thickness = 0.5.dp)
        }
    }
}

@Composable
private fun Avatar(user: User) {
    Box(
        modifier = Modifier
            .size(44.dp)
            .background(
                color = if (user.isAgent) Color(0xFF7C3AED) else Color(0xFF2563EB),
                shape = CircleShape,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = user.displayName.firstOrNull()?.uppercase() ?: "?",
            color = Color.White,
            fontWeight = FontWeight.Bold,
            fontSize = 18.sp,
        )
    }
}

@Composable
private fun EmptyHint(title: String, subtitle: String?) {
    Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                title,
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (subtitle != null) {
                Spacer(Modifier.height(6.dp))
                Text(
                    subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}
