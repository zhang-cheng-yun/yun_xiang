# ChatApp — chat-platform 的 Android 客户端

Kotlin + Jetpack Compose，单模块，Material 3。

**这个 App 自己不能单独工作**：需要先跑起同一仓库 `rust/` 目录下的服务端
（HTTP + WebSocket），在登录页填它的地址。

> 这个目录（`android/`）是 [chat-platform](../README.md) 仓库的一部分。
> 它有一套独立的 Gradle 构建，和后端的 Cargo 构建互不影响。

## 能做什么

- 注册 / 登录 / 改资料（显示名、头像）
- 私聊、群聊（建群、邀请、踢人、转让群主、解散）
- 好友：申请、同意、删除、从好友发起私聊
- 图片消息（相册选择、上传、点开大图）
- 富消息：AI 发的卡片，用受限 HTML/CSS 渲染，支持清单/按钮/表单等交互
- 长按头像 `@` 人、未读数、已读位置、断线重连、历史分页
- 服务器地址可在 App 里改（不写死）

## 构建

需要 **JDK 17** 和 **Android SDK 35**。

```bash
# Windows
.\gradlew.bat assembleRelease
# Linux / macOS
./gradlew assembleRelease
```

产物在 `app/build/outputs/apk/release/app-release.apk`。

**签名**：release 构建会读根目录的 `keystore.properties`（`storeFile` /
`storePassword` / `keyAlias` / `keyPassword`）。**这个文件不在版本库里**，
没有它也能构建，只是产出未签名的 APK（装不上真机，但能用于调试）。
想自己发版就在本地建一个，并保证 `*.jks` 和它都在 `.gitignore` 里（已经配好）。

`local.properties`（SDK 路径）同理，由 Android Studio 自动生成，不入库。

## 连到你的服务器

装好后在登录页填地址，例如：

```
http://192.168.1.x:8001      同一局域网
http://chat.example.com:8001 域名（推荐，地址变了不用改 App）
```

模拟器连宿主机用 `10.0.2.2`（`10.0.2.2:8001`）。

> 后端默认只监听 `127.0.0.1`。要让手机连上，服务端得设
> `CHAT_HOST=::`（双栈）或 `0.0.0.0`，并且防火墙放行端口。

## 代码结构

```
app/src/main/java/com/example/chatapp/
├── data/
│   ├── model/      JSON 模型与解析（Message、ConversationSummary…）
│   └── remote/     ChatApi（HTTP）、ChatSocket（WS）、HttpClient、runApi、ErrorText
├── ui/
│   ├── common/     跨页面复用：UserAvatar、Dialogs、StateViews
│   ├── chat/       聊天页 + ChatViewModel（最大的一对）
│   ├── conversations/ 会话列表
│   ├── group/      建群、群详情
│   ├── friends/    好友
│   ├── agents/     AI agent 管理
│   ├── settings/   偏好与授权
│   ├── profile/    个人资料
│   ├── login/      登录注册
│   ├── server/     服务器地址配置
│   └── rich/       富消息渲染（WebView + 注入的 polyfill JS/CSS）
├── MainActivity.kt
└── ChatApplication.kt   手写依赖注入（4 个对象）
```

状态用 `MutableStateFlow` + `viewModelScope`，没有引入 Hilt / Navigation Compose /
Retrofit —— 这几个在 12k 行的规模上收益小于成本，README 之外的原因写在代码注释里。

## 已知限制

- 富消息的点击只有「最新一条」可交互（WebView 池化的取舍，不是协议限制）
- 没有自动化测试（`src/test` 与 `androidTest` 都是空的）
- 只支持 Android；不打算做 iOS

## 许可

[MIT](LICENSE)。
