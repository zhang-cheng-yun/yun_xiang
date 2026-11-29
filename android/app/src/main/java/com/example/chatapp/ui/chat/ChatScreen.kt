package com.example.chatapp.ui.chat

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Image
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import coil.compose.AsyncImage
import com.example.chatapp.data.BaseUrl
import com.example.chatapp.data.model.ChatMessageView
import com.example.chatapp.data.model.User
import com.example.chatapp.ui.common.UserAvatar
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * 聊天界面。
 *
 * ## 结构
 *
 * ```
 * Scaffold
 *   ├─ TopAppBar      返回 + 会话标题
 *   ├─ LazyColumn     消息列表（只渲染屏幕内的，消息再多也不卡）
 *   └─ 输入区          图片按钮 + 文本框 + 发送按钮
 * ```
 *
 * ## 气泡左右
 *
 * 自己发的靠右（蓝底白字），别人发的靠左（灰底黑字）。
 * 判断依据是 `message.senderId == me.id`。
 *
 * ## 图片
 *
 * - 显示：Coil 的 `AsyncImage` 自动加载 + 内存/磁盘缓存
 * - 点开：全屏 Dialog
 * - 发送：系统相册选择器（不需要权限）
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChatScreen(
    vm: ChatViewModel,
    me: User,
    onBack: () -> Unit,
    /** 私聊的对方。群聊是 null。用来在顶栏显示头像。 */
    peer: User? = null,
    /** 是不是群聊。true 时顶栏显示群图标。 */
    isGroup: Boolean = false,
) {
    val state by vm.state.collectAsStateWithLifecycle()
    val listState = rememberLazyListState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    // 点开的图片（全屏查看用）。null 表示没打开
    var viewingImageUrl by remember { mutableStateOf<String?>(null) }

    // 消息数量变化时滚到底。
    //
    // 这里要防两种异常：
    //
    // 1. **索引越界**：协程启动时记下的 lastIndex，在执行动画的那一刻
    //    可能已经超出列表长度了（比如消息被删、或者发送失败回滚）。
    //    animateScrollToItem 遇到越界会抛 IllegalArgumentException。
    //
    // 2. **列表已销毁**：用户快速返回时，LazyColumn 已经不在组合树里，
    //    滚动动画会抛 CancellationException 或 IllegalStateException。
    //
    // 这两种都不该让 App 崩溃——滚不到底只是体验差一点，
    // 但闪退用户就直接丢了。
    LaunchedEffect(state.messages.size) {
        val target = state.messages.lastIndex
        if (target < 0) return@LaunchedEffect
        runCatching {
            listState.animateScrollToItem(target)
        }.onFailure { e ->
            android.util.Log.w("ChatScreen", "滚动失败（忽略）: ${e.message}")
        }
    }

    /**
     * 系统相册选择器。
     *
     * `PickVisualMedia` 是 Android 13（API 33）引入的 Photo Picker。
     * 在旧版本上会自动退回系统文件选择器，**都不需要读存储权限**——
     * 用户主动选的文件，系统会把访问权直接给 App。
     *
     * 这比申请 `READ_EXTERNAL_STORAGE` 好得多：不用弹权限对话框，
     * 用户也只能选自己想分享的那张。
     */
    val pickImage = rememberLauncherForActivityResult(
        ActivityResultContracts.PickVisualMedia()
    ) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult

        scope.launch {
            val bytes = withContext(Dispatchers.IO) {
                runCatching {
                    context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                }.getOrNull()
            }

            if (bytes == null || bytes.isEmpty()) {
                return@launch
            }

            val contentType = context.contentResolver.getType(uri) ?: "image/jpeg"
            val filename = "photo-${System.currentTimeMillis()}.${
                when {
                    contentType.contains("png") -> "png"
                    contentType.contains("gif") -> "gif"
                    contentType.contains("webp") -> "webp"
                    else -> "jpg"
                }
            }"

            vm.sendImage(bytes, contentType, filename)
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        // 顶栏头像：私聊显示对方头像，群聊显示群图标
                        UserAvatar(
                            user = peer,
                            isGroup = isGroup,
                            size = 34.dp,
                        )
                        Spacer(Modifier.width(10.dp))
                        Column {
                            Text(
                                text = state.title,
                                style = MaterialTheme.typography.titleMedium,
                            )
                            if (state.typingLabel != null) {
                                Text(
                                    text = state.typingLabel!!,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.primary,
                                )
                            }
                        }
                    }
                },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "返回")
                    }
                },
            )
        },
        bottomBar = {
            ChatInputBar(
                value = state.input,
                onValueChange = vm::onInputChange,
                onSend = vm::send,
                onPickImage = {
                    pickImage.launch(
                        PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)
                    )
                },
                enabled = !state.sending,
                sending = state.sending,
            )
        },
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            when {
                state.loading -> {
                    Text(
                        "加载中…",
                        modifier = Modifier.align(Alignment.Center),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                state.error != null && state.messages.isEmpty() -> {
                    Column(
                        modifier = Modifier.align(Alignment.Center).padding(24.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            state.error!!,
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        Spacer(Modifier.height(8.dp))
                        TextButton(onClick = vm::loadHistory) { Text("重试") }
                    }
                }

                state.messages.isEmpty() -> {
                    Text(
                        "还没有消息，说点什么吧",
                        modifier = Modifier.align(Alignment.Center),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                else -> {
                    LazyColumn(
                        state = listState,
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(
                            start = 12.dp, end = 12.dp, top = 8.dp, bottom = 8.dp,
                        ),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        items(state.messages, key = { it.id }) { message ->
                            MessageBubble(
                                message = message,
                                isMine = message.senderId == me.id,
                                onImageClick = { url -> viewingImageUrl = url },
                            )
                        }
                    }
                }
            }

            // 错误提示条（消息已经显示出来，但发送失败时用这个，不遮挡界面）
            if (state.error != null && state.messages.isNotEmpty()) {
                Surface(
                    color = MaterialTheme.colorScheme.errorContainer,
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .fillMaxWidth()
                        .padding(8.dp),
                    shape = RoundedCornerShape(8.dp),
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = state.error!!,
                            modifier = Modifier.weight(1f),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onErrorContainer,
                        )
                        TextButton(onClick = { vm.clearError() }) { Text("知道了") }
                    }
                }
            }
        }
    }

    // 全屏看图
    viewingImageUrl?.let { url ->
        ImageViewerDialog(url = url, onDismiss = { viewingImageUrl = null })
    }
}

