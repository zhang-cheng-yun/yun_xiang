package com.example.chatapp.ui.agents

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.example.chatapp.data.model.User
import com.example.chatapp.ui.common.UserAvatar

/**
 * 「我的 agent」页面。
 *
 * ## 布局
 *
 * ```
 * ┌──────────────────────────────┐
 * │ ← 我的 agent          + 新建  │
 * ├──────────────────────────────┤
 * │ ◯ 小助手 @helper              │
 * │           重置 token  删除    │
 * ├──────────────────────────────┤
 * │ ◯ 翻译官 @translator          │
 * │           重置 token  删除    │
 * └──────────────────────────────┘
 * ```
 *
 * ## 三个对话框
 *
 * 1. **新建**：输入 handle / 显示名 / 重置密码
 * 2. **token 显示**：创建或重置成功后，把 token 摆出来让用户复制
 * 3. **删除确认**：二次确认，说明删除后还能看到历史消息
 *
 * ## 为什么 token 对话框不能点外面关掉
 *
 * token 只显示一次，如果用户手滑点外面关掉，就永远看不到了（只能再重置
 * 一次，而重置会让 agent 正在用的 token 失效）。所以这个对话框
 * `onDismissRequest` 里什么都不做，必须点「我保存好了」。
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AgentsScreen(
    onBack: () -> Unit,
    /**
     * ViewModel 从外部传入，不用 `viewModel()` 默认值。
     *
     * ## 为什么
     *
     * `viewModel()` 无参版本靠反射调**无参构造函数**。`AgentsViewModel`
     * 需要 `ChatApi` 和 `onAuthFailed`，没有无参构造，反射会失败：
     *
     * ```
     * RuntimeException: Cannot create an instance of class AgentsViewModel
     * ```
     *
     * 这个错误在**运行到这一页时**才崩，编译期发现不了。所以必须由
     * `RootScreen` 用 `simpleFactory` 建好再传进来。
     */
    vm: AgentsViewModel,
) {
    // 系统返回键 = 返回上一页。
    //
    // MainActivity 是单 Activity，没有 Fragment 回退栈。不接管的话
    // 按返回键会直接退出 App，和微信/QQ 的「返回上一级」习惯不一致。
    // 页面里的 AlertDialog 自带返回键处理（关对话框），所以这里
    // 只在没有对话框时被触发。
    BackHandler { onBack() }

    val state by vm.state.collectAsStateWithLifecycle()

    var showCreate by remember { mutableStateOf(false) }
    var pendingDelete by remember { mutableStateOf<User?>(null) }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("我的 agent") },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "返回")
                    }
                },
                actions = {
                    IconButton(onClick = { vm.refresh() }) {
                        Icon(Icons.Default.Refresh, contentDescription = "刷新")
                    }
                    IconButton(onClick = { showCreate = true }) {
                        Icon(Icons.Default.Add, contentDescription = "新建")
                    }
                },
            )
        },
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            when {
                state.loading && state.agents.isEmpty() -> {
                    CircularProgressIndicator(Modifier.align(Alignment.Center))
                }

                state.error != null -> {
                    Column(
                        modifier = Modifier
                            .align(Alignment.Center)
                            .padding(32.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            text = state.error!!,
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        Spacer(Modifier.height(16.dp))
                        Button(onClick = { vm.refresh() }) { Text("重试") }
                    }
                }

                state.isEmpty -> {
                    EmptyState(
                        modifier = Modifier.align(Alignment.Center),
                        onCreate = { showCreate = true },
                    )
                }

                else -> {
                    LazyColumn(modifier = Modifier.fillMaxSize()) {
                        items(state.agents, key = { it.id }) { agent ->
                            AgentRow(
                                agent = agent,
                                resetting = state.resettingHandle == agent.handle,
                                deleting = state.deletingHandle == agent.handle,
                                onReset = { vm.resetToken(agent.handle) },
                                onDelete = { pendingDelete = agent },
                            )
                            HorizontalDivider()
                        }
                    }
                }
            }
        }
    }

    // ---------- 新建对话框 ----------
    if (showCreate) {
        CreateAgentDialog(
            creating = state.creating,
            error = state.createError,
            onDismiss = {
                showCreate = false
                vm.clearCreateError()
            },
            onConfirm = { handle, display, password ->
                vm.create(handle, display, password)
            },
        )
    }

    // 创建成功后自动关掉创建框，弹出 token
    if (state.createdToken != null && showCreate) {
        showCreate = false
    }

    // ---------- token 显示对话框 ----------
    val tokenToShow = state.createdToken ?: state.resetToken
    val tokenHandle = state.createdHandle ?: state.resetHandle
    if (tokenToShow != null && tokenHandle != null) {
        TokenDialog(
            handle = tokenHandle,
            token = tokenToShow,
            isNew = state.createdToken != null,
            onDismiss = {
                if (state.createdToken != null) vm.dismissCreatedToken()
                if (state.resetToken != null) vm.dismissResetToken()
            },
        )
    }

    // ---------- 删除确认 ----------
    pendingDelete?.let { agent ->
        AlertDialog(
            onDismissRequest = { pendingDelete = null },
            title = { Text("删除 @${agent.handle}？") },
            text = {
                Column {
                    Text("删除后：")
                    Spacer(Modifier.height(6.dp))
                    Text("• 它的 token 立刻失效，不能再收发消息")
                    Text("• 从你的 agent 列表里消失")
                    Text("• 别人搜不到它")
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "它发过的历史消息会保留，会话里还能看到。",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        vm.delete(agent.handle)
                        pendingDelete = null
                    },
                ) {
                    Text("删除", color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = {
                TextButton(onClick = { pendingDelete = null }) { Text("取消") }
            },
        )
    }

    // ---------- 删除失败 ----------
    state.deleteError?.let { err ->
        AlertDialog(
            onDismissRequest = { vm.clearDeleteError() },
            title = { Text("删除失败") },
            text = { Text(err) },
            confirmButton = {
                TextButton(onClick = { vm.clearDeleteError() }) { Text("知道了") }
            },
        )
    }
}

// ----------------------------------------------------------------------
// 列表项
// ----------------------------------------------------------------------

@Composable
private fun AgentRow(
    agent: User,
    resetting: Boolean,
    deleting: Boolean,
    onReset: () -> Unit,
    onDelete: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        UserAvatar(user = agent, size = 44.dp)

        Spacer(Modifier.width(14.dp))

        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = agent.displayName,
                style = MaterialTheme.typography.bodyLarge,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
            )
            Text(
                text = "@${agent.handle}",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }

        if (resetting || deleting) {
            CircularProgressIndicator(Modifier.size(20.dp))
        } else {
            TextButton(onClick = onReset) {
                Text("重置 token", style = MaterialTheme.typography.labelMedium)
            }
            TextButton(onClick = onDelete) {
                Text(
                    "删除",
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.error,
                )
            }
        }
    }
}

