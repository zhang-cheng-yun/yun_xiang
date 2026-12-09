package com.example.chatapp.ui.theme

import androidx.compose.ui.graphics.Color

// ----------------------------------------------------------------------
// 全局配色：墨 + 纸
//
// 这套颜色和登录页一致。登录页是唯一「先定稿」的界面，其它页面向它看齐，
// 而不是反过来。
//
// 不用 Material 默认的紫，也不开动态取色（Android 12+ 会从壁纸里抓颜色，
// 一换壁纸整个 App 就变蓝或变粉，和「云乡」这个气质完全不搭）。
// ----------------------------------------------------------------------

/** 墨：主文字。接近黑但不是纯黑，纯黑在屏幕上太硬。 */
val Ink = Color(0xFF1A1A1A)

/** 淡墨：次要文字、说明。 */
val InkSoft = Color(0xFF5A5A5A)

/** 更淡：占位符、提示。 */
val InkMuted = Color(0xFF9A9A9A)

/** 墨蓝：唯一的强调色。用于选中、链接、自己的消息。 */
val InkBlue = Color(0xFF3D5A80)

/** 纸白：背景。略带暖调，长时间看不刺眼。 */
val Paper = Color(0xFFFDFDFD)

/** 纸的阴影面：分组、列表里的次要背景。 */
val PaperDim = Color(0xFFF5F4F1)

/** 细线：分隔线、边框。只提供「有结构」的暗示。 */
val HairLine = Color(0xFFE8E8E8)

/** 印章红：错误、危险操作。降低饱和，避免显得刺眼。 */
val Seal = Color(0xFF9E4B45)

/** 松绿：成功、在线。 */
val Pine = Color(0xFF4F6B5A)

// 深色模式：背景用近黑的墨，文字用偏暖的纸色
val InkDark = Color(0xFF141414)
val InkDarkSurface = Color(0xFF1F1F1F)
val InkDarkLine = Color(0xFF2E2E2E)
val PaperOnDark = Color(0xFFEDEAE4)
val InkMutedOnDark = Color(0xFF9C9C9C)
val InkBlueOnDark = Color(0xFF8FA9C6)
val SealOnDark = Color(0xFFC98780)
val PineOnDark = Color(0xFF7FA28C)
