package com.example.chatapp.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Chat
import androidx.compose.material.icons.filled.People
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.example.chatapp.AppGraph
import com.example.chatapp.data.model.ConversationSummary
import com.example.chatapp.data.remote.str
import com.example.chatapp.ui.chat.ChatScreen
import com.example.chatapp.ui.chat.ChatViewModel
import com.example.chatapp.ui.conversations.ConversationListScreen
import com.example.chatapp.ui.conversations.ConversationListViewModel
import com.example.chatapp.ui.friends.FriendsScreen
import com.example.chatapp.ui.friends.FriendsViewModel
import com.example.chatapp.ui.group.CreateGroupScreen
import com.example.chatapp.ui.group.CreateGroupViewModel
import com.example.chatapp.ui.group.GroupDetailScreen
import com.example.chatapp.ui.group.GroupDetailViewModel
import com.example.chatapp.ui.login.LoginScreen
import com.example.chatapp.ui.login.LoginViewModel
import com.example.chatapp.ui.profile.ProfileScreen
import com.example.chatapp.ui.profile.ProfileViewModel
import com.example.chatapp.ui.server.ServerScreen
import com.example.chatapp.ui.server.ServerViewModel
import com.example.chatapp.ui.agents.AgentsScreen
import com.example.chatapp.ui.agents.AgentsViewModel
import com.example.chatapp.ui.settings.SettingsScreen
import com.example.chatapp.ui.settings.SettingsViewModel

/** 底部导航的三个页签。 */
private enum class Tab { Conversations, Friends, Settings }

/**
 * 设置 tab 内部的三个页面。
 *
 * ## 为什么需要它
 *
 * 设置 tab 不只是一个页面，它是一个入口，能进：
 *
 * ```
 * Main    ← 设置主页（资料 / 我的 agent / 偏好 / 授权 / 关于）
 *   ├─ Profile   我的资料（改显示名和头像）
 *   └─ Agents    我的 agent（创建 / 重置 token / 删除）
 * ```
 *
 * 这比引入完整的导航框架（Navigation Compose）简单：只有两个子页面，
 * 一个枚举加一个 `when` 就够。等页面多了再换。
 *
 * ## 为什么不用两个 boolean
 *
 * ```kotlin
 * var showProfile by remember { mutableStateOf(false) }
 * var showAgents by remember { mutableStateOf(false) }
 * ```
 *
 * 这样能表达出「两个都是 true」这种非法状态（虽然代码里不会这么写，
 * 但读代码的人要多想一步「会不会同时进两个页面」）。枚举只有一个值，
 * 天然互斥。
 */
private enum class SettingsPage { Main, Profile, Agents }

/**
 * 根界面：根据登录状态、当前页签、是否打开会话决定显示什么。
 *
 * ```
 * AppState.Loading                          → 加载指示
 * AppState.LoggedOut                        → 登录页
 * AppState.LoggedIn + 没打开会话 + 某个页签   → 对应页签（带底部导航）
 * AppState.LoggedIn + 打开了会话              → 聊天界面（全屏，隐藏底部导航）
 * ```
 *
 * ## 为什么聊天界面要隐藏底部导航
 *
 * 聊天需要最大的垂直空间（消息列表 + 输入框 + 键盘）。
 * 底部导航再占 80dp，能显示的消息就少了。而且聊天是一个「专注」的界面，
 * 用户要切页签应该先返回。
 *
 * ## 为什么用 `mutableStateOf` 而不是 Navigation Compose
 *
 * 现在只有一层跳转和三个页签。引入 Navigation 要写 NavHost、路由、
 * 参数序列化，代码量翻倍但收益为零。
 *
 * 等以后有「群详情页」等更深的层级时再引入。
 */
