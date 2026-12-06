package com.example.chatapp.ui.group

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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.PersonAdd
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.example.chatapp.data.model.User
import com.example.chatapp.ui.common.UserAvatar

/**
 * 群详情页。
 *
 * ## 布局
 *
 * ```text
 * ┌────────────────────────────────┐
 * │ ← 群详情                        │
 * ├────────────────────────────────┤
 * │ 群名  测试群              [改]  │
 * │ 成员  3 人                      │
 * ├────────────────────────────────┤
 * │ 群成员 (3)                      │
 * │  ◯ 小明    群主                 │
 * │  ◯ 小红    管理员        [⋯]    │
 * │  ◯ 群助手  成员          [⋯]    │
 * │                                │
 * │ [+ 邀请成员]                    │
 * ├────────────────────────────────┤
 * │ [退出群聊]      [解散群聊]       │
 * └────────────────────────────────┘
 * ```
 *
 * ## 按钮按角色显示
 *
 * 群主：能改群名、踢任何人、设/撤管理员、解散、退群
 * 管理员：能改群名、踢普通成员、退群
 * 成员：只能退群
 *
 * 判断逻辑全在 [GroupDetailUiState] 的 `canXxx` 里，这里只读。
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun GroupDetailScreen(
    vm: GroupDetailViewModel,
    onBack: () -> Unit,
    /** 群散了或被退出了，回到会话列表。 */
    onLeaveDone: () -> Unit,
) {
    // 系统返回键 = 返回上一页。
    //
    // MainActivity 是单 Activity，没有 Fragment 回退栈。不接管的话
    // 按返回键会直接退出 App，和微信/QQ 的「返回上一级」习惯不一致。
    // 页面里的 AlertDialog 自带返回键处理（关对话框），所以这里
    // 只在没有对话框时被触发。
    BackHandler { onBack() }

    val state by vm.state.collectAsStateWithLifecycle()

    var showRename by remember { mutableStateOf(false) }
    var showInvite by remember { mutableStateOf(false) }
    var pendingKick by remember { mutableStateOf<GroupMember?>(null) }
    var confirmLeave by remember { mutableStateOf(false) }
    var confirmDissolve by remember { mutableStateOf(false) }
    var actionTarget by remember { mutableStateOf<GroupMember?>(null) }
    /** 待确认转让群主的目标。null 表示没有待确认的转让。 */
    var pendingTransfer by remember { mutableStateOf<GroupMember?>(null) }

    // 退群或解散成功后退出这一页
    LaunchedEffect(state.left, state.dissolved) {
        if (state.left || state.dissolved) {
            // 先把标记清掉再离开。
            //
            // ViewModel 按 key 缓存（groupDetail-<id>），不清的话下次点开同一个
            // 群时，这个 LaunchedEffect 一进组合就满足条件：界面闪一下又被弹回
            // 会话列表，群详情永远打不开。
            vm.acknowledgeExit()
            onLeaveDone()
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("群详情") },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "返回")
                    }
                },
            )
        },
        bottomBar = {
            if (!state.loading && state.error == null) {
                Surface(tonalElevation = 3.dp) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            // navigationBarsPadding 必须加。
                            //
                            // Scaffold 的 contentWindowInsets 只作用于内容区，
                            // 不会给 bottomBar 里的东西加 inset——所以不加这行的话
                            // 「退出群聊 / 解散群聊」会被手机底部的三键导航栏盖住
                            // 下半截，点不到也看不全。
                            //
                            // 顺序：先 navigationBarsPadding 再 padding，
                            // 这样内边距落在安全区之上，按钮不会被挤到导航栏里。
                            .navigationBarsPadding()
                            .padding(16.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Button(
                            onClick = { confirmLeave = true },
                            enabled = !state.busy,
                            colors = ButtonDefaults.buttonColors(
                                containerColor = MaterialTheme.colorScheme.errorContainer,
                                contentColor = MaterialTheme.colorScheme.onErrorContainer,
                            ),
                            modifier = Modifier.weight(1f),
                        ) {
                            Text("退出群聊")
                        }
                        if (state.canDissolve) {
                            Button(
                                onClick = { confirmDissolve = true },
                                enabled = !state.busy,
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = MaterialTheme.colorScheme.error,
                                ),
                                modifier = Modifier.weight(1f),
                            ) {
                                Text("解散群聊")
                            }
                        }
                    }
                }
            }
        },
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            when {
                state.loading -> CircularProgressIndicator(Modifier.align(Alignment.Center))

                state.error != null -> {
                    Column(
                        modifier = Modifier
                            .align(Alignment.Center)
                            .padding(32.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(state.error!!, color = MaterialTheme.colorScheme.error)
                        Spacer(Modifier.height(16.dp))
                        Button(onClick = { vm.load() }) { Text("重试") }
                    }
                }

                else -> {
                    LazyColumn(modifier = Modifier.fillMaxSize()) {
                        // 群名
                        item {
                            SectionCard {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            "群名",
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                        Spacer(Modifier.height(2.dp))
                                        Text(
                                            state.title,
                                            style = MaterialTheme.typography.bodyLarge,
                                            fontWeight = FontWeight.Medium,
                                        )
                                    }
                                    if (state.canRename) {
                                        TextButton(onClick = { showRename = true }) { Text("改") }
                                    }
                                }
                            }
                        }

                        // 成员统计
                        item {
                            SectionCard {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(
                                        "群成员",
                                        style = MaterialTheme.typography.bodyMedium,
                                    )
                                    Spacer(Modifier.weight(1f))
                                    Text(
                                        "${state.activeMembers.size} 人",
                                        style = MaterialTheme.typography.bodyMedium,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                        }

                        // 成员列表
                        items(state.sortedMembers, key = { it.user.id }) { member ->
                            MemberRow(
                                member = member,
                                isMe = member.user.id == state.myId,
                                canManage = state.canManage,
                                canSetRole = state.canSetRole,
                                onClickAction = { actionTarget = member },
                            )
                            HorizontalDivider()
                        }

                        // 邀请按钮
                        item {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable(enabled = !state.busy) {
                                        vm.loadCandidates()
                                        showInvite = true
                                    }
                                    .padding(horizontal = 16.dp, vertical = 14.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Box(
                                    modifier = Modifier
                                        .size(40.dp)
                                        .background(
                                            MaterialTheme.colorScheme.primaryContainer,
                                            CircleShape,
                                        ),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Icon(
                                        Icons.Default.PersonAdd,
                                        contentDescription = null,
                                        tint = MaterialTheme.colorScheme.onPrimaryContainer,
                                        modifier = Modifier.size(22.dp),
                                    )
                                }
                                Spacer(Modifier.width(12.dp))
                                Text(
                                    "邀请成员",
                                    style = MaterialTheme.typography.bodyLarge,
                                    color = MaterialTheme.colorScheme.primary,
                                )
                            }
                        }

                        item { Spacer(Modifier.height(24.dp)) }
                    }
                }
            }

            if (state.busy) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(MaterialTheme.colorScheme.scrim.copy(alpha = 0.15f)),
                    contentAlignment = Alignment.Center,
                ) {
                    CircularProgressIndicator()
                }
            }
        }
    }

    // ---------- 改群名 ----------
    if (showRename) {
        RenameDialog(
            initial = state.title,
            onDismiss = { showRename = false },
            onConfirm = {
                vm.rename(it)
                showRename = false
            },
        )
    }

    // ---------- 邀请 ----------
    if (showInvite) {
        InviteDialog(
            state = state,
            onDismiss = { showInvite = false },
            onPick = { vm.invite(it.id) },
        )
    }

    // ---------- 踢人确认 ----------
    pendingKick?.let { member ->
        AlertDialog(
            onDismissRequest = { pendingKick = null },
            title = { Text("移出「${member.user.displayName}」？") },
            text = { Text("对方会从群成员列表里消失，但历史消息保留。") },
            confirmButton = {
                TextButton(onClick = {
                    vm.kick(member.user.id)
                    pendingKick = null
                }) {
                    Text("移出", color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = {
                TextButton(onClick = { pendingKick = null }) { Text("取消") }
            },
        )
    }

    // ---------- 成员操作菜单 ----------
    actionTarget?.let { member ->
        MemberActionSheet(
            member = member,
            isMe = member.user.id == state.myId,
            canSetRole = state.canSetRole,
            canKick = state.canKick,
            onDismiss = { actionTarget = null },
            onKick = {
                actionTarget = null
                pendingKick = member
            },
            onSetRole = { role ->
                actionTarget = null
                // 转让群主是不可逆操作（除非对方再转回来），必须二次确认。
                // 普通角色调整（设为/撤销管理员）可以撤销，不用确认。
                if (role == "owner") {
                    pendingTransfer = member
                } else {
                    vm.setRole(member.user.id, role)
                }
            },
        )
    }

    // ---------- 转让群主确认 ----------
    pendingTransfer?.let { member ->
        AlertDialog(
            onDismissRequest = { pendingTransfer = null },
            title = { Text("把群主转让给「${member.user.displayName}」？") },
            text = {
                Column {
                    Text("转让之后：")
                    Spacer(Modifier.height(8.dp))
                    Text("· 你变成管理员", style = MaterialTheme.typography.bodyMedium)
                    Text("· 对方成为群主", style = MaterialTheme.typography.bodyMedium)
                    Text(
                        "· 对方获得解散群的权力",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.error,
                    )
                    Spacer(Modifier.height(12.dp))
                    Text(
                        "这个操作只有新群主才能撤销（把它转回给你）。" +
                            "如果你只是想给 ta 更多管理权限，应该选「设为管理员」。",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            confirmButton = {
                Button(
                    onClick = {
                        vm.setRole(member.user.id, "owner")
                        pendingTransfer = null
                    },
                    colors = ButtonDefaults.buttonColors(
                        containerColor = MaterialTheme.colorScheme.error,
                    ),
                ) {
                    Text("确认转让")
                }
            },
            dismissButton = {
                TextButton(onClick = { pendingTransfer = null }) { Text("取消") }
            },
        )
    }

    // ---------- 退群确认 ----------
    if (confirmLeave) {
        AlertDialog(
            onDismissRequest = { confirmLeave = false },
            title = { Text("退出群聊？") },
            text = {
                Text(
                    if (state.iAmOwner) {
                        "你是群主。退群前必须先把群主转给别人——" +
                            "否则这个群就没有人管了。"
                    } else {
                        "退群后仍能看到之前的历史消息，但收不到新消息。"
                    }
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        vm.leave()
                        confirmLeave = false
                    }
                ) {
                    Text("退出", color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmLeave = false }) { Text("取消") }
            },
        )
    }

    // ---------- 解散确认 ----------
    if (confirmDissolve) {
        AlertDialog(
            onDismissRequest = { confirmDissolve = false },
            title = { Text("解散「${state.title}」？") },
            text = {
                Column {
                    Text("所有成员都会被移出，之后不能在这个群里发消息。")
                    Spacer(Modifier.height(8.dp))
                    Text(
                        "历史消息会保留，但群本身不可恢复。",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        vm.dissolve()
                        confirmDissolve = false
                    }
                ) {
                    Text("解散", color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmDissolve = false }) { Text("取消") }
            },
        )
    }

    // ---------- 操作失败 ----------
    state.actionError?.let { err ->
        AlertDialog(
            onDismissRequest = { vm.clearActionError() },
            title = { Text("操作失败") },
            text = { Text(err) },
            confirmButton = {
                TextButton(onClick = { vm.clearActionError() }) { Text("知道了") }
            },
        )
    }
}

// ----------------------------------------------------------------------
// 成员行
// ----------------------------------------------------------------------

@Composable
private fun MemberRow(
    member: GroupMember,
    isMe: Boolean,
    canManage: Boolean,
    canSetRole: Boolean,
    onClickAction: () -> Unit,
) {
    // 只有真的有可用操作时才显示「管理」按钮。
    //
    // 反例：对方是群主时，既不能改 ta 的角色（只有群主能改，而群主
    // 已经是最高角色），也不能把 ta 踢出去。如果不判断就会显示一个
    // 点开是空的按钮。
    val canChangeRole = canSetRole && !member.isOwner
    val canKickThis = canManage && !member.isOwner
    val showAction = !isMe && member.isActive && (canChangeRole || canKickThis)

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        UserAvatar(user = member.user, size = 40.dp)
        Spacer(Modifier.width(12.dp))

        Column(modifier = Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = member.user.displayName,
                    style = MaterialTheme.typography.bodyLarge,
                    maxLines = 1,
                )
                if (isMe) {
                    Spacer(Modifier.width(6.dp))
                    Text(
                        "（我）",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = "@${member.user.handle}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (!member.isActive) {
                    Spacer(Modifier.width(6.dp))
                    Text(
                        "已退群",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.outline,
                    )
                }
            }
        }

        // 角色标签
        if (member.isActive) {
            RoleBadge(member.role)
        }

        if (showAction) {
            Spacer(Modifier.width(4.dp))
            TextButton(onClick = onClickAction) {
                Text("管理", fontSize = 12.sp)
            }
        }
    }
}

@Composable
private fun RoleBadge(role: String) {
    val (label, color) = when (role) {
        "owner" -> "群主" to MaterialTheme.colorScheme.primary
        "admin" -> "管理员" to MaterialTheme.colorScheme.tertiary
        else -> return
    }
    Surface(
        color = color.copy(alpha = 0.12f),
        shape = MaterialTheme.shapes.small,
    ) {
        Text(
            text = label,
            modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
            style = MaterialTheme.typography.labelSmall,
            color = color,
        )
    }
}

// ----------------------------------------------------------------------
// 改群名对话框
// ----------------------------------------------------------------------

@Composable
private fun RenameDialog(
    initial: String,
    onDismiss: () -> Unit,
    onConfirm: (String) -> Unit,
) {
    var text by remember { mutableStateOf(initial) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("改群名") },
        text = {
            OutlinedTextField(
                value = text,
                onValueChange = { text = it.take(50) },
                label = { Text("群名") },
                singleLine = true,
                supportingText = { Text("${text.length}/50") },
                modifier = Modifier.fillMaxWidth(),
            )
        },
        confirmButton = {
            Button(
                onClick = { onConfirm(text) },
                enabled = text.isNotBlank() && text.trim() != initial,
            ) {
                Text("保存")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("取消") }
        },
    )
}

// ----------------------------------------------------------------------
// 邀请成员对话框
// ----------------------------------------------------------------------

@Composable
private fun InviteDialog(
    state: GroupDetailUiState,
    onDismiss: () -> Unit,
    onPick: (User) -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("邀请成员") },
        text = {
            Column(modifier = Modifier.heightIn(max = 400.dp)) {
                when {
                    state.loadingCandidates -> {
                        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                            CircularProgressIndicator(Modifier.size(24.dp))
                        }
                    }

                    state.candidates.isEmpty() -> {
                        Text(
                            "没有可以邀请的好友了。\n\n" +
                                "所有好友都已经在群里——或者你还没有好友。",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }

                    else -> {
                        // 只给 LazyColumn，不要再套 verticalScroll。
                        //
                        // LazyColumn 本身就是可滚动容器；再包一层 verticalScroll
                        // 会让它拿到「无限高度」约束，运行时直接抛：
                        //
                        //   IllegalStateException: Vertically scrollable component
                        //   was measured with an infinity maximum height constraints
                        //
                        // 这个崩溃只在「有好友可邀请」时出现——没有候选人的时候
                        // 走的是上面 Text 分支，不会渲染 LazyColumn，所以看起来
                        // 像是「有时能开有时闪退」。
                        //
                        // 高度上限由外层 Column 的 heightIn(max = 400.dp) 控制。
                        LazyColumn {
                            items(state.candidates, key = { it.id }) { user ->
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clickable { onPick(user) }
                                        .padding(vertical = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    UserAvatar(user = user, size = 36.dp)
                                    Spacer(Modifier.width(10.dp))
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(user.displayName, style = MaterialTheme.typography.bodyLarge)
                                        Text(
                                            "@${user.handle}",
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                    Text(
                                        "邀请",
                                        style = MaterialTheme.typography.labelMedium,
                                        color = MaterialTheme.colorScheme.primary,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("关闭") }
        },
    )
}

// ----------------------------------------------------------------------
// 成员操作
// ----------------------------------------------------------------------

@Composable
private fun MemberActionSheet(
    member: GroupMember,
    isMe: Boolean,
    canSetRole: Boolean,
    canKick: Boolean,
    onDismiss: () -> Unit,
    onKick: () -> Unit,
    onSetRole: (String) -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("@${member.user.handle}") },
        text = {
            Column {
                // 角色相关操作：只有群主能做，且不能对自己、不能对现任群主。
                if (canSetRole && !member.isOwner && !isMe) {
                    if (member.isAdmin) {
                        TextButton(
                            onClick = { onSetRole("member") },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text("撤销管理员")
                        }
                    } else {
                        TextButton(
                            onClick = { onSetRole("admin") },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text("设为管理员")
                        }
                    }
                    Spacer(Modifier.height(4.dp))
                    TextButton(
                        onClick = { onSetRole("owner") },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text("转让群主")
                    }
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "转让后你变成管理员，对方成为群主。",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                // 踢人：群主和管理员都能踢普通成员，但踢不了群主。
                if (canKick && !member.isOwner && !isMe) {
                    Spacer(Modifier.height(8.dp))
                    TextButton(
                        onClick = onKick,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text("移出群聊", color = MaterialTheme.colorScheme.error)
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("取消") }
        },
    )
}

// ----------------------------------------------------------------------
// 通用卡片
// ----------------------------------------------------------------------

@Composable
private fun SectionCard(content: @Composable () -> Unit) {
    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 4.dp),
        shape = MaterialTheme.shapes.medium,
        tonalElevation = 1.dp,
    ) {
        Box(modifier = Modifier.padding(14.dp)) { content() }
    }
}
