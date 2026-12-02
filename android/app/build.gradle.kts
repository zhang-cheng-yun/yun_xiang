import java.io.FileInputStream
import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    // Kotlin 2.0 起，Compose 编译器是独立插件，必须显式应用
    alias(libs.plugins.kotlin.compose)
    // 给 @Serializable 的类生成序列化代码
    alias(libs.plugins.kotlin.serialization)
}

/**
 * 读 `keystore.properties` 里的签名配置。
 *
 * ## 为什么要单独一个文件，不直接写在 build.gradle.kts 里
 *
 * keystore 的密码写在构建脚本里，就意味着它在版本控制里。任何拿到源码的人
 * 都能给这个应用签名——然后发布一个「升级版」覆盖你的安装。
 *
 * 所以密码放 `keystore.properties`，那个文件加进 `.gitignore`。
 *
 * ## 文件不存在怎么办
 *
 * 返回 null，签名配置留空。这样别人 clone 了代码也能跑 `assembleDebug`，
 * 只是不能打 release 包——这比自己编一个假密码好。
 */
val keystoreProps: Properties? = run {
    val file = rootProject.file("keystore.properties")
    if (!file.exists()) return@run null
    Properties().apply {
        FileInputStream(file).use { load(it) }
    }
}

android {
    // 包名/命名空间。最终 APK 的 applicationId 会成为应用在系统里的唯一标识
    namespace = "com.example.chatapp"
    // 用哪个 Android 版本的 API 来编译（android.jar 的版本）
    compileSdk = 35

    defaultConfig {
        applicationId = "com.example.chatapp"
        // 最低支持到 Android 8.0（API 26）
        minSdk = 26
        targetSdk = 35
        versionCode = 2
        versionName = "0.2.0"
    }

    signingConfigs {
        if (keystoreProps != null) {
            create("release") {
                storeFile = file(keystoreProps.getProperty("storeFile"))
                storePassword = keystoreProps.getProperty("storePassword")
                keyAlias = keystoreProps.getProperty("keyAlias")
                keyPassword = keystoreProps.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            // 开启代码压缩和混淆。
            //
            // 效果：
            //   - APK 变小（去掉没用的代码 + 缩短类名）
            //   - 反编译后看不到业务逻辑名
            //
            // 代价：
            //   - 构建慢（要跑 R8）
            //   - 反射调用的东西可能被误删，proguard-rules.pro 里要逐一排除
            isMinifyEnabled = true
            // 去掉无用资源（图片、字符串）。和 minify 配合用。
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
            // 用 release 密钥签名。没有 keystore.properties 时这里是 null，
            // 打出来的包是未签名的，装不上——这是预期的。
            signingConfig = signingConfigs.findByName("release")
        }

        debug {
            // 调试包不混淆，方便看堆栈
            isMinifyEnabled = false
            // 加个后缀，可以和正式版同时装在一台手机上
            // 但 applicationIdSuffix 会改变包名，DataStore 的数据也不共享，
            // 所以这里不加，保持和 release 同包名（互斥安装）
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    buildFeatures {
        // 开启 Compose 支持
        compose = true
    }

    // 打包时排除一些不需要的文件，减小体积
    packaging {
        resources {
            excludes += setOf(
                "/META-INF/{AL2.0,LGPL2.1}",
                "/META-INF/DEPENDENCIES",
                "/META-INF/LICENSE*",
                "/META-INF/NOTICE*",
                "DebugProbesKt.bin",
                "kotlin-tooling-metadata.json",
            )
        }
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.activity.compose)

    // Compose BOM 统一管理下面所有 compose 库的版本
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.ui)
    implementation(libs.androidx.ui.graphics)
    implementation(libs.androidx.ui.tooling.preview)
    implementation(libs.androidx.material3)
    implementation(libs.androidx.material.icons.extended)
    implementation(libs.androidx.navigation.compose)

    implementation(libs.kotlinx.coroutines.android)

    // 网络：OkHttp 发 HTTP 和 WebSocket，kotlinx.serialization 解析 JSON
    implementation(libs.okhttp)
    implementation(libs.okhttp.logging)
    implementation(libs.kotlinx.serialization.json)

    // 本地存 token
    implementation(libs.androidx.datastore.preferences)

    // 图片加载
    implementation(libs.coil.compose)

    // 仅 debug 构建包含，用于 @Preview 渲染
    debugImplementation(libs.androidx.ui.tooling)
}