@Composable
fun RootScreen() {
    val appVm: AppViewModel = viewModel(
        factory = simpleFactory {
            AppViewModel(AppGraph.session, AppGraph.serverConfig, AppGraph.api)
        }
    )
    val appState by appVm.state.collectAsStateWithLifecycle()

    LaunchedEffect(Unit) {
        appVm.bootstrap()
    }

    when (val state = appState) {
        is AppState.Loading -> LoadingScreen()

        // 还没配服务器地址。首次安装时是这个状态。
        is AppState.ServerNeeded -> {
            val serverVm: ServerViewModel = viewModel(
                key = "server-first-run",
                factory = simpleFactory {
                    ServerViewModel(AppGraph.serverConfig, AppGraph.api)
                },
            )
            ServerScreen(
                vm = serverVm,
                isFirstRun = true,
                onDone = { url -> appVm.onServerConfigured(url) },
            )
        }

        is AppState.LoggedOut -> {
            var showServerSettings by remember { mutableStateOf(false) }

            if (showServerSettings) {
                val serverVm: ServerViewModel = viewModel(
                    key = "server-settings",
                    factory = simpleFactory {
                        ServerViewModel(AppGraph.serverConfig, AppGraph.api)
                    },
                )
                ServerScreen(
                    vm = serverVm,
                    isFirstRun = false,
                    onDone = { url -> appVm.onServerConfigured(url) },
                    onCancel = { showServerSettings = false },
                )
                return@RootScreen
            }

            val loginVm: LoginViewModel = viewModel(
                key = "login",
                factory = simpleFactory { LoginViewModel(AppGraph.api) },
            )
            LoginScreen(
                vm = loginVm,
                onSuccess = { token, userJson -> appVm.onLoggedIn(token, userJson) },
                onOpenServerSettings = { showServerSettings = true },
            )
        }

        is AppState.LoggedIn -> LoggedInRoot(state = state, appVm = appVm)
    }
}

