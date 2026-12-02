package com.example.chatapp.ui.server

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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.example.chatapp.data.BaseUrl

/**
 * 服务器地址设置。
 *
 * ## 为什么这个界面是必须的
 *
 * 服务器地址有四种可能形式，安装 App 时无法预先知道用户要连哪个：
 *
 * ```
 * 模拟器      http://10.0.2.2:8001
 * 局域网      http://192.168.1.12:8001
 * 直连 IPv6   http://[2409:xxxx:...:xxxx]:8001
 * 域名        http://chat.example.com:8001
 * ```
 *
 * 而且这些地址**会变**（IPv6 前缀变化、换 WiFi、换服务器设备）。
 * 硬编码的话每次都要重新打包安装。做成可配置之后，改一下就能用。
 *
 * ## IPv6 地址要加方括号
 *
 * ```
 * ❌ http://2001:db8::1:8001      URL 里的冒号有歧义，解析失败
 * ✅ http://[2001:db8::1]:8001    方括号告诉解析器「里面是地址」
 * ▶ 用域名就没有这个问题（chat.example.com 里没有冒号）
 * ```
 *
 * ## 端口必须带
 *
 * 服务监听 8001，不是标准的 80/443。所以地址里一定要写端口。
 *
 * @param isFirstRun true 表示首次启动（还没配过地址），这时候不显示「取消」
 */
