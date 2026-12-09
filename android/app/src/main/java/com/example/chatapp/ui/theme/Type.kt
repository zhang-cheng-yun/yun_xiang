package com.example.chatapp.ui.theme

import androidx.compose.material3.Typography
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

// ----------------------------------------------------------------------
// 字体
//
// 中文界面里，标题用衬线（宋/明体的观感），正文用无衬线（黑体）。
//
// 为什么这么做：
// - 衬线字带「书页」的观感，和云乡的气质一致；但整屏衬线会显得旧、可读性
//   也差，所以只给标题和数字用。
// - Android 系统自带衬线字体（FontFamily.Serif，中文回落到 Noto Serif CJK），
//   不需要往包里塞字体文件，安装包不会变大。
// ----------------------------------------------------------------------

val Serif = FontFamily.Serif

/** 大标题：登录页的「云 乡」那种，字距拉开。 */
val DisplaySerif = TextStyle(
    fontFamily = Serif,
    fontWeight = FontWeight.Normal,
    fontSize = 34.sp,
    lineHeight = 44.sp,
    letterSpacing = 8.sp,
)

/** 页面标题：会话、好友、设置。 */
val TitleSerif = TextStyle(
    fontFamily = Serif,
    fontWeight = FontWeight.Normal,
    fontSize = 22.sp,
    lineHeight = 30.sp,
    letterSpacing = 2.sp,
)

/** 小节标题：群名、卡片标题。 */
val HeadingSerif = TextStyle(
    fontFamily = Serif,
    fontWeight = FontWeight.Medium,
    fontSize = 17.sp,
    lineHeight = 24.sp,
    letterSpacing = 0.5.sp,
)

/** 正文：消息、列表副标题。 */
val BodySans = TextStyle(
    fontFamily = FontFamily.Default,
    fontWeight = FontWeight.Normal,
    fontSize = 15.sp,
    lineHeight = 23.sp,
    letterSpacing = 0.2.sp,
)

/** 说明文字：更小、更淡。 */
val CaptionSans = TextStyle(
    fontFamily = FontFamily.Default,
    fontWeight = FontWeight.Normal,
    fontSize = 12.sp,
    lineHeight = 18.sp,
    letterSpacing = 0.3.sp,
)

val AppTypography = Typography(
    displayLarge = DisplaySerif,
    displayMedium = DisplaySerif,
    headlineLarge = TitleSerif,
    headlineMedium = TitleSerif,
    headlineSmall = HeadingSerif,
    titleLarge = TitleSerif,
    titleMedium = HeadingSerif,
    titleSmall = HeadingSerif,
    bodyLarge = BodySans,
    bodyMedium = BodySans,
    bodySmall = CaptionSans,
    labelLarge = BodySans,
    labelMedium = CaptionSans,
    labelSmall = CaptionSans,
)
