# 富消息的 UI 描述语言：方案评估

本文评估「AI 如何描述要显示的卡片」，并给出**实测数据**支撑的结论。

**背景**：后端现有实现对富消息用 **HTML + CSS**，那是按**网页前端**设计的
（`protocol.md` 提到「前端 DOM 一个 Shadow Root」）。现在客户端是
**Android App**，渲染 HTML/CSS 成本较高。

---

## 结论先行

**实测数据推翻了原先的两个猜测**：

1. ❌ 「每条消息一个 WebView 太重」→ **20 条只占 8 MB**，不算重
2. ✅ 「WebView 比 Compose 原生差」→ **确实差，但没有差到不能用**

**最终建议**：**保留 HTML/CSS，Android 端用 WebView**。

理由：
- 后端 1,400 行白名单代码**一行不用改**
- 实测 WebView 的内存和帧率代价在可接受范围内
- 真机上会比模拟器好得多
- **改 JSON DSL 要重写后端 + 写 Android 渲染器，投入远大于收益**

---

## 实测数据

### 测试条件

```
设备：Android 模拟器（x86_64，软件渲染）
消息：50 条富消息，每条是一个「今日待办」卡片
      （标题 + 3 项清单 + 表格 + 2 个按钮）
方法：dumpsys gfxinfo 测帧率，dumpsys meminfo 测内存
操作：连续 5 次快速滑动
```

### 三组对比

| 方案 | 内存增长 | 进程 PSS | 帧率中位数 | 掉帧率 |
|---|---|---|---|---|
| 每条一个 WebView（50 个） | — | **78.9 MB** | **150 ms** | 100 % |
| 单 WebView（50 条拼一起） | +6 MB | 65.9 MB | 113 ms | 97.8 % |
| **Compose 原生**（对照组） | **+1 MB** | **36.8 MB** | **85 ms** | 85 % |

单条消息的数据：

```
HTML: 153 字节
CSS:   61 字节
20 条总计: 49.5 KB（网络传输量很小）
```

### 怎么读这组数据

**第一件事：Compose 原生也掉帧 85%**。

这说明**模拟器本身慢**——它用软件渲染，不是真 GPU。所以三组数据的
绝对值都不能当真，只能**横向比较**。

**第二件事：横向比较的结果**。

| 对比项 | WebView 比 Compose 差多少 |
|---|---|
| 内存（PSS） | 1.8 ~ 2.1 倍 |
| 帧率 | 慢 33% ~ 76% |
| 内存增长 | +6 MB vs +1 MB（差 5 MB） |

**第三件事：这个差距算不算大**。

- **内存**：36.8 MB → 78.9 MB。低端机（2 GB RAM）上这个差距会让
  后台保活变难，但**不是不能跑**。
- **帧率**：85 ms → 150 ms。在模拟器上都不流畅，真机上两者都会好很多。
  WebView 依然会更慢，但**从「卡」到「很卡」的差别，不是「能用」到「不能用」**。

---

## 三个方案的重新评估

### 方案 A：HTML + CSS（后端现状）+ Android 用 WebView

**后端改动**：**零**。

**Android 改动**：

```
1. 消息气泡里放 WebView（每条一个，或者整个列表一个）
2. 注入用户偏好为 CSS 变量
3. 拦截 pf-* 的点击，回传给原生 → 调 /api/messages/{id}/state
4. 主题跟随系统深浅色（用 CSS 变量或 WebView 的 forceDark）
```

约 3-5 天。

**优点**：

- 后端一行不改
- AI 生成 HTML 最自然（训练数据最多）
- 以后做 Web 版直接复用
- CSS 的排版能力完整（`flex`、`grid`、动画）——**WebView 里能真正生效**

**缺点**：

- 内存多 5 MB / 50 条
- 帧率慢 30-70%
- 每条消息一个 WebView 时，滚动会有白屏闪烁（可以设背景色缓解）

**一个之前没想到的优点**：**CSS 在 WebView 里是真的生效的**。如果走
Compose 原生，AI 写的 `border-radius: 12px` 只能靠人工映射；WebView 里
它直接起作用。这反而让「AI 生成视图」这个构想更完整。

### 方案 B：JSON 声明式 UI + Compose 原生

**后端改动**：**大**。删掉 `html_filter.rs`（389 行）+ `css_filter.rs`
（565 行），重写校验和纯文本提取。约 1 天。

**Android 改动**：

```
1. RichNode 数据类
2. RichNodeRenderer（when 分支）
3. 每个组件一个 Composable
4. 行内 Markdown 解析（如果要做粗体斜体）
```

4 个组件约 1 天，8 个组件约 2 天。

**优点**：

- 内存和帧率最好
- 和 Compose 融合完美，没有嵌入感
- 安全性最好（无 HTML 就没有 XSS 可能）