@Composable
fun ServerScreen(
    vm: ServerViewModel,
    isFirstRun: Boolean,
    onDone: (String) -> Unit,
    onCancel: (() -> Unit)? = null,
) {
    // 系统返回键 = 取消。首次配置时 onCancel 是 null（没有上一页可回），这时不拦截。
    BackHandler(enabled = onCancel != null) { onCancel?.invoke() }

    val state by vm.state.collectAsStateWithLifecycle()

    LaunchedEffect(Unit) {
        vm.load()
    }

    Surface(modifier = Modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .imePadding()
                .padding(24.dp),
        ) {
            Spacer(Modifier.height(24.dp))

            Text(
                if (isFirstRun) "连接服务器" else "服务器设置",
                style = MaterialTheme.typography.headlineSmall,
                fontWeight = FontWeight.Bold,
            )

            Spacer(Modifier.height(8.dp))

            Text(
                if (isFirstRun) {
                    "这个 App 需要连到你自己的服务器。填入地址，第一次需要点「测试连接」确认能通。"
                } else {
                    "地址变了之后在这里改。改完需要重新登录。"
                },
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            Spacer(Modifier.height(20.dp))

            OutlinedTextField(
                value = state.input,
                onValueChange = vm::onInputChange,
                label = { Text("服务器地址") },
                placeholder = { Text("http://chat.example.com:8001") },
                singleLine = true,
                isError = state.validationError != null,
                supportingText = {
                    if (state.validationError != null) {
                        Text(state.validationError!!, color = MaterialTheme.colorScheme.error)
                    }
                },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                modifier = Modifier.fillMaxWidth(),
            )

            Spacer(Modifier.height(12.dp))

            // 测试 + 保存
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(
                    onClick = vm::test,
                    enabled = !state.testing && !state.saving,
                    modifier = Modifier.height(48.dp),
                ) {
                    if (state.testing) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(16.dp),
                            strokeWidth = 2.dp,
                        )
                        Spacer(Modifier.width(8.dp))
                        Text("测试中…")
                    } else {
                        Text("测试连接")
                    }
                }

                Button(
                    onClick = { vm.save { url -> onDone(url) } },
                    enabled = !state.saving && !state.testing,
                    modifier = Modifier.weight(1f).height(48.dp),
                ) {
                    if (state.saving) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(16.dp),
                            strokeWidth = 2.dp,
                            color = MaterialTheme.colorScheme.onPrimary,
                        )
                    } else {
                        Text("保存并使用")
                    }
                }
            }

            // 测试结果
            state.testResult?.let { result ->
                Spacer(Modifier.height(14.dp))
                ResultCard(result)
            }

            Spacer(Modifier.height(24.dp))

            // 常用地址
            Text(
                "常见地址",
                style = MaterialTheme.typography.labelLarge,
                fontWeight = FontWeight.Bold,
            )
            Spacer(Modifier.height(8.dp))

            QuickPick(
                title = "域名（推荐）",
                url = "http://chat.example.com:8001",
                hint = "你自己的域名。地址变了也不用改 App。手机用流量或 WiFi 都能连。",
                onClick = { vm.onInputChange("http://chat.example.com:8001") },
            )
            QuickPick(
                title = "直连 IPv6",
                url = "http://[2409:xxxx:xxxx:xxxx:xxxx:xxxx:xxxx:xxxx]:8001",
                hint = "不走域名，直接连 IP。地址要加方括号。前缀变了这个就失效。",
                onClick = {
                    vm.onInputChange("http://[2409:xxxx:xxxx:xxxx:xxxx:xxxx:xxxx:xxxx]:8001")
                },
            )
            QuickPick(
                title = "局域网",
                url = "http://192.168.1.11:8001",
                hint = "手机和树莓派在同一个 WiFi 下。换了网络就连不上。",
                onClick = { vm.onInputChange("http://192.168.1.11:8001") },
            )
            QuickPick(
                title = "模拟器",
                url = "http://10.0.2.2:8001",
                hint = "只在 Android 模拟器里有效。10.0.2.2 代表你电脑的 127.0.0.1。",
                onClick = { vm.onInputChange("http://10.0.2.2:8001") },
            )

            Spacer(Modifier.height(24.dp))

            if (!isFirstRun && onCancel != null) {
                TextButton(onClick = onCancel, modifier = Modifier.fillMaxWidth()) {
                    Text("取消")
                }
            }

            Spacer(Modifier.height(16.dp))

            Text(
                "当前生效：${if (BaseUrl.isConfigured) BaseUrl.http else "未配置"}",
                style = MaterialTheme.typography.bodySmall,
                fontFamily = FontFamily.Monospace,
                fontSize = 11.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
private fun ResultCard(result: TestResult) {
    val (bg, fg, icon) = when (result) {
        is TestResult.Success -> Triple(Color(0xFFE8F5E9), Color(0xFF1B5E20), "✓")
        is TestResult.Failure -> Triple(Color(0xFFFFEBEE), Color(0xFFB71C1C), "✗")
    }

    Surface(
        color = bg,
        shape = RoundedCornerShape(10.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(12.dp)) {
            Text(
                when (result) {
                    is TestResult.Success -> "$icon 连接成功（服务器版本 ${result.version}）"
                    is TestResult.Failure -> "$icon 连接失败"
                },
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Bold,
                color = fg,
            )
            if (result is TestResult.Failure) {
                Spacer(Modifier.height(6.dp))
                Text(
                    result.reason,
                    style = MaterialTheme.typography.bodySmall,
                    color = fg,
                )
            }
        }
    }
}

@Composable
private fun QuickPick(title: String, url: String, hint: String, onClick: () -> Unit) {
    Surface(
        shape = RoundedCornerShape(10.dp),
        tonalElevation = 1.dp,
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
    ) {
        Column(modifier = Modifier.padding(12.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    title,
                    style = MaterialTheme.typography.bodyMedium,
                    fontWeight = FontWeight.Medium,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = onClick) { Text("填入") }
            }
            Text(
                url,
                style = MaterialTheme.typography.bodySmall,
                fontFamily = FontFamily.Monospace,
                fontSize = 11.sp,
                color = MaterialTheme.colorScheme.primary,
            )
            Spacer(Modifier.height(4.dp))
            Text(
                hint,
                style = MaterialTheme.typography.bodySmall,
                fontSize = 11.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
