package com.example.chatapp.ui.profile

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Person
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import coil.compose.AsyncImage
import com.example.chatapp.data.BaseUrl
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * 编辑个人资料。
 *
 * ## 能改什么
 *
 * - **显示名**：随便改，允许重复（别人的显示名也可以是同一个）
 * - **头像**：从相册选一张，或者删除
 *
 * ## 不能改什么
 *
 * **用户名（handle）不能改。** 它是登录凭据，也是别人找你的唯一标识。
 * 改了会导致所有 `@旧名字` 失效、好友列表里的引用对不上。
 *
 * ## 头像预览的逻辑
 *
 * 三种情况显示不同内容：
 *
 * ```
 * 选了新图（还没保存）→ 显示本地图片
 * 点了删除           → 显示默认图标
 * 没改过             → 显示服务器上的头像（如果有）
 * ```
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ProfileScreen(
    vm: ProfileViewModel,
    onBack: () -> Unit,
) {
    // 系统返回键 = 返回上一页。
    //
    // MainActivity 是单 Activity，没有 Fragment 回退栈。不接管的话
    // 按返回键会直接退出 App，和微信/QQ 的「返回上一级」习惯不一致。
    // 页面里的 AlertDialog 自带返回键处理（关对话框），所以这里
    // 只在没有对话框时被触发。
    BackHandler { onBack() }

    val state by vm.state.collectAsStateWithLifecycle()
    val snackbar = remember { SnackbarHostState() }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    LaunchedEffect(Unit) {
        vm.load()
    }

    LaunchedEffect(state.notice) {
        state.notice?.let {
            snackbar.showSnackbar(it)
            vm.clearNotice()
        }
    }

    LaunchedEffect(state.error) {
        state.error?.let {
            snackbar.showSnackbar(it)
            vm.clearError()
        }
    }

    /** 选头像。和聊天里的图片选择用的是同一个系统选择器，不需要权限。 */
    val pickAvatar = rememberLauncherForActivityResult(
        ActivityResultContracts.PickVisualMedia()
    ) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult

        scope.launch {
            val bytes = withContext(Dispatchers.IO) {
                runCatching {
                    context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                }.getOrNull()
            }
            if (bytes == null || bytes.isEmpty()) return@launch

            val contentType = context.contentResolver.getType(uri) ?: "image/jpeg"
            val ext = when {
                contentType.contains("png") -> "png"
                contentType.contains("gif") -> "gif"
                contentType.contains("webp") -> "webp"
                else -> "jpg"
            }
            vm.onAvatarPicked(bytes, contentType, "avatar-${System.currentTimeMillis()}.$ext")
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("编辑资料") },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "返回")
                    }
                },
                actions = {
                    if (state.hasChanges) {
                        TextButton(
                            onClick = vm::save,
                            enabled = !state.saving && !state.uploading,
                        ) {
                            if (state.saving || state.uploading) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(16.dp),
                                    strokeWidth = 2.dp,
                                )
                            } else {
                                Text("保存", fontWeight = FontWeight.Bold)
                            }
                        }
                    }
                },
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        if (state.loading) {
            Box(Modifier.fillMaxSize().padding(padding), contentAlignment = Alignment.Center) {
                CircularProgressIndicator()
            }
            return@Scaffold
        }

        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .imePadding()
                .padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            // ---------------- 头像 ----------------
            AvatarPreview(
                bytes = state.pendingAvatarBytes,
                serverUrl = state.user?.avatarUrl?.let { BaseUrl.absolute(it) },
                deleted = state.clearAvatar,
                uploading = state.uploading,
            )

            Spacer(Modifier.height(12.dp))

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = {
                        pickAvatar.launch(
                            PickVisualMediaRequest(
                                ActivityResultContracts.PickVisualMedia.ImageOnly
                            )
                        )
                    },
                    enabled = !state.saving && !state.uploading,
                ) {
                    Text(if (state.user?.avatarUrl == null) "选择头像" else "换一张")
                }

                val canDelete = (state.user?.avatarUrl != null || state.pendingAvatarBytes != null)
                    && !state.clearAvatar
                if (canDelete) {
                    TextButton(
                        onClick = vm::onClearAvatar,
                        enabled = !state.saving && !state.uploading,
                    ) {
                        Text("删除", color = MaterialTheme.colorScheme.error)
                    }
                }
            }

            if (state.avatarChanged) {
                TextButton(onClick = vm::onRevertAvatar) {
                    Text("撤销头像改动", fontSize = 12.sp)
                }
            }

            Spacer(Modifier.height(24.dp))

            // ---------------- 显示名 ----------------
            OutlinedTextField(
                value = state.displayNameInput,
                onValueChange = vm::onDisplayNameChange,
                label = { Text("显示名") },
                singleLine = true,
                supportingText = {
                    Text(
                        "别人看到的名字。可以重复，可以随时改。",
                        fontSize = 11.sp,
                    )
                },
                modifier = Modifier.fillMaxWidth(),
            )

            Spacer(Modifier.height(8.dp))

            // 用户名（只读）
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "用户名",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.width(64.dp),
                )
                Text(
                    "@${state.user?.handle ?: ""}",
                    style = MaterialTheme.typography.bodyMedium,
                    fontFamily = FontFamily.Monospace,
                    color = MaterialTheme.colorScheme.onSurface,
                )
            }
            Spacer(Modifier.height(4.dp))
            Text(
                "用户名是登录和找人的标识，不能改。要换的话只能注册新账号。",
                style = MaterialTheme.typography.bodySmall,
                fontSize = 11.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.fillMaxWidth(),
            )

            Spacer(Modifier.height(24.dp))

            // 保存按钮（底部再放一个，长页面不用滚回顶部）
            if (state.hasChanges) {
                androidx.compose.material3.Button(
                    onClick = vm::save,
                    enabled = !state.saving && !state.uploading,
                    modifier = Modifier.fillMaxWidth().height(48.dp),
                ) {
                    if (state.saving || state.uploading) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(18.dp),
                            strokeWidth = 2.dp,
                            color = MaterialTheme.colorScheme.onPrimary,
                        )
                        Spacer(Modifier.width(8.dp))
                        Text(if (state.uploading) "上传头像…" else "保存中…")
                    } else {
                        Text("保存")
                    }
                }
            }

            Spacer(Modifier.height(32.dp))
        }
    }
}