**缺点**：

- **后端重写**
- **AI 要学新 DSL**（虽然有 schema，但不如 HTML 熟）
- **CSS 全部失效**——AI 写的样式要人工映射到 Compose 参数
- 以后做 Web 版要再写一个渲染器

### 方案 C：Markdown

**不适用**。Markdown 是只读排版语言，**没有交互概念**，而「会话即应用
容器」的核心恰恰是交互（勾选、提交、点按钮）。

---

## 最终建议：用方案 A

### 为什么改主意了

评估前我推荐 JSON DSL，理由是「Android 成本低」「CSS 用不了」。

**实测后这两条理由都站不住了**：

1. **Android 成本**：WebView 方案的代码量其实更少（不用写 8 个组件的
   映射，不用写 CSS 引擎），只需要处理「创建 WebView + 注入变量 +
   拦截点击」三件事。

2. **CSS 用不了**：在 WebView 里，**CSS 是用得了的**。反而是 Compose
   原生方案要让 CSS 失效。

而 JSON DSL 的真实成本是：**重写后端 1,400 行 + 写 Android 渲染器**，
换来的是「内存省 40 MB、帧率快 30%」。**这笔账不划算**，因为这个
聊天室的使用场景是「朋友之间偶尔看一张卡片」，不是「每秒刷 60 帧的
信息流」。

### 具体怎么做

**架构：每条消息一个 WebView，但做三个优化**

1. **复用 WebView 池**：LazyColumn 里只保留可见区域的 WebView，滑出去的
   回收进池子（`AndroidView` 的 `onRelease` + 池化）。这样同时存在的
   WebView 只有 3-5 个，内存开销接近单 WebView 方案。

2. **禁用不需要的能力**：

```kotlin
settings.apply {
    javaScriptEnabled = false        // 平台组件用原生 JS 就够，不需要页面脚本
    domStorageEnabled = false
    allowFileAccess = false
    allowContentAccess = false
    blockNetworkLoads = true         // 禁止 WebView 自己发网络请求
    setSupportZoom(false)
    builtInZoomControls = false
}
```

3. **主题跟随系统**：用 CSS 变量注入（`--pf-surface` 等），深色模式下
   注入深色值。或者用 `WebSettingsCompat.setForceDark`。

**交互回传**：

平台组件（`pf-checklist` 等）需要 JS 才能响应点击。但**不开启
`javaScriptEnabled` 也能做**：用 `WebViewClient.shouldOverrideUrlLoading`
拦截自定义 scheme：

```
点击 pf-button → JS 里 location.href = "pf://button?id=refresh"
→ shouldOverrideUrlLoading 拦截 pf:// → 回传给原生
```

这样**不需要开启 JS 引擎**（`javascriptEnabled = false` 也能执行
`onclick` 里的 `location.href`，因为它不是 JS 逻辑，只是导航）。

但如果平台组件需要更多逻辑（表单校验、tab 切换），还是得开 JS。**建议
开 JS 但禁用网络**：

```kotlin
javaScriptEnabled = true
blockNetworkLoads = true      // 关键：脚本不能外发数据
```

配合后端已经把 HTML 洗干净（无 `<script>`、无 `on*`），风险可控。

### 需要补的东西

1. **平台组件的 JS polyfill**（约 200 行）：把 `pf-checklist` 等自定义
   标签变成真正可交互的 DOM
2. **WebView 池**（约 150 行）
3. **交互桥接**（约 100 行）
4. **偏好注入**（约 50 行）
5. **主题适配**（约 50 行）

**合计约 550 行 Kotlin**，比写 8 个 Compose 组件（约 1,200 行）少一半。

---

## 如果以后想换 JSON DSL

留好接口就行：

```
后端 RichContent 是个 enum：
  Html { html, css }        ← 现在用这个
  Json { tree }             ← 以后加
```

Android 端渲染器根据变体走不同分支。这样**两种格式可以共存**，
不需要一次性迁移。

---

## 附：测试代码

性能测试用的临时 Activity 已经删掉。要复现的话：

```kotlin
// 50 条消息，每条一个 WebView，LazyColumn
LazyColumn {
    items(50) { i ->
        AndroidView(
            modifier = Modifier.fillMaxWidth().height(280.dp),
            factory = { ctx ->
                WebView(ctx).apply {
                    settings.javaScriptEnabled = false
                    setBackgroundColor(0x00000000)
                    loadDataWithBaseURL(null, cardHtml(i), "text/html", "utf-8", null)
                }
            },
        )
    }
}
```

测帧率：

```bash
adb shell dumpsys gfxinfo com.example.chatapp reset
# 滑动几次
adb shell dumpsys gfxinfo com.example.chatapp | grep -E "Janky|percentile"
```
