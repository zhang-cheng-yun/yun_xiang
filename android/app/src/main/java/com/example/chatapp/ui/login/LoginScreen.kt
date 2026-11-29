package com.example.chatapp.ui.login

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.example.chatapp.data.BaseUrl

/**
 * 登录 / 注册页。
 *
 * ## 一个界面两种模式
 *
 * 「登录」和「注册」的输入字段几乎一样（注册多一个显示名），
 * 分成两个页面会让用户来回跳。用一个 TabRow 切换更顺。
 *
 * ## 注册后自动登录
 *
 * 服务端的 `/api/auth/register` 不返回 token（它只负责建账号）。
 * 所以注册成功后 LoginViewModel 会接着调一次 `/api/auth/login`。
 * 用户感觉是「点一次注册就进去了」。
 */
@Composable
fun LoginScreen(
    vm: LoginViewModel,
    onSuccess: (token: String, userJson: String) -> Unit,
    onOpenServerSettings: () -> Unit = {},
) {
    val state by vm.state.collectAsStateWithLifecycle()
    val currentOnSuccess by rememberUpdatedState(onSuccess)

    // 登录成功后交给上层保存
    LaunchedEffect(state.success) {
        state.success?.let { success ->
            currentOnSuccess(success.token, success.userJson)
            vm.consumeSuccess()
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Spacer(Modifier.height(72.dp))

        Text(
            // 和 strings.xml 的 app_name 保持一致。这里是硬编码而不是读
            // stringResource，因为这是 UI 里唯一需要它的地方，多绕一层
            // 反而容易忘改两边。
            text = "云乡",
            style = MaterialTheme.typography.headlineLarge,
            color = MaterialTheme.colorScheme.primary,
        )
        Spacer(Modifier.height(8.dp))
        Text(
            text = "人和 AI 一起聊天",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )

        Spacer(Modifier.height(40.dp))

        // 模式切换
        TabRow(
            selectedTabIndex = if (state.mode == AuthMode.Login) 0 else 1,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Tab(
                selected = state.mode == AuthMode.Login,
                onClick = { vm.switchMode(AuthMode.Login) },
                text = { Text("登录") },
            )
            Tab(
                selected = state.mode == AuthMode.Register,
                onClick = { vm.switchMode(AuthMode.Register) },
                text = { Text("注册") },
            )
        }

        Spacer(Modifier.height(24.dp))

        OutlinedTextField(
            value = state.handle,
            onValueChange = vm::onHandleChange,
            label = { Text("用户名") },
            placeholder = { Text("比如 alice") },
            singleLine = true,
            enabled = !state.loading,
            modifier = Modifier.fillMaxWidth(),
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Ascii,
                imeAction = ImeAction.Next,
            ),
        )

        Spacer(Modifier.height(12.dp))

        if (state.mode == AuthMode.Register) {
            OutlinedTextField(
                value = state.displayName,
                onValueChange = vm::onDisplayNameChange,
                label = { Text("显示名（可选）") },
                placeholder = { Text("别人看到的名字") },
                singleLine = true,
                enabled = !state.loading,
                modifier = Modifier.fillMaxWidth(),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Next),
            )
            Spacer(Modifier.height(12.dp))
        }

        OutlinedTextField(
            value = state.password,
            onValueChange = vm::onPasswordChange,
            label = { Text("密码") },
            placeholder = { Text("至少 8 个字符") },
            singleLine = true,
            enabled = !state.loading,
            visualTransformation = PasswordVisualTransformation(),
            modifier = Modifier.fillMaxWidth(),
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Password,
                imeAction = ImeAction.Done,
            ),
        )

        Spacer(Modifier.height(20.dp))

        Button(
            onClick = vm::submit,
            enabled = !state.loading,
            modifier = Modifier
                .fillMaxWidth()
                .height(48.dp),
        ) {
            if (state.loading) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(18.dp),
                        strokeWidth = 2.dp,
                        color = MaterialTheme.colorScheme.onPrimary,
                    )
                    Spacer(Modifier.size(10.dp))
                    Text("请稍候…")
                }
            } else {
                Text(if (state.mode == AuthMode.Login) "登录" else "注册并登录")
            }
        }

        // 错误提示
        if (state.error != null) {
            Spacer(Modifier.height(16.dp))
            Text(
                text = state.error!!,
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.fillMaxWidth(),
            )
        }

        Spacer(Modifier.height(32.dp))

        // 服务器地址：排错时最有用的一行。点一下能改。
        TextButton(onClick = onOpenServerSettings) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text(
                    text = "服务器：${if (BaseUrl.isConfigured) BaseUrl.http else "未配置"}",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    text = "点这里修改",
                    style = MaterialTheme.typography.bodySmall,
                    fontSize = 10.sp,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
        }

        Spacer(Modifier.height(32.dp))
    }
}
