pluginManagement {
    repositories {
        // 阿里云镜像放在最前面：实测官方 mavenCentral 只有 212KB/s、
        // plugin portal 只有 2KB/s，而阿里云对应仓库有 3~16MB/s。
        // Gradle 会按顺序找，命中就停，所以镜像在前能大幅加速。
        maven { url = uri("https://maven.aliyun.com/repository/gradle-plugin") }
        maven { url = uri("https://maven.aliyun.com/repository/google") }
        maven { url = uri("https://maven.aliyun.com/repository/public") }
        // 官方仓库保留作后备：万一镜像缺某个版本，还能从官方取到
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        maven { url = uri("https://maven.aliyun.com/repository/google") }
        maven { url = uri("https://maven.aliyun.com/repository/public") }
        google()
        mavenCentral()
    }
}

rootProject.name = "ChatApp"
include(":app")
