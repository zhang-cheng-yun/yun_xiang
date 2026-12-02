package com.example.chatapp.ui.login

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.example.chatapp.data.BaseUrl

// ----------------------------------------------------------------------
// 配色
//
// 不用主题的 Material3 紫，因为那套颜色偏「工具」气质。
// 这里用一组克制的墨色 + 一点冷蓝，接近纸张和墨的观感。
// ----------------------------------------------------------------------

/** 主文字色：接近墨黑，不是纯黑（纯黑在屏幕上太硬）。 */
private val InkBlack = Color(0xFF1A1A1A)

/** 次要文字：浅到几乎退到背景里，只做提示。 */
private val InkMuted = Color(0xFF9A9A9A)

/** 强调色：墨蓝。用在聚焦的下划线和按钮文字上。 */
private val InkBlue = Color(0xFF3D5A80)

/** 背景：近白。比纯白柔和一点，长时间看不刺眼。 */
private val PaperWhite = Color(0xFFFDFDFD)

/** 分隔线：极浅，只提供「有结构」的暗示。 */
private val HairLine = Color(0xFFE8E8E8)

/**
 * 登录 / 注册页。
 *
 * ## 视觉设计
 *
 * 目标是「简约而有哲思」：
 *
 * - **大量留白**：标题上方空屏高的 22%，底部空 25%
 * - **细线代替方框**：输入框只有一条下划线，聚焦时变墨蓝
 * - **文字按钮**：登录不用色块，用加宽字距的文字
 * - **去掉 Tab**：登录/注册用底部一行小字切换，不让它抢视觉重心
 *
 * 为什么不放装饰性元素（云、水纹、图标）：那些会变成「贴纸」。
 * 留白本身才是这里的意象。
 *
 * ## 一个界面两种模式
 *
 * 「登录」和「注册」的输入字段几乎一样（注册多一个显示名），
 * 分成两个页面会让用户来回跳。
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

    LaunchedEffect(state.success) {
        state.success?.let { success ->
            currentOnSuccess(success.token, success.userJson)
            vm.consumeSuccess()
        }
    }

    Surface(modifier = Modifier.fillMaxSize(), color = PaperWhite) {
        BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
            // 屏高存成普通变量。
            //
            // 不能直接在 Column 的 content 里用 maxHeight——Column 的 lambda
            // 是 ColumnScope 接收者，会遮蔽 BoxWithConstraintsScope，
            // 编译报「cannot be called with an implicit receiver」。
            val screenHeight = this.maxHeight

            // 顶部留白按屏高比例算，做「扉页」的感觉。
            // 固定 dp 在不同屏幕比例上会失衡（窄长屏显得挤）。
            val topSpace = screenHeight * 0.16f

            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 32.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Spacer(Modifier.height(topSpace))

                // ---------- 标题 ----------
                Text(
                    text = "云　乡",
                    fontSize = 34.sp,
                    lineHeight = 40.sp,
                    // 细字重 + 宽字距：这两点是「雅」的关键。
                    // 正常字重的标题看起来像 App 名字，细字重像书名。
                    fontWeight = FontWeight.Light,
                    letterSpacing = 6.sp,
                    color = InkBlack,
                )

                Spacer(Modifier.height(18.dp))

                // 副标题是一句问句。
                //
                // 排版上做了三件事：
                // 1. **分两行**——一句话放在一行会被挤成一条细线，
                //    分两行之后「飘荡的」和「该去往何方」之间有了停顿，
                //    读起来像真的在问。
                // 2. **行距放大到 1.75 倍**——问句需要呼吸，紧排会显得焦虑。
                // 3. **字距收窄到 1.5sp**——之前 3sp 适合短句，
                //    这句长，字距再宽就散了。
                Text(
                    text = "那些在旷野中飘荡的\n该去往何方？",
                    fontSize = 11.sp,
                    lineHeight = 19.sp,
                    letterSpacing = 1.5.sp,
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                    color = InkMuted,
                )

                Spacer(Modifier.height(screenHeight * 0.09f))

                // ---------- 输入 ----------
                UnderlineField(
                    value = state.handle,
                    onValueChange = vm::onHandleChange,
                    label = "用户名",
                    placeholder = "比如 alice",
                    enabled = !state.loading,
                    keyboardOptions = KeyboardOptions(
                        keyboardType = KeyboardType.Ascii,
                        imeAction = ImeAction.Next,
                    ),
                )

                if (state.mode == AuthMode.Register) {
                    Spacer(Modifier.height(28.dp))
                    UnderlineField(
                        value = state.displayName,
                        onValueChange = vm::onDisplayNameChange,
                        label = "显示名",
                        placeholder = "别人看到的名字，可留空",
                        enabled = !state.loading,
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Next),
                    )
                }

                Spacer(Modifier.height(28.dp))

                UnderlineField(
                    value = state.password,
                    onValueChange = vm::onPasswordChange,
                    label = "密码",
                    placeholder = "至少 8 个字符",
                    enabled = !state.loading,
                    password = true,
                    keyboardOptions = KeyboardOptions(
                        keyboardType = KeyboardType.Password,
                        imeAction = ImeAction.Done,
                    ),
                )

                // ---------- 错误 ----------
                if (state.error != null) {
                    Spacer(Modifier.height(20.dp))
                    Text(
                        text = state.error!!,
                        fontSize = 12.sp,
                        lineHeight = 18.sp,
                        color = Color(0xFFB3261E),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }

                Spacer(Modifier.height(34.dp))

                // ---------- 提交 ----------
                //
                // 不用 Button（色块）。用文字 + 撑开的点击区。
                // 视觉上它退到了背景里，但点得到。
                Text(
                    text = if (state.loading) "请稍候" else
                        if (state.mode == AuthMode.Login) "登　录" else "注　册",
                    fontSize = 14.sp,
                    letterSpacing = 4.sp,
                    fontWeight = FontWeight.Medium,
                    color = if (state.loading) InkMuted else InkBlue,
                    modifier = Modifier
                        .fillMaxWidth()
                        .clickable(enabled = !state.loading) { vm.submit() }
                        .padding(vertical = 16.dp),
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                )

                if (state.loading) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(16.dp),
                        strokeWidth = 1.5.dp,
                        color = InkBlue,
                    )
                }

                Spacer(Modifier.height(14.dp))

                // ---------- 模式切换 ----------
                Row(
                    horizontalArrangement = Arrangement.Center,
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        text = if (state.mode == AuthMode.Login) "还没有账号？" else "已经有账号？",
                        fontSize = 12.sp,
                        color = InkMuted,
                    )
                    Text(
                        text = if (state.mode == AuthMode.Login) "注册" else "登录",
                        fontSize = 12.sp,
                        color = InkBlue,
                        modifier = Modifier
                            .clickable(enabled = !state.loading) {
                                vm.switchMode(
                                    if (state.mode == AuthMode.Login) AuthMode.Register
                                    else AuthMode.Login,
                                )
                            }
                            .padding(horizontal = 6.dp, vertical = 8.dp),
                    )
                }

                Spacer(Modifier.height(screenHeight * 0.05f))

                // ---------- 服务器 ----------
                //
                // 排错时最有用的一行。用极小字号让它退到背景里，
                // 但必须保留可见的「修改」提示——
                //
                // 之前只留了地址本身，虽然还是可点的，但没有任何视觉
                // 暗示，用户会以为它只是状态文字，找不到改地址的入口。
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(
                        text = if (BaseUrl.isConfigured) BaseUrl.http else "未配置服务器",
                        fontSize = 10.sp,
                        fontFamily = FontFamily.Monospace,
                        color = InkMuted,
                    )
                    Text(
                        text = "修改",
                        fontSize = 10.sp,
                        letterSpacing = 1.sp,
                        color = InkBlue,
                        modifier = Modifier
                            .clickable { onOpenServerSettings() }
                            // 点击区域撑开，10sp 的字直接点很难点中
                            .padding(horizontal = 12.dp, vertical = 6.dp),
                    )
                }

                Spacer(Modifier.height(32.dp))
            }
        }
    }
}

/**
 * 下划线输入框。
 *
 * ## 为什么不用 OutlinedTextField
 *
 * 它的边框是「表单」的语言：一个矩形框把内容圈起来，视觉上很重。
 * 而这个页面要的是「一本书」的感觉——输入应该像在横线上写字，
 * 只有一条线，没有框。
 *
 * ## 为什么用 BasicTextField 而不是 TextField 的 colors 调透明
 *
 * `TextField` 即使把颜色调透明，仍保留最小高度（56dp）、内边距、
 * 以及 label 的浮动动画。要做出「标签在上、横线在下」的版式，
 * 自己拼更直接，也更省事。
 *
 * @param password true 时用圆点遮挡，并禁用输入法联想
 */