@Composable
private fun LoggedInRoot(state: AppState.LoggedIn, appVm: AppViewModel) {
    // 旋转屏幕 / 切深色都会重建 Activity，`remember` 存的东西全丢：
    // 正在聊的会话被关掉、回到底部列表。`rememberSaveable` 走 Bundle，
    // 能扛住重建。
    var tab by rememberSaveable { mutableStateOf(Tab.Conversations) }
    var openConversation by remember { mutableStateOf<ConversationSummary?>(null) }
    /**
     * 正在看的会话 id。
     *
     * `ConversationSummary` 不是 Parcelable，存不进 Bundle，所以额外存 id：
     * 重建后等会话列表加载完，再按 id 把对象找回来（见下面的 LaunchedEffect）。
     */
    var openConversationId by rememberSaveable { mutableStateOf<String?>(null) }
    /** 是否在建群页。和 openConversation 一样是全屏页面。 */
    var showCreateGroup by rememberSaveable { mutableStateOf(false) }
    /** 是否在群详情页。从聊天顶栏进入，盖在聊天页上面。 */
    var showGroupDetail by rememberSaveable { mutableStateOf(false) }

    val onAuthFailed = remember(appVm) { { appVm.onAuthFailed() } }
    val socketStatus by appVm.socketStatus.collectAsStateWithLifecycle()

    val conversationsVm: ConversationListViewModel = viewModel(
        key = "conversations",
        factory = simpleFactory { ConversationListViewModel(AppGraph.api) },
    )
    LaunchedEffect(conversationsVm, onAuthFailed) {
        conversationsVm.onAuthFailed = onAuthFailed
    }

    // 重建之后把「刚才在看的会话」找回来。
    //
    // 只存了 id（对象存不进 Bundle）。列表还没加载完时这里会拿到空列表，
    // 等列表到了 LaunchedEffect 会因为 key 变化再跑一次。
    val conversationsState by conversationsVm.state.collectAsStateWithLifecycle()
    LaunchedEffect(openConversationId, conversationsState.conversations) {
        if (openConversation == null) {
            val id = openConversationId ?: return@LaunchedEffect
            conversationsState.conversations.firstOrNull { it.id == id }?.let {
                openConversation = it
            }
        }
    }

    val friendsVm: FriendsViewModel = viewModel(
        key = "friends",
        factory = simpleFactory { FriendsViewModel(AppGraph.api, onAuthFailed) },
    )

    // 好友页建好私聊后跳到聊天
    val openConv by rememberUpdatedState<(ConversationSummary) -> Unit> { conv ->
        openConversation = conv
        openConversationId = conv.id
    }
    LaunchedEffect(friendsVm, openConv) {
        friendsVm.onOpenConversation = openConv
    }

    // 实时事件：会话列表刷新「最后一条消息」和未读数
    LaunchedEffect(conversationsVm, appVm) {
        appVm.events.collect { event ->
            when (event.str("type")) {
                "message.created" -> conversationsVm.refresh()
                // 群名改了要刷新列表，否则列表上还是旧名字
                "conversation.renamed" -> conversationsVm.refresh()
                // 成员变化影响「群成员 N 人」和成员头像
                "member.joined", "member.left" -> conversationsVm.refresh()
            }
        }
    }

    val current = openConversation
    if (current != null) {
        // 群详情页：从聊天顶栏进来，盖在聊天页上面。
        //
        // 为什么盖在聊天页而不是替换：从群详情返回时要回到聊天页，
        // 保持 openConversation 不变就够了。
        if (showGroupDetail && current.isGroup) {
            val groupDetailVm: GroupDetailViewModel = viewModel(
                key = "groupDetail-${current.id}",
                factory = simpleFactory {
                    GroupDetailViewModel(
                        conversationId = current.id,
                        api = AppGraph.api,
                        myUserId = state.user.id,
                        onAuthFailed = onAuthFailed,
                    )
                },
            )
            GroupDetailScreen(
                vm = groupDetailVm,
                onBack = { showGroupDetail = false },
                onLeaveDone = {
                    // 退群或解散后不能再留在聊天页
                    showGroupDetail = false
                    openConversation = null
                    openConversationId = null
                    conversationsVm.refresh()
                },
            )
            return
        }

        // 聊天界面全屏，不带底部导航
        ChatRoute(
            conversation = current,
            me = state.user,
            appVm = appVm,
            onAuthFailed = onAuthFailed,
            onBack = {
                openConversation = null
                openConversationId = null
                conversationsVm.refresh()
            },
            onOpenGroupDetail = if (current.isGroup) {
                { showGroupDetail = true }
            } else {
                null
            },
        )
        return
    }

    // 建群页也全屏。
    //
    // 建完之后不返回列表让用户自己找，而是直接构造一个 ConversationSummary
    // 跳进新群——刚建的群一定在列表最上面，但让用户多点一次没意义。
    if (showCreateGroup) {
        val groupVm: CreateGroupViewModel = viewModel(
            key = "createGroup",
            factory = simpleFactory {
                CreateGroupViewModel(api = AppGraph.api, onAuthFailed = onAuthFailed)
            },
        )
        CreateGroupScreen(
            vm = groupVm,
            onBack = { showCreateGroup = false },
            onCreated = { id, title ->
                showCreateGroup = false
                conversationsVm.refresh()
                openConversationId = id
                // 构造一个最小 summary。刚建的群没有历史消息、未读为 0、
                // 自己是 owner——这些字段不影响聊天界面，进群后会拉到真的数据。
                openConversation = ConversationSummary(
                    id = id,
                    kind = "group",
                    title = title,
                    displayTitle = title,
                    peer = null,
                    lastMessageText = null,
                    lastMessageSeq = 0,
                    unreadCount = 0,
                    myRole = "owner",
                )
            },
        )
        return
    }

    // 用 Column + NavigationBar 而不是 Scaffold：
    // 三个内层 Screen 各自都有 Scaffold（带 TopAppBar），再套一层 Scaffold
    // 会产生两层 padding，界面会多出空白。
    Column(modifier = Modifier.fillMaxSize()) {
        Box(modifier = Modifier.weight(1f)) {
            when (tab) {
                Tab.Conversations -> ConversationListScreen(
                    vm = conversationsVm,
                    me = state.user,
                    onLogout = { appVm.logout() },
                    onOpenConversation = { conv ->
                        openConversation = conv
                        openConversationId = conv.id
                    },
                    onCreateGroup = { showCreateGroup = true },
                )

                Tab.Friends -> FriendsScreen(vm = friendsVm)

                Tab.Settings -> {
                    // 设置 tab 内部有三个页面，用一个枚举切换。
                    //
                    // 为什么不用两个 boolean（showProfile / showAgents）：
                    // 那样可能出现「两个都是 true」的非法状态，还得额外防。
                    // 枚举天然只有三种状态，不可能同时进两个页面。
                    var page by remember { mutableStateOf(SettingsPage.Main) }

                    when (page) {
                        SettingsPage.Profile -> {
                            val profileVm: ProfileViewModel = viewModel(
                                key = "profile",
                                factory = simpleFactory {
                                    ProfileViewModel(
                                        api = AppGraph.api,
                                        onAuthFailed = onAuthFailed,
                                        onProfileUpdated = { user -> appVm.updateUser(user) },
                                    )
                                },
                            )
                            ProfileScreen(vm = profileVm, onBack = { page = SettingsPage.Main })
                        }

                        SettingsPage.Agents -> {
                            val agentsVm: AgentsViewModel = viewModel(
                                key = "agents",
                                factory = simpleFactory {
                                    AgentsViewModel(
                                        api = AppGraph.api,
                                        onAuthFailed = onAuthFailed,
                                    )
                                },
                            )
                            AgentsScreen(
                                onBack = { page = SettingsPage.Main },
                                vm = agentsVm,
                            )
                        }

                        SettingsPage.Main -> {
                            val settingsVm: SettingsViewModel = viewModel(
                                key = "settings",
                                factory = simpleFactory {
                                    SettingsViewModel(AppGraph.api, onAuthFailed)
                                },
                            )
                            SettingsScreen(
                                vm = settingsVm,
                                meLabel = state.user.label,
                                socketStatus = socketStatus,
                                onLogout = { appVm.logout() },
                                onEditProfile = { page = SettingsPage.Profile },
                                onManageAgents = { page = SettingsPage.Agents },
                            )
                        }
                    }
                }
            }
        }

        NavigationBar {
            NavigationBarItem(
                selected = tab == Tab.Conversations,
                onClick = { tab = Tab.Conversations },
                icon = { Icon(Icons.AutoMirrored.Filled.Chat, contentDescription = null) },
                label = { Text("会话") },
            )
            NavigationBarItem(
                selected = tab == Tab.Friends,
                onClick = { tab = Tab.Friends },
                icon = { Icon(Icons.Default.People, contentDescription = null) },
                label = { Text("好友") },
            )
            NavigationBarItem(
                selected = tab == Tab.Settings,
                onClick = { tab = Tab.Settings },
                icon = { Icon(Icons.Default.Settings, contentDescription = null) },
                label = { Text("设置") },
            )
        }
    }
}

