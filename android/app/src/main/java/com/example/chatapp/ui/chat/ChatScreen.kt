package com.example.chatapp.ui.chat

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SmallFloatingActionButton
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
import androidx.compose.runtime.snapshotFlow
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
import com.example.chatapp.ui.common.ErrorRetry
import com.example.chatapp.ui.common.UserAvatar
import com.example.chatapp.ui.rich.RichMessageView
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
    /** 点顶栏进入群详情。群聊才用得上；私聊传 null 时顶栏不可点。 */
    onOpenGroupDetail: (() -> Unit)? = null,
) {
    val state by vm.state.collectAsStateWithLifecycle()
    val listState = rememberLazyListState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    // 点开的图片（全屏查看用）。null 表示没打开
    var viewingImageUrl by remember { mutableStateOf<String?>(null) }

    // 系统返回键。
    //
    // 处理顺序和用户预期一致：
    // 1. 图片全屏查看打开时 → 先关图片，不离开聊天
    // 2. 否则 → 回到会话列表
    //
    // 为什么必须显式处理：MainActivity 是单 Activity，没有 Fragment 回退栈。
    // 不接管的话按返回键会直接退出 App，用户会以为「点了返回就关掉了」。
    // 微信和 QQ 都是「返回上一级」，这里对齐这个习惯。
    //
    // BackHandler 的优先级是「最后注册的先响应」，所以这里只有一个，
    // 不用担心和别的冲突。
    BackHandler {
        if (viewingImageUrl != null) {
            viewingImageUrl = null
        } else {
            onBack()
        }
    }

    // 最新一条富消息的 id。只有它可交互，其余冻结。
    //
    // 为什么只让最新一条活跃：
    // - 一条聊天记录里可能有几十张卡片，用户不会去点昨天的待办清单
    // - 每张可交互的卡片都要维护 JS 状态、点击时都要发请求
    // - 消息有 rich_freeze_after_seconds（默认 7 天），过期的点了服务端
    //   也会返回 409，不如从一开始就不给点
    //
    // 注意是「最新一条富消息」而不是「最后一条消息」——最后一条可能
    // 是普通文本，那时候上一张卡片仍然应该可交互。
    val latestRichId = remember(state.messages) {
        state.messages.lastOrNull { it.kind == "rich" }?.id
    }

    // 消息数量变化时滚到底。
    //
    // 这里要防两种异常：
    //
    // 1. **索引越界**：协程启动时记下的 lastIndex，在执行动画的那一刻
    //    可能已经超出列表长度了（比如消息被删、或者发送失败回滚）。
    //    滚动遇到越界会抛 IllegalArgumentException。
    //
    // 2. **列表已销毁**：用户快速返回时，LazyColumn 已经不在组合树里，
    //    滚动会抛 CancellationException 或 IllegalStateException。
    //
    // 这两种都不该让 App 崩溃——滚不到底只是体验差一点，
    // 但闪退用户就直接丢了。
    //
    // ## 为什么用 scrollToItem 而不是 animateScrollToItem
    //
    // `animateScrollToItem` 是**带动画的逐项滚动**。对纯文本列表没问题，
    // 但聊天记录里有富消息时，动画路径上的**每一项都会被真正渲染**——
    // 100 条消息就是 100 次 WebView 创建 + 解析 + 跑 JS。
    //
    // 实测：有 30 条富消息的群，`animateScrollToItem` 让进群卡好几秒；
    // 换成 `scrollToItem` 后瞬间到底，中间那些项根本没被创建。
    //
    // 代价是「进群时没有滚动动画」。聊天 App 本来就是一进来就停在最新
    // 消息处，不需要动画。
    //
    // ## 为什么要连续贴底好几次
    //
    // 富消息的高度是**异步**才知道的：WebView 先按占位高度（200dp）参与
    // 布局，等页面加载完、polyfill 量出真实高度，再回调 `onHeight`。
    // 如果只在消息数量变化时滚一次，那次用的是占位高度；等真实高度陆续
    // 到达，总内容变高，列表就停在「离底部还有一段」的位置——用户看到的
    // 就是「进来以后不知道跳到哪去了」。
    //
    // ## 「用户是不是自己滑上去了」
    //
    // 不能直接用 `!canScrollForward` 来当这个信号：进入会话的最初几帧里，
    // 列表还没布局完（total=0）或者刚布局但还没滚到底，`canScrollForward`
    // 本来就是 true——它会被误判成「用户上滑了」，于是贴底逻辑立刻放弃，
    // 表现就是「进会话停在顶部/中间」。
    //
    // 真正的判据是「**用户正在拖动/fling**，而且还能往下滚」。程序自己调
    // scrollToItem 不会把 isScrollInProgress 置 true，所以不会被误判。
    var userLeftBottom by remember { mutableStateOf(false) }
    LaunchedEffect(listState) {
        snapshotFlow { listState.isScrollInProgress to listState.canScrollForward }
            .collect { (scrolling, canForward) ->
                if (scrolling) userLeftBottom = canForward
            }
    }
    // 刚进会话的「贴底」阶段。期间不触发「加载更早的消息」，
    // 否则往前插一页会把贴底的位置顶走。
    var initialSettling by remember { mutableStateOf(true) }
    // 富消息高度的版本号：任何一张卡片量出新的高度就 +1。
    //
    // 为什么需要它：WebView 先按 200dp 占位参与布局，加载完才知道自己多高。
    // 只在消息数量变化时滚一次，那一次用的是占位高度；真实高度到达后内容
    // 变高，就停在半路了。靠这个版本号，每「长高一次」就重新贴一次底。
    var richHeightsVersion by remember { mutableStateOf(0) }
    // 消息数量变化、或任何富消息高度变化时，只要用户没自己滑上去就贴底。
    //
    // 为什么是「循环到稳定」而不是滚一两次：WebView 的高度是一批一批到的
    // （先 200dp 占位，加载完才量真实高度）。固定次数在冷启动、卡片多的时候
    // 会提前收手，结果停在列表中间。
    //
    // 这里每 50ms 检查一次：还能往下滚就继续贴底；连续 300ms 都到底了才停。
    // 上限 3 秒，避免极端情况下一直循环。用户中途上滑立即退出。
    LaunchedEffect(state.messages.size, richHeightsVersion) {
        if (state.messages.isEmpty()) return@LaunchedEffect
        initialSettling = true
        try {
            var stableMs = 0
            var elapsed = 0
            while (elapsed < 3000) {
                if (userLeftBottom) return@LaunchedEffect
                val total = listState.layoutInfo.totalItemsCount
                if (total > 0) {
                    runCatching {
                        listState.scrollToItem(total - 1)
                    }.onFailure { e ->
                        android.util.Log.w("ChatScreen", "滚动失败（忽略）: ${e.message}")
                    }
                    // 已经不能再往下滚 = 真的在底部；保持 300ms 稳定再收手
                    stableMs = if (!listState.canScrollForward) stableMs + 50 else 0
                    if (stableMs >= 300) break
                } else {
                    // 列表还没布局完。这里**不能**记为「稳定」——否则 300ms 后
                    // 就以「已经在底部」为由退出，而实际上一次都没滚过。
                    stableMs = 0
                }
                kotlinx.coroutines.delay(50)
                elapsed += 50
            }
        } finally {
            initialSettling = false
        }
    }

    // 从后台切回前台时：刷新富消息状态，并重新贴到底部。
    //
    // 为什么需要单独处理：上面那个 LaunchedEffect 只在「消息数量 / 卡片高度
    // 变化」时触发。退到后台再回来，两者都没变，所以不会滚——用户看到的是
    // 停在原处，得手动滑。系统在后台期间还可能回收 WebView，导致富消息回到
    // 旧状态，所以顺便重新拉一次 state。
    var resumeTick by remember { mutableStateOf(0) }
    androidx.lifecycle.compose.LifecycleEventEffect(androidx.lifecycle.Lifecycle.Event.ON_RESUME) {
        vm.onScreenResumed()
        resumeTick++
    }
    LaunchedEffect(resumeTick) {
        if (resumeTick == 0) return@LaunchedEffect
        if (userLeftBottom) return@LaunchedEffect
        repeat(3) {
            val total = listState.layoutInfo.totalItemsCount
            if (total > 0) {
                runCatching {
                    listState.scrollToItem(total - 1)
                }.onFailure { e ->
                    android.util.Log.w("ChatScreen", "恢复时滚动失败（忽略）: ${e.message}")
                }
            }
            kotlinx.coroutines.delay(100)
        }
    }

    // 滑到最上面时自动往前翻一页。loadMore 自己会挡重复请求和「到头了」。
    //
    // 注意 `initialSettling`：刚进会话、还在贴底的时候，列表的第一项索引
    // 也可能是 0 或 1（因为视口还没稳定），这时触发 loadMore 会往前面插
    // 一页旧消息，把正在贴底的位置顶走——表现就是「进来以后停在了中间」。
    // 所以贴底那 1 秒内不触发，等稳定后再按用户滚动来。
    LaunchedEffect(listState) {
        snapshotFlow { listState.firstVisibleItemIndex }
            .collect { first ->
                if (!initialSettling && first <= 1) vm.loadMore()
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
            // 先问大小再读进内存：服务端允许 50MB，但一整张原图读成 ByteArray
            // 要占 1-2 倍内存，解码预览时更多。之前是直接 readBytes() 再用
            // runCatching 吞掉异常，大图会静默失败——用户点完选择器什么都不
            // 发生，也没有任何提示。
            val maxBytes = 50L * 1024 * 1024
            val size = withContext(Dispatchers.IO) {
                runCatching {
                    context.contentResolver.openAssetFileDescriptor(uri, "r")?.use { it.length }
                }.getOrNull() ?: -1L
            }
            if (size > maxBytes) {
                vm.reportError("图片太大（上限 50 MB）")
                return@launch
            }

            val bytes = withContext(Dispatchers.IO) {
                try {
                    context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                } catch (e: OutOfMemoryError) {
                    // 尺寸未知（有些 provider 不报 length）时兜底
                    null
                } catch (e: Exception) {
                    null
                }
            }

            if (bytes == null || bytes.isEmpty()) {
                vm.reportError("读取图片失败，可能是这张图太大")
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
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        // 群聊时顶栏可点，进群详情。私聊不给回调，点击无效。
                        modifier = if (onOpenGroupDetail != null) {
                            Modifier.clickable(onClick = onOpenGroupDetail)
                        } else {
                            Modifier
                        },
                    ) {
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
                // 输入区保持可用（见 InputBar 里对 enabled 的说明），
                // 真正拦截重复发送的是 send() 里的 sending 判断
                enabled = true,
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
                // 只在「一条消息都还没有」的时候显示加载中。
                //
                // 为什么加 messages.isEmpty()：每次进群都会重新拉历史
                // （见 ChatRoute 里的 LaunchedEffect）。如果只看 loading，
                // 重进群时会把已经渲染好的聊天记录整个换成「加载中…」，
                // 闪一下很难看——而且重进时那些消息其实立刻就能显示。
                state.loading && state.messages.isEmpty() -> {
                    Text(
                        "加载中…",
                        modifier = Modifier.align(Alignment.Center),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                state.error != null && state.messages.isEmpty() -> {
                    ErrorRetry(
                        message = state.error!!,
                        onRetry = vm::loadHistory,
                    )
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
                                // 从成员表里查发送者；查不到就是 null，界面用首字母兜底
                                sender = state.members[message.senderId],
                                // 群聊里别人的消息上方显示名字。私聊不用——顶上
                                // 已经写了对方是谁，每条都重复一遍太啰嗦。
                                showSenderName = isGroup && message.senderId != me.id,
                                onImageClick = { url -> viewingImageUrl = url },
                                onRichAction = { id, type, payload ->
                                    vm.onRichAction(id, type, payload)
                                },
                                // 只有**最新一条**富消息可交互，其余冻结。
                                //
                                // 为什么这样限制：一条聊天记录里可能有几十张卡片，
                                // 让它们全都能点是没意义的（用户不会去点昨天的待办清单），
                                // 而且每张都要维护 JS 状态、每次交互都要发请求。
                                //
                                // 冻结只是「不能点」，外观不变——用户不该觉得旧消息坏了。
                                frozen = message.id != latestRichId,
                                onMention = vm::appendMention,
                                // 卡片量出真实高度 → 让聊天页在底部时重新贴底
                                onRichHeightChanged = { richHeightsVersion++ },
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

            // 回到底部按钮。
            //
            // 只在「用户自己滑上去了」时出现：翻旧消息时，右下角有个入口
            // 可以一键回到最新，而不用一路往下滑。
            //
            // 为什么用 SmallFloatingActionButton 而不是普通 FAB：聊天页右下角
            // 紧挨着输入框，普通 FAB 太大，会压住最后一条消息。这里 40dp 正好。
            if (userLeftBottom && state.messages.isNotEmpty()) {
                SmallFloatingActionButton(
                    onClick = {
                        scope.launch {
                            val total = listState.layoutInfo.totalItemsCount
                            if (total > 0) {
                                runCatching { listState.scrollToItem(total - 1) }
                            }
                            // 回到底部了，按钮消失
                            userLeftBottom = false
                        }
                    },
                    containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                    contentColor = MaterialTheme.colorScheme.primary,
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .padding(end = 16.dp, bottom = 12.dp),
                ) {
                    Icon(
                        Icons.Default.KeyboardArrowDown,
                        contentDescription = "回到底部",
                    )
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
 * 一条消息，带头像。
 *
 * ## 布局（和 QQ/微信一致）
 *
 * ```text
 * 别人的消息                     自己的消息
 * ┌────┬──────────────┐              ┌──────────────┬────┐
 * │头像│ 气泡          │              │ 气泡          │头像│
 * └────┴──────────────┘              └──────────────┴────┘
 * ```
 *
 * ## 为什么头像是 36dp
 *
 * - 太小（24dp）认不出是谁，尤其是首字母头像
 * - 太大（48dp）比气泡还高，视觉重心跑到头像上去了
 * - 36dp 大约等于两行正文的高度，和气泡顶部对齐时看起来是「一体的」
 *
 * ## 群聊才显示名字
 *
 * 私聊的顶上已经写了「和谁在聊」，每条消息再重复一遍名字是噪音。
 * 群聊里必须显示——否则分不清谁说的。
 *
 * ## 头像查不到时
 *
 * `sender` 为 null 说明成员表还没加载完，或者这个人已经不是会话成员了。
 * 这时 [UserAvatar] 会画一个灰色的「?」圆圈。**不会因为查不到就不画**——
 * 留下空白会让气泡位置跳动，加载完又跳回来。
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MessageBubble(
    message: ChatMessageView,
    isMine: Boolean,
    sender: User?,
    showSenderName: Boolean,
    onImageClick: (String) -> Unit,
    onRichAction: (messageId: String, type: String, payload: Map<String, String>) -> Unit = { _, _, _ -> },
    frozen: Boolean = false,
    /** 长按对方头像时调用，用来 @ 人。 */
    onMention: (User) -> Unit = {},
    /**
     * 富消息的 WebView 量出真实高度时回调。
     *
     * 聊天页用它来「高度变化后重新贴底」——否则一进会话，卡片还是 200dp
     * 占位高度时滚到底，等真实高度到了就停在半路。
     */
    onRichHeightChanged: () -> Unit = {},
) {
    // 富消息的卡片自己有背景和圆角，不需要外面再套一层气泡。
    // 所以走独立的渲染分支，宽度也放宽（卡片里常有表格，280dp 太窄）。
    if (message.kind == "rich" && message.rich != null) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
            horizontalAlignment = if (isMine) Alignment.End else Alignment.Start,
        ) {
            if (showSenderName) {
                Text(
                    text = sender?.displayName ?: "未知用户",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 4.dp, bottom = 2.dp),
                )
            }
            RichMessageView(
                messageId = message.id,
                content = message.rich,
                state = message.richState,
                frozen = frozen,
                onAction = { type, payload ->
                    onRichAction(message.id, type, payload)
                },
                onHeightChanged = onRichHeightChanged,
            )
        }
        return
    }

    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = if (isMine) Arrangement.End else Arrangement.Start,
        verticalAlignment = Alignment.Top,
    ) {
        // 别人的头像在左边。
        //
        // 长按可以 @ 这个人（和 QQ 一致）。sender 为 null 时不挂手势——
        // 那说明成员表还没加载完或者这人已退群，@ 一个未知目标没有意义。
        if (!isMine) {
            UserAvatar(
                user = sender,
                size = 36.dp,
                modifier = if (sender != null) {
                    Modifier.combinedClickable(
                        onClick = {},
                        onLongClick = { onMention(sender) },
                    )
                } else {
                    Modifier
                },
            )
            Spacer(Modifier.width(8.dp))
        }

        Column(
            horizontalAlignment = if (isMine) Alignment.End else Alignment.Start,
            modifier = Modifier.widthIn(max = 280.dp),
        ) {
            // 群聊里显示发送者名字
            if (showSenderName) {
                Text(
                    text = sender?.displayName ?: "未知用户",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 4.dp, bottom = 2.dp),
                )
            }

            Box(
                modifier = Modifier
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

        // 自己的头像在右边
        if (isMine) {
            Spacer(Modifier.width(8.dp))
            UserAvatar(user = sender, size = 36.dp)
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
                // 发送期间**不**禁用：禁用会让输入框失焦、键盘收起，
                // 用户想连着说两句就得重新点一下输入框。重复发送由
                // ChatViewModel.send() 里的 `sending` 判断挡住。
                enabled = true,
            )
            Spacer(Modifier.width(8.dp))
            FilledIconButton(
                onClick = onSend,
                // 发送中不能再点（输入框本身保持可编辑）
                enabled = enabled && !sending && value.isNotBlank(),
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