/**
 * 头像预览。
 *
 * 三种状态互斥：
 * - 有新选的图 → 显示本地图片
 * - 点了删除   → 显示默认图标
 * - 都没改     → 显示服务器上的头像，没有就显示默认图标
 */
@Composable
private fun AvatarPreview(
    bytes: ByteArray?,
    serverUrl: String?,
    deleted: Boolean,
    uploading: Boolean,
) {
    Box(
        modifier = Modifier.size(112.dp),
        contentAlignment = Alignment.Center,
    ) {
        when {
            bytes != null -> {
                AsyncImage(
                    model = bytes,
                    contentDescription = "新头像预览",
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.size(112.dp).background(
                        MaterialTheme.colorScheme.surfaceVariant,
                        CircleShape,
                    ),
                )
            }

            deleted || serverUrl == null -> {
                Box(
                    modifier = Modifier
                        .size(112.dp)
                        .background(MaterialTheme.colorScheme.surfaceVariant, CircleShape),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        Icons.Default.Person,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(56.dp),
                    )
                }
            }

            else -> {
                AsyncImage(
                    model = serverUrl,
                    contentDescription = "当前头像",
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.size(112.dp).background(
                        MaterialTheme.colorScheme.surfaceVariant,
                        CircleShape,
                    ),
                )
            }
        }

        if (uploading) {
            Box(
                modifier = Modifier
                    .size(112.dp)
                    .background(Color.Black.copy(alpha = 0.4f), CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                CircularProgressIndicator(
                    modifier = Modifier.size(32.dp),
                    strokeWidth = 3.dp,
                    color = Color.White,
                )
            }
        }
    }
}