/**
 * 聊天路由。
 *
 * 单独抽出来是因为它要创建 `ChatViewModel` 并处理「离开时清理」的副作用。
 * 放在 `LoggedInRoot` 里会让那个函数变得很长。
 */
@Composable
private fun ChatRoute(
    conversation: ConversationSummary,
    me: com.example.chatapp.data.model.User,
    appVm: AppViewModel,
    onAuthFailed: () -> Unit,
    onBack: () -> Unit,
    /** 点顶栏进群详情。私聊传 null。 */
    onOpenGroupDetail: (() -> Unit)? = null,
) {
    val chatVm: ChatViewModel = viewModel(
        key = "chat-${conversation.id}",
        factory = simpleFactory {
            ChatViewModel(
                conversationId = conversation.id,
                title = conversation.displayTitle,
                me = me,
                api = AppGraph.api,
                events = appVm.events,
                resync = appVm.resync,
                onAuthFailed = onAuthFailed,
            )
        },
    )

    // 把「发 typing」注入进去（ChatViewModel 不直接依赖 AppViewModel）
    val typingSender by rememberUpdatedState<(String) -> Unit> { id -> appVm.sendTyping(id) }
    LaunchedEffect(chatVm, typingSender) {
        chatVm.onTyping = typingSender
    }

    // 每次「进入这个群」都重新订阅实时事件 + 拉一次历史。
    //
    // 为什么不在 ChatViewModel.init 里做：`viewModel(key = "chat-{id}")` 会
    // 缓存实例。退出群聊时界面移除了，但 ViewModel 还活着；重进时拿到的是
    // 同一个实例，init 不会再跑，于是看到的是上次的旧数据。
    //
    // 最典型的症状：在群里勾了几个富消息选项，退出群聊再进来，勾选全没了；
    // 但退出整个 App 再进又是对的（进程死了 ViewModel 也没了）。
    //
    // 订阅也不能留在 init：否则离开会话后还在后台收消息、上报已读，
    // 未读数就再也不会涨。onEnter 订阅，onLeave（下面的 DisposableEffect）退订。
    LaunchedEffect(chatVm) {
        chatVm.onEnter()
    }

    DisposableEffect(chatVm) {
        onDispose { chatVm.onLeave() }
    }

    ChatScreen(
        vm = chatVm,
        me = me,
        onBack = onBack,
        peer = conversation.peer,
        isGroup = conversation.isGroup,
        onOpenGroupDetail = onOpenGroupDetail,
    )
}

@Composable
private fun LoadingScreen() {
    Surface(modifier = Modifier.fillMaxSize()) {
        Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                CircularProgressIndicator()
                Spacer(Modifier.height(16.dp))
                Text(
                    "正在启动…",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

/**
 * 把 lambda 包成 `ViewModelProvider.Factory`。
 *
 * 系统的默认工厂只能创建无参构造的 ViewModel。我们的 ViewModel 都要传
 * `ChatApi` 之类的依赖，所以要自己写工厂。这个辅助函数省掉重复的样板。
 */
private fun <T : androidx.lifecycle.ViewModel> simpleFactory(
    create: () -> T,
): androidx.lifecycle.ViewModelProvider.Factory =
    object : androidx.lifecycle.ViewModelProvider.Factory {
        @Suppress("UNCHECKED_CAST")
        override fun <VM : androidx.lifecycle.ViewModel> create(modelClass: Class<VM>): VM =
            create() as VM
    }