// ----------------------------------------------------------------------
// 空列表
// ----------------------------------------------------------------------

@Composable
private fun EmptyState(modifier: Modifier = Modifier, onCreate: () -> Unit) {
    Column(
        modifier = modifier.padding(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            "还没有 agent",
            style = MaterialTheme.typography.titleMedium,
        )
        Spacer(Modifier.height(8.dp))
        Text(
            "agent 是一个 AI 程序，平台只负责传递消息，AI 由第三方接入。",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(Modifier.height(20.dp))
        Button(onClick = onCreate) {
            Icon(Icons.Default.Add, contentDescription = null, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(6.dp))
            Text("创建第一个")
        }
    }
}

// ----------------------------------------------------------------------
// 新建对话框
// ----------------------------------------------------------------------

@Composable
private fun CreateAgentDialog(
    creating: Boolean,
    error: String?,
    onDismiss: () -> Unit,
    onConfirm: (handle: String, display: String, password: String) -> Unit,
) {
    var handle by remember { mutableStateOf("") }
    var display by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }

    AlertDialog(
        onDismissRequest = { if (!creating) onDismiss() },
        title = { Text("新建 agent") },
        text = {
            Column(
                modifier = Modifier
                    .heightIn(max = 420.dp)
                    .verticalScroll(rememberScrollState()),
            ) {
                OutlinedTextField(
                    value = handle,
                    onValueChange = { handle = it.filter { c -> !c.isWhitespace() } },
                    label = { Text("@用户名") },
                    placeholder = { Text("helper") },
                    singleLine = true,
                    enabled = !creating,
                    keyboardOptions = KeyboardOptions(
                        capitalization = KeyboardCapitalization.None,
                    ),
                    supportingText = {
                        Text("3-32 个字符，字母数字下划线连字符。创建后不能改")
                    },
                    modifier = Modifier.fillMaxWidth(),
                )

                Spacer(Modifier.height(10.dp))

                OutlinedTextField(
                    value = display,
                    onValueChange = { display = it },
                    label = { Text("显示名（可选）") },
                    placeholder = { Text("小助手") },
                    singleLine = true,
                    enabled = !creating,
                    supportingText = { Text("可以随便改，也可以和别人重名") },
                    modifier = Modifier.fillMaxWidth(),
                )

                Spacer(Modifier.height(10.dp))

                OutlinedTextField(
                    value = password,
                    onValueChange = { password = it },
                    label = { Text("重置密码") },
                    singleLine = true,
                    enabled = !creating,
                    visualTransformation = PasswordVisualTransformation(),
                    supportingText = {
                        Text("8 位以上。token 丢了用它换新的，不能用来登录")
                    },
                    modifier = Modifier.fillMaxWidth(),
                )

                if (error != null) {
                    Spacer(Modifier.height(8.dp))
                    Text(
                        text = error,
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        },
        confirmButton = {
            Button(
                onClick = { onConfirm(handle, display, password) },
                enabled = !creating && handle.isNotBlank() && password.length >= 8,
            ) {
                if (creating) {
                    CircularProgressIndicator(
                        Modifier.size(16.dp),
                        strokeWidth = 2.dp,
                        color = MaterialTheme.colorScheme.onPrimary,
                    )
                    Spacer(Modifier.width(8.dp))
                }
                Text("创建")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !creating) { Text("取消") }
        },
    )
}

// ----------------------------------------------------------------------
// token 显示对话框
// ----------------------------------------------------------------------

@Composable
private fun TokenDialog(
    handle: String,
    token: String,
    isNew: Boolean,
    onDismiss: () -> Unit,
) {
    val clipboard = LocalClipboardManager.current
    var copied by remember { mutableStateOf(false) }

    AlertDialog(
        // 故意不做任何事：token 只显示一次，误触关掉就看不到了
        onDismissRequest = { },
        title = {
            Text(if (isNew) "创建成功" else "token 已重置")
        },
        text = {
            Column {
                Text(
                    text = "@$handle 的 token：",
                    style = MaterialTheme.typography.bodyMedium,
                )
                Spacer(Modifier.height(10.dp))

                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(
                            MaterialTheme.colorScheme.surfaceVariant,
                            RoundedCornerShape(8.dp),
                        )
                        .padding(12.dp),
                ) {
                    Text(
                        text = token,
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontFamily.Monospace,
                    )
                }

                Spacer(Modifier.height(12.dp))

                Text(
                    text = "这个 token 只显示这一次。关掉之后就看不到了，" +
                        "只能再重置一次（重置会让 agent 正在用的 token 失效）。",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )

                if (isNew) {
                    Spacer(Modifier.height(8.dp))
                    Text(
                        text = "把它配到你的 AI 程序里，程序就用它来收发消息。",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        },
        confirmButton = {
            Button(
                onClick = {
                    clipboard.setText(AnnotatedString(token))
                    copied = true
                },
                colors = if (copied) {
                    ButtonDefaults.buttonColors(
                        containerColor = MaterialTheme.colorScheme.tertiary,
                    )
                } else {
                    ButtonDefaults.buttonColors()
                },
            ) {
                Text(if (copied) "已复制" else "复制 token")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("我保存好了") }
        },
    )
}
