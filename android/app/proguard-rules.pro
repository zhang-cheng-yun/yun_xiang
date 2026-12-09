# ProGuard / R8 规则
#
# 只在 release 构建生效（`isMinifyEnabled = true`）。
# debug 构建不跑这个文件，所以调试时不用管它。
#
# ## 什么会被混淆
#
# R8 会做两件事：
#
# 1. **重命名**：`com.example.chatapp.ui.chat.ChatViewModel` → `a.b.c`
#    APK 变小，反编译后看不出业务逻辑
# 2. **删除**：去掉没有被调用到的代码
#
# ## 什么绝对不能混淆
#
# 靠**字符串反射**访问的东西。因为 R8 看不到反射的字符串，会把类名改了，
# 运行时按原名找不到就崩溃。

# ---------------------------------------------------------------------------
# kotlinx.serialization
# ---------------------------------------------------------------------------
#
# 这个库的核心机制是：编译期给每个 @Serializable 类生成一个「序列化器」，
# 运行时通过**类的伴生对象**找到它。
#
# R8 如果把伴生对象改名或删掉，反序列化就抛
# `SerializationException: Serializer for class ... is not found`。
#
# 这个库自带的 consumer rules 已经覆盖了大部分，这里再显式声明一遍更安全。
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.**

-keepclassmembers class kotlinx.serialization.json.** {
    *** Companion;
}
-keepclasseswithmembers class kotlinx.serialization.json.** {
    kotlinx.serialization.KSerializer serializer(...);
}

# 我们自己用 @Serializable 标注的类
-keep,includedescriptorclasses class com.example.chatapp.**$$serializer { *; }
-keepclassmembers class com.example.chatapp.** {
    *** Companion;
}
-keepclasseswithmembers class com.example.chatapp.** {
    kotlinx.serialization.KSerializer serializer(...);
}

# ---------------------------------------------------------------------------
# OkHttp
# ---------------------------------------------------------------------------
#
# OkHttp 在 Android 上会通过反射探测一些可选平台特性
# （Conscrypt、BouncyCastle、OpenJSSE）。找不到就用默认实现，
# 所以 R8 会报「missing class」警告。这些警告可以安全忽略。
-dontwarn okhttp3.**
-dontwarn okio.**
-dontwarn org.conscrypt.**
-dontwarn org.bouncycastle.**
-dontwarn org.openjsse.**

# ---------------------------------------------------------------------------
# Coil
# ---------------------------------------------------------------------------
#
# Coil 用 ServiceLoader 和反射发现图片解码器、网络 fetcher。
-dontwarn coil.**
-keep class coil.** { *; }

# ---------------------------------------------------------------------------
# Android 和 Compose 的基础保留
# ---------------------------------------------------------------------------
#
# 带这些注解的类会被系统或框架按名字反射调用，不能被改名。
-keepattributes Signature, *Annotation*, EnclosingMethod, Exceptions

# 枚举的 values() / valueOf() 是反射调用的
-keepclassmembers enum * {
    public static **[] values();
    public static ** valueOf(java.lang.String);
}

# Parcelable（如果以后用了）
-keepclassmembers class * implements android.os.Parcelable {
    public static final ** CREATOR;
}

# View 的构造函数会被 XML 布局反射调用（Compose 不用，但保险）
-keepclasseswithmembers class * {
    public <init>(android.content.Context, android.util.AttributeSet);
}

# ---------------------------------------------------------------------------
# 行号：保留，让崩溃堆栈能定位到源码行
# ---------------------------------------------------------------------------
#
# 如果改成 -dontobfuscate 或者删除这一行，崩溃日志里的行号会变成
# `Unknown Source`，完全没法排查。
-keepattributes SourceFile, LineNumberTable
# 但文件名本身可以隐藏（避免暴露源码文件名）
-renamesourcefileattribute SourceFile
