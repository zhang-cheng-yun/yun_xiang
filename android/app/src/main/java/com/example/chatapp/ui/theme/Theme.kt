package com.example.chatapp.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

/**
 * 浅色主题：纸白底、墨色字、墨蓝强调。
 *
 * 每个字段的作用：
 *
 * - `primary` / `onPrimary`     按钮底色和上面的字（登录按钮、发送按钮）
 * - `primaryContainer`          自己的消息气泡底色
 * - `surfaceVariant`            别人的消息气泡、输入框底色
 * - `background` / `surface`    页面底色
 * - `outline`                   分隔线、边框
 * - `error`                     删除、退出、错误提示
 */
private val LightColors = lightColorScheme(
    primary = InkBlue,
    onPrimary = Paper,
    primaryContainer = Color(0xFFE9EDF3),
    onPrimaryContainer = Ink,
    secondary = InkSoft,
    onSecondary = Paper,
    secondaryContainer = Color(0xFFEDEFF2),
    onSecondaryContainer = InkBlue,
    tertiary = Seal,
    onTertiary = Paper,
    background = Paper,
    onBackground = Ink,
    surface = Paper,
    onSurface = Ink,
    surfaceVariant = PaperDim,
    onSurfaceVariant = InkSoft,
    surfaceTint = InkBlue,
    // M3 1.3 起，NavigationBar / BottomSheet / Card 用的是这几档「表面色」。
    // 不填的话它们会退回 Material 默认的淡紫（就是导航栏背景那一条紫色）。
    surfaceContainerLowest = Color(0xFFFFFFFF),
    surfaceContainerLow = Color(0xFFFAF9F7),
    surfaceContainer = Color(0xFFF3F2EF),
    surfaceContainerHigh = Color(0xFFEEEDEA),
    surfaceContainerHighest = Color(0xFFE9E8E4),
    outline = HairLine,
    outlineVariant = Color(0xFFEFEEEB),
    error = Seal,
    onError = Paper,
    errorContainer = Color(0xFFF6E9E7),
    onErrorContainer = Seal,
)

/**
 * 深色主题：墨底、纸色字。
 *
 * 没有用 Material 默认那种「深灰 + 亮紫」，而是把同一套关系翻转：
 * 背景接近墨，文字接近旧纸，强调色提亮一档保证可读。
 */
private val DarkColors = darkColorScheme(
    primary = InkBlueOnDark,
    onPrimary = InkDark,
    primaryContainer = Color(0xFF2A3441),
    onPrimaryContainer = PaperOnDark,
    secondary = InkMutedOnDark,
    onSecondary = InkDark,
    secondaryContainer = Color(0xFF2A2C2E),
    onSecondaryContainer = PaperOnDark,
    tertiary = SealOnDark,
    onTertiary = InkDark,
    background = InkDark,
    onBackground = PaperOnDark,
    surface = InkDark,
    onSurface = PaperOnDark,
    surfaceVariant = InkDarkSurface,
    onSurfaceVariant = InkMutedOnDark,
    surfaceTint = InkBlueOnDark,
    surfaceContainerLowest = Color(0xFF101010),
    surfaceContainerLow = Color(0xFF181818),
    surfaceContainer = Color(0xFF1D1D1D),
    surfaceContainerHigh = Color(0xFF232323),
    surfaceContainerHighest = Color(0xFF292929),
    outline = InkDarkLine,
    outlineVariant = Color(0xFF262626),
    error = SealOnDark,
    onError = InkDark,
    errorContainer = Color(0xFF3A2A28),
    onErrorContainer = Color(0xFFE8C4C0),
)

/**
 * 全局主题。
 *
 * 这里**不做**动态取色：Material You 会把系统壁纸的主色抽出来当 primary，
 * 结果是同一个 App 在不同手机上颜色完全不同，和登录页定下的墨色气质冲突。
 * 需要跟随壁纸的话，把 `dynamicColor` 逻辑加回来即可。
 */
@Composable
fun ChatAppTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    content: @Composable () -> Unit,
) {
    MaterialTheme(
        colorScheme = if (darkTheme) DarkColors else LightColors,
        typography = AppTypography,
        content = content,
    )
}
