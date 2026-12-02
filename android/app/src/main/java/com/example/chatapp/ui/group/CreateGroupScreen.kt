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
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.example.chatapp.data.model.User
import com.example.chatapp.ui.common.UserAvatar

/**
 * 建群页面。
 *
 * ## 布局
 *
 * ```text
 * ┌──────────────────────────────┐
 * │ ← 创建群聊                    │
 * ├──────────────────────────────┤
 * │ [群名________________]        │
 * │                              │
 * │ 选择成员（已选 2 人，共 3 人）  │
 * │ ◯ 小明                    ✓   │
 * │ ◯ 小红                    ✓   │
 * │ ◯ 群助手                      │
 * │                              │
 * │         [创建]                │
 * └──────────────────────────────┘
 * ```
 *
 * ## 为什么「选成员」列表只列好友
 *
 * 服务端的群聊不要求好友关系，但客户端只列好友——理由见
 * [CreateGroupViewModel] 的注释。
 *
 * ## 为什么底部显示「共 N 人」
 *
 * 服务端要求至少 3 人。用户选 1 个好友时，界面上写「共 2 人」比
 * 等点了「创建」才报错好——他能立刻意识到还差一个。
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CreateGroupScreen(
    vm: CreateGroupViewModel,
    onBack: () -> Unit,
    /** 创建成功后进聊天。参数是 (会话 id, 群名)。 */
    onCreated: (id: String, title: String) -> Unit,
) {
    // 系统返回键 = 返回上一页。
    //
    // MainActivity 是单 Activity，没有 Fragment 回退栈。不接管的话
    // 按返回键会直接退出 App，和微信/QQ 的「返回上一级」习惯不一致。
    // 页面里的 AlertDialog 自带返回键处理（关对话框），所以这里
    // 只在没有对话框时被触发。
    BackHandler { onBack() }

    val state by vm.state.collectAsStateWithLifecycle()

    // 创建成功后跳走，然后清掉状态（否则返回建群页会立刻又跳一次）
    LaunchedEffect(state.createdId) {
        val id = state.createdId
        if (id != null) {
            onCreated(id, state.createdTitle ?: state.title)
            vm.consumeCreated()
        }
    }

    Scaffold(
        // imePadding：软键盘弹出时把整个界面往上顶。
        //
        // 没有它的话，群名输入框获得焦点后键盘会盖住底部的「创建」按钮
        // ——用户点不到，只能先手动收起键盘。实际测试时就是这样卡住的。
        modifier = Modifier.imePadding(),
        topBar = {
            TopAppBar(
                title = { Text("创建群聊") },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "返回")
                    }
                },
                actions = {
                    IconButton(onClick = { vm.refresh() }) {
                        Icon(Icons.Default.Refresh, contentDescription = "刷新好友")
                    }
                },
            )
        },
        bottomBar = {
            Column(
                modifier = Modifier
                    .navigationBarsPadding()
                    .padding(16.dp)
            ) {
                if (state.error != null) {
                    Text(
                        text = state.error!!,
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.padding(bottom = 8.dp),
                    )
                }
                Button(
                    onClick = { vm.create() },
                    enabled = state.canCreate,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    if (state.creating) {
                        CircularProgressIndicator(
                            Modifier.size(16.dp),
                            strokeWidth = 2.dp,
                            color = MaterialTheme.colorScheme.onPrimary,
                        )
                        Spacer(Modifier.width(8.dp))
                    }
                    Text(if (state.creating) "创建中…" else "创建")
                }
                if (!state.canCreate && !state.creating) {
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = when {
                            state.title.isBlank() -> "先给群起个名字"
                            state.selected.size < 2 -> "再选 ${2 - state.selected.size} 个好友（群至少 3 人）"
                            else -> ""
                        },
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            // 群名
            OutlinedTextField(
                value = state.title,
                onValueChange = { vm.setTitle(it) },
                label = { Text("群名") },
                placeholder = { Text("比如：项目组") },
                singleLine = true,
                supportingText = {
                    Text("${state.title.length}/50")
                },
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 8.dp),
            )

            HorizontalDivider()

            // 成员选择标题
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "选择成员",
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.Medium,
                )
                Spacer(Modifier.weight(1f))
                Text(
                    text = "已选 ${state.selected.size} 人，共 ${state.totalMembers} 人",
                    style = MaterialTheme.typography.labelSmall,
                    color = if (state.totalMembers >= 3) {
                        MaterialTheme.colorScheme.primary
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                )
            }

            when {
                state.loading && state.friends.isEmpty() -> {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator()
                    }
                }

                state.friends.isEmpty() -> {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            modifier = Modifier.padding(32.dp),
                        ) {
                            Text("还没有好友", style = MaterialTheme.typography.titleSmall)
                            Spacer(Modifier.height(6.dp))
                            Text(
                                "建群要从好友里选人。先去「好友」页加几个人。",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }

                else -> {
                    LazyColumn(modifier = Modifier.fillMaxSize()) {
                        items(state.friends, key = { it.id }) { friend ->
                            FriendCheckRow(
                                friend = friend,
                                checked = friend.id in state.selected,
                                onClick = { vm.toggle(friend.id) },
                            )
                            HorizontalDivider()
                        }
                    }
                }
            }
        }
    }
}

/**
 * 一行「好友 + 复选框」。
 *
 * 没用 Material 的 `Checkbox`——那个在长列表里视觉太重（一堆方框）。
 * 用「选中时右侧显示一个勾」更轻，而且整行可点，触摸目标更大。
 */
@Composable
private fun FriendCheckRow(
    friend: User,
    checked: Boolean,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .background(
                if (checked) MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.35f)
                else Color.Transparent
            )
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        UserAvatar(user = friend, size = 40.dp)
        Spacer(Modifier.width(12.dp))

        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = friend.displayName,
                style = MaterialTheme.typography.bodyLarge,
                maxLines = 1,
            )
            Text(
                text = "@${friend.handle}",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }

        if (checked) {
            Box(
                modifier = Modifier
                    .size(24.dp)
                    .background(MaterialTheme.colorScheme.primary, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    Icons.Default.Check,
                    contentDescription = "已选",
                    tint = MaterialTheme.colorScheme.onPrimary,
                    modifier = Modifier.size(16.dp),
                )
            }
        } else {
            Box(
                modifier = Modifier
                    .size(24.dp)
                    .background(
                        MaterialTheme.colorScheme.surfaceVariant,
                        RoundedCornerShape(12.dp),
                    ),
            )
        }
    }
}