@Composable
private fun UnderlineField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    placeholder: String,
    enabled: Boolean = true,
    password: Boolean = false,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
) {
    // 用 interactionSource 拿聚焦状态，好让下划线变色
    val interaction = remember { MutableInteractionSource() }
    val focused by interaction.collectIsFocusedAsState()

    Column(modifier = Modifier.fillMaxWidth()) {
        Text(
            text = label,
            fontSize = 11.sp,
            letterSpacing = 1.sp,
            color = if (focused) InkBlue else InkMuted,
        )

        Spacer(Modifier.height(6.dp))

        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            enabled = enabled,
            singleLine = true,
            textStyle = TextStyle(
                fontSize = 16.sp,
                color = InkBlack,
            ),
            cursorBrush = SolidColor(InkBlue),
            interactionSource = interaction,
            keyboardOptions = keyboardOptions,
            visualTransformation = if (password) {
                PasswordVisualTransformation()
            } else {
                VisualTransformation.None
            },
            decorationBox = { inner ->
                if (value.isEmpty()) {
                    Text(
                        text = placeholder,
                        fontSize = 16.sp,
                        color = InkMuted.copy(alpha = 0.55f),
                    )
                }
                inner()
            },
            modifier = Modifier
                .fillMaxWidth()
                // 撑一点高度，让「横线上写字」有呼吸空间
                .padding(vertical = 6.dp),
        )

        // 下划线：1dp。聚焦时墨蓝，否则极浅灰。
        HorizontalDivider(
            thickness = if (focused) 1.5.dp else 1.dp,
            color = if (focused) InkBlue else HairLine,
        )
    }
}
