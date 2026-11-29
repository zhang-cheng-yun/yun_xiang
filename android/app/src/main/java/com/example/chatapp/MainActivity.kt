package com.example.chatapp

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import com.example.chatapp.ui.RootScreen
import com.example.chatapp.ui.theme.ChatAppTheme

/**
 * 应用的入口 Activity（由 AndroidManifest.xml 里的 intent-filter 指定为启动页）。
 *
 * 它在整个架构里的位置：
 *
 * ```
 * 用户点桌面图标
 *   → 系统查 AndroidManifest 找到 MAIN/LAUNCHER 的 Activity
 *   → 创建 MainActivity 实例并调用 onCreate()
 *   → setContent {} 把 Compose 界面树挂到窗口上
 *   → Compose 运行时负责测量、布局、绘制
 * ```
 *
 * 它只做一件事：把根 Composable 装进窗口。
 * 「根据登录状态显示哪个界面」的逻辑在 `ui/RootScreen.kt` 里。
 *
 * ## 为什么 Activity 这么薄
 *
 * Activity 有复杂的生命周期（旋转屏幕、切后台、被系统回收重建）。
 * 把业务逻辑放进去，每加一个功能都要考虑「重建时状态还在不在」。
 *
 * 现在 Activity 不持有任何状态，界面状态全在 ViewModel 里
 * （ViewModel 在配置变化时不会被销毁）。这样旋转屏幕不会丢数据，
 * 也不需要写 `onSaveInstanceState`。
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // 让内容延伸到状态栏和导航栏下方，配合界面的 padding 处理
        enableEdgeToEdge()
        setContent {
            ChatAppTheme {
                RootScreen()
            }
        }
    }
}
