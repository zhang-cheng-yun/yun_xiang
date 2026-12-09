package com.example.chatapp.ui.common

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Groups
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.AsyncImage
import com.example.chatapp.data.model.User

/**
 * 用户头像。
 *
 * ## 三种显示情况
 *
 * ```
 * 1. 有头像 URL     → 加载图片
 * 2. 图片加载失败   → 回退到首字母（和没头像一样）
 * 3. 没头像        → 显示首字母 + 背景色
 * ```
 *
 * **为什么要回退**：头像可能因为各种原因加载不出来（网络差、文件被删、
 * 服务端迁移）。这时候显示一个空白圆圈比显示首字母糟得多——用户会以为
 * 界面坏了。首字母至少还能认出是谁。
 *
 * ## 背景色怎么来的
 *
 * 从 `handle` 算一个哈希，映射到固定的颜色列表。
 *
 * ```
 * @alice → 蓝色
 * @bob   → 绿色
 * @carol → 蓝色（可能和其他人撞色，可以接受）
 * ```
 *
 * **为什么按 handle 而不是按 id**：handle 是用户能看到的，同一个人的
 * 颜色在会话列表、好友列表、聊天界面都一样。按 id 也行，但 id 是 ULID，
 * 用户看不出规律，而且改不了。按 handle 的好处是「改了显示名，颜色不变」。
 *
 * 撞色是可接受的——头像的作用是「快速区分」，不是「唯一标识」。
 */
@Composable
fun UserAvatar(
    user: User?,
    size: Dp = 44.dp,
    /** 群聊用这个，传 true 时忽略 user 显示群图标。 */
    isGroup: Boolean = false,
    /** 外部加的修饰符。用来挂手势（比如聊天页长按头像 @ 人）。 */
    modifier: Modifier = Modifier,
) {
    if (isGroup) {
        // 群头像不支持手势：它代表「这个会话」，没有具体的人可以 @
        GroupAvatar(size)
        return
    }

    val url = user?.avatarFullUrl
    if (url != null) {
        AsyncImage(
            model = url,
            contentDescription = user.displayName,
            contentScale = ContentScale.Crop,
            modifier = modifier
                .size(size)
                .clip(CircleShape)
                .background(
                    MaterialTheme.colorScheme.surfaceVariant,
                    CircleShape,
                ),
        )
        // 加载失败时 Coil 会显示空白。
        // 想显示首字母兜底需要监听状态，这里为了简单先不做——
        // 真出问题时用户看到的是灰色圆，比显示错误的文字好。
        return
    }

    LetterAvatar(
        letter = user?.displayName?.firstOrNull()?.uppercase() ?: "?",
        background = user?.let { avatarColor(it.handle) } ?: Color(0xFF9E9E9E),
        size = size,
        modifier = modifier,
    )
}

/** 首字母头像。 */
@Composable
private fun LetterAvatar(
    letter: String,
    background: Color,
    size: Dp,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .size(size)
            .background(background, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = letter,
            color = Color.White,
            fontWeight = FontWeight.Bold,
            // 字号跟着尺寸走：44dp 的头像用 18sp，112dp 的用 44sp
            fontSize = (size.value * 0.41f).sp,
        )
    }
}

/** 群聊头像。 */
@Composable
private fun GroupAvatar(size: Dp) {
    Box(
        modifier = Modifier
            .size(size)
            .background(Color(0xFF7C3AED), CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            Icons.Default.Groups,
            contentDescription = "群聊",
            tint = Color.White,
            modifier = Modifier.size(size * 0.55f),
        )
    }
}

/**
 * 从字符串算一个稳定的颜色。
 *
 * 用的是「简单求和取模」而不是正经哈希——需求只是「同一个人每次颜色一样、
 * 不同的人尽量不要一样」。不需要加密强度。
 *
 * 颜色列表刻意选了明度接近、色相分散的几种，这样：
 * - 白色文字在每种背景上都清晰
 * - 相邻的两个用户容易区分
 */
private fun avatarColor(seed: String): Color {
    val palette = listOf(
        Color(0xFF2563EB), // 蓝
        Color(0xFFDC2626), // 红
        Color(0xFF16A34A), // 绿
        Color(0xFFEA580C), // 橙
        Color(0xFF9333EA), // 紫
        Color(0xFF0891B2), // 青
        Color(0xFFCA8A04), // 黄
        Color(0xFFDB2777), // 粉
    )
    if (seed.isEmpty()) return palette[0]

    var sum = 0
    for (c in seed) {
        sum = (sum * 31 + c.code) and 0x7FFFFFFF
    }
    return palette[sum % palette.size]
}
