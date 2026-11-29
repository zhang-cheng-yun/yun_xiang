// 顶层构建文件：只声明插件版本，不在这里写任何模块逻辑。
// 每个插件都用 apply false，表示"登记版本，但不在此模块应用"；
// 真正应用是在 app/build.gradle.kts 里。
plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.kotlin.android) apply false
    alias(libs.plugins.kotlin.compose) apply false
}