/**
 * 一条消息气泡。
 *
 * 三种类型：
 * - `text`：纯文本（分段的也直接显示拼好的文本）
 * - `image`：图片（Coil 加载，可点开）
 * - `rich`：A3/A4 不处理，显示降级文本
 */
@Composable
private fun MessageBubble(
    message: ChatMessageView,
    isMine: Boolean,
    onImageClick: (String) -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = if (isMine) Arrangement.End else Arrangement.Start,
    ) {
        Box(
            modifier = Modifier
                .widthIn(max = 280.dp)
                .clip(
                    RoundedCornerShape(
                        topStart = 16.dp,
                        topEnd = 16.dp,
                        bottomStart = if (isMine) 16.dp else 4.dp,
                        bottomEnd = if (isMine) 4.dp else 16.dp,
                    )
                )
                .background(
                    if (isMine) MaterialTheme.colorScheme.primary
                    else MaterialTheme.colorScheme.surfaceVariant
                )
                // 图片消息不要内边距，让它贴边
                .then(
                    if (message.kind == "image") Modifier
                    else Modifier.padding(horizontal = 12.dp, vertical = 8.dp)
                ),
        ) {
            when (message.kind) {
                "image" -> {
                    val url = message.imageUrl?.let { BaseUrl.absolute(it) }
                    if (url != null) {
                        AsyncImage(
                            model = url,
                            contentDescription = "图片消息",
                            contentScale = ContentScale.Crop,
                            modifier = Modifier
                                .widthIn(max = 240.dp)
                                .heightIn(min = 80.dp, max = 240.dp)
                                .clip(
                                    RoundedCornerShape(
                                        topStart = 16.dp,
                                        topEnd = 16.dp,
                                        bottomStart = if (isMine) 16.dp else 4.dp,
                                        bottomEnd = if (isMine) 4.dp else 16.dp,
                                    )
                                )
                                .clickable { onImageClick(url) },
                        )
                    } else {
                        Text("[图片]", color = bubbleTextColor(isMine))
                    }
                }

                else -> {
                    if (message.text.isEmpty()) {
                        Text("（空消息）", color = bubbleTextColor(isMine))
                    } else {
                        Text(
                            text = message.text,
                            color = bubbleTextColor(isMine),
                            style = MaterialTheme.typography.bodyLarge,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun bubbleTextColor(isMine: Boolean): Color =
    if (isMine) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface

/** 底部输入区。 */
@Composable
private fun ChatInputBar(
    value: String,
    onValueChange: (String) -> Unit,
    onSend: () -> Unit,
    onPickImage: () -> Unit,
    enabled: Boolean,
    sending: Boolean,
) {
    Surface(
        tonalElevation = 3.dp,
        modifier = Modifier
            .fillMaxWidth()
            .navigationBarsPadding()
            .imePadding(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 8.dp, vertical = 8.dp),
            verticalAlignment = Alignment.Bottom,
        ) {
            // 选图片
            IconButton(
                onClick = onPickImage,
                enabled = enabled,
                modifier = Modifier.size(48.dp),
            ) {
                Icon(
                    Icons.Default.Image,
                    contentDescription = "发送图片",
                    tint = MaterialTheme.colorScheme.primary,
                )
            }

            OutlinedTextField(
                value = value,
                onValueChange = onValueChange,
                placeholder = { Text("输入消息…") },
                modifier = Modifier.weight(1f),
                maxLines = 5,
                shape = RoundedCornerShape(22.dp),
                enabled = !sending,
            )
            Spacer(Modifier.width(8.dp))
            FilledIconButton(
                onClick = onSend,
                enabled = enabled && value.isNotBlank(),
                modifier = Modifier.size(48.dp),
            ) {
                if (sending) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(20.dp),
                        strokeWidth = 2.dp,
                        color = MaterialTheme.colorScheme.onPrimary,
                    )
                } else {
                    Icon(Icons.AutoMirrored.Filled.Send, contentDescription = "发送")
                }
            }
        }
    }
}

/**
 * 全屏看图。
 *
 * 用 `Dialog` 而不是导航到新页面：看图是临时的，看完就关，
 * 不应该影响返回栈（用户按返回键应该回到聊天，不是回到上一张图）。
 *
 * `usePlatformDefaultWidth = false` 让它占满屏幕，否则 Dialog 默认
 * 只占约 560dp 宽，图片会很小。
 */
@Composable
private fun ImageViewerDialog(url: String, onDismiss: () -> Unit) {
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(Color.Black)
                // 点任意位置关闭
                .pointerInput(Unit) {
                    detectTapGestures(onTap = { onDismiss() })
                },
        ) {
            AsyncImage(
                model = url,
                contentDescription = "查看大图",
                contentScale = ContentScale.Fit,
                modifier = Modifier
                    .fillMaxSize()
                    .padding(8.dp),
            )

            // 关闭按钮
            IconButton(
                onClick = onDismiss,
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .padding(16.dp)
                    .background(Color.Black.copy(alpha = 0.5f), CircleShape),
            ) {
                Icon(
                    Icons.Default.Close,
                    contentDescription = "关闭",
                    tint = Color.White,
                )
            }
        }
    }
}
