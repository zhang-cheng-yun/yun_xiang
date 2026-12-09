package com.example.chatapp.ui.rich

import com.example.chatapp.data.model.RichContent

/**
 * 把一条富消息拼成可以直接交给 WebView 的完整 HTML。
 *
 * ## 为什么要拼
 *
 * 服务端返回的 `rich.html` 是一个**片段**（`<div class="card">...</div>`），
 * 而 WebView 需要完整的文档（`<html><head>...</head><body>...</body></html>`）。
 *
 * 拼的时候要加三样东西：
 *
 * 1. **基础样式**：重置 margin、设字体、把平台组件的样式补上
 * 2. **主题变量**：`--pf-surface` 等，跟着系统深浅色走
 * 3. **polyfill 脚本**：把 `<pf-checklist>` 这类自定义标签变成真组件
 *
 * ## 为什么服务端的 CSS 排在基础样式后面
 *
 * CSS 的层叠规则是「后出现的同优先级规则覆盖前面的」。AI 写的 CSS 应该
 * 能覆盖基础样式（比如它想把卡片背景改成蓝色），所以放后面。
 *
 * ## 为什么不用外部资源
 *
 * 全部内联（`<style>` + `<script>`），不发任何网络请求。配合
 * `blockNetworkLoads = true`，页面不可能外联。
 */
object RichHtml {

    /**
     * 基础样式。
     *
     * 定义三件事：
     * 1. 重置（WebView 的默认样式和 App 差很多，不清掉会显得很怪）
     * 2. 平台组件的默认外观（AI 不写 CSS 也要能看）
     * 3. 主题变量的默认值（深色模式下由 [themeVars] 覆盖）
     */
    private const val BASE_CSS = """
:root {
  --pf-bg: #fdfdfd;
  --pf-surface: #f5f4f1;
  --pf-text: #1a1a1a;
  --pf-text-muted: #6f6f6f;
  --pf-border: #e8e8e8;
  --pf-primary: #3d5a80;
  --pf-primary-fg: #fdfdfd;
  --pf-danger: #9e4b45;
  --pf-success: #4f6b5a;
}

* { box-sizing: border-box; }

html, body {
  margin: 0;
  padding: 0;
  background: transparent;
  color: var(--pf-text);
  font-family: -apple-system, system-ui, "Noto Sans SC", sans-serif;
  font-size: 14px;
  line-height: 1.6;
  -webkit-text-size-adjust: 100%;
  word-wrap: break-word;
  overflow-wrap: break-word;
}

body { padding: 0; }

h1, h2, h3, h4, h5, h6 {
  margin: 0 0 8px;
  line-height: 1.3;
  font-family: "Noto Serif SC", "Songti SC", serif;
  font-weight: 500;
  letter-spacing: 0.02em;
}
h1 { font-size: 20px; }
h2 { font-size: 18px; }
h3 { font-size: 16px; }
h4, h5, h6 { font-size: 14px; }
p { margin: 0 0 8px; }
p:last-child { margin-bottom: 0; }

ul, ol { margin: 0 0 8px; padding-left: 20px; }
li { margin: 2px 0; }

code {
  background: var(--pf-surface);
  padding: 1px 5px;
  border-radius: 4px;
  font-family: ui-monospace, "SF Mono", Menlo, monospace;
  font-size: 13px;
}
pre {
  background: var(--pf-surface);
  padding: 10px;
  border-radius: 8px;
  overflow-x: auto;
  margin: 0 0 8px;
}
pre code { background: none; padding: 0; }

blockquote {
  margin: 0 0 8px;
  padding-left: 10px;
  border-left: 3px solid var(--pf-border);
  color: var(--pf-text-muted);
}

hr {
  border: none;
  border-top: 1px solid var(--pf-border);
  margin: 10px 0;
}

table {
  width: 100%;
  border-collapse: collapse;
  margin: 8px 0;
  font-size: 13px;
}
th, td {
  text-align: left;
  padding: 6px 8px;
  border-bottom: 1px solid var(--pf-border);
}
th { font-weight: 600; color: var(--pf-text-muted); }

img { max-width: 100%; height: auto; }

/* ---------- 平台组件（polyfill 生成的结构） ---------- */

.pf-checklist { margin: 8px 0; }

.pf-item {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 8px 4px;
  border-bottom: 1px solid var(--pf-border);
  cursor: pointer;
  -webkit-tap-highlight-color: transparent;
  transition: background 0.15s;
}
.pf-item:last-child { border-bottom: none; }
.pf-item:active { background: var(--pf-surface); }

.pf-box {
  flex: 0 0 18px;
  width: 18px;
  height: 18px;
  margin-top: 2px;
  border: 1.5px solid var(--pf-border);
  border-radius: 4px;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
  line-height: 1;
  color: transparent;
  transition: all 0.15s;
}
.pf-item.checked .pf-box {
  background: var(--pf-primary);
  border-color: var(--pf-primary);
  color: var(--pf-primary-fg);
}
.pf-item.checked .pf-label {
  color: var(--pf-text-muted);
  text-decoration: line-through;
}
.pf-label { flex: 1; }

.pf-button {
  display: inline-block;
  margin: 4px 6px 4px 0;
  padding: 8px 16px;
  border: none;
  border-radius: 8px;
  background: var(--pf-primary);
  color: var(--pf-primary-fg);
  font-size: 14px;
  font-family: inherit;
  cursor: pointer;
  -webkit-tap-highlight-color: transparent;
}
.pf-button:active { opacity: 0.8; }
.pf-button-danger { background: var(--pf-danger); }
.pf-button-secondary {
  background: var(--pf-surface);
  color: var(--pf-text);
}

.pf-progress { margin: 8px 0; }
.pf-progress .pf-label {
  font-size: 12px;
  color: var(--pf-text-muted);
  margin-bottom: 4px;
}
.pf-track {
  height: 6px;
  background: var(--pf-surface);
  border-radius: 3px;
  overflow: hidden;
}
.pf-fill {
  height: 100%;
  background: var(--pf-primary);
  border-radius: 3px;
  transition: width 0.3s ease;
}

.pf-table-wrap { overflow-x: auto; margin: 8px 0; }

.pf-image {
  display: block;
  max-width: 100%;
  border-radius: 8px;
  margin: 8px 0;
}

.pf-error {
  padding: 8px;
  border-radius: 6px;
  background: var(--pf-surface);
  color: var(--pf-text-muted);
  font-size: 12px;
}

/* ---------- 表单 ---------- */

.pf-form { margin: 8px 0; }

.pf-input {
  display: block;
  width: 100%;
  box-sizing: border-box;
  margin-bottom: 8px;
  padding: 10px 12px;
  border: 1px solid var(--pf-border);
  border-radius: 8px;
  background: var(--pf-bg);
  color: var(--pf-text);
  font-size: 14px;
  font-family: inherit;
  outline: none;
}
.pf-input:focus { border-color: var(--pf-primary); }
textarea.pf-input { resize: vertical; min-height: 60px; }

/* ---------- 选项卡 ---------- */

.pf-tabs { margin: 8px 0; }

.pf-tab-bar {
  display: flex;
  gap: 4px;
  border-bottom: 1px solid var(--pf-border);
  margin-bottom: 10px;
  overflow-x: auto;
}

.pf-tab {
  flex: 0 0 auto;
  padding: 8px 14px;
  border: none;
  border-bottom: 2px solid transparent;
  background: none;
  color: var(--pf-text-muted);
  font-size: 14px;
  font-family: inherit;
  cursor: pointer;
  -webkit-tap-highlight-color: transparent;
}
.pf-tab.active {
  color: var(--pf-primary);
  border-bottom-color: var(--pf-primary);
  font-weight: 600;
}

.pf-tab-panel { padding: 2px 0; }

/* ---------- 图表 ---------- */

.pf-chart { margin: 10px 0; }

.pf-chart-label {
  font-size: 13px;
  color: var(--pf-text-muted);
  margin-bottom: 8px;
}

.pf-bars { display: flex; flex-direction: column; gap: 8px; }

.pf-bar-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
}

.pf-bar-label {
  flex: 0 0 auto;
  min-width: 48px;
  color: var(--pf-text-muted);
}

.pf-bar-track {
  flex: 1;
  height: 14px;
  background: var(--pf-surface);
  border-radius: 7px;
  overflow: hidden;
}

.pf-bar-fill {
  height: 100%;
  background: var(--pf-primary);
  border-radius: 7px;
  transition: width 0.3s ease;
}

.pf-bar-value {
  flex: 0 0 auto;
  min-width: 36px;
  text-align: right;
  font-variant-numeric: tabular-nums;
}

.pf-pie {
  width: 120px;
  height: 120px;
  border-radius: 50%;
  margin: 4px auto 12px;
}

.pf-legend {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 14px;
  justify-content: center;
  font-size: 12px;
}

.pf-legend-row { display: flex; align-items: center; gap: 5px; }

.pf-legend-dot {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  flex: 0 0 auto;
}

.pf-legend-text { color: var(--pf-text-muted); }

/* ---------- 冻结状态 ---------- */

/*
 * 冻结的富消息（不是最新一条）不能交互。
 *
 * 只是「不能点」，外观不变——用户不该觉得旧消息「坏了」。
 * pointer-events 比逐个解绑事件更简单，而且对 form/tabs 里的
 * 原生 input 也生效。
 */
body.pf-frozen { pointer-events: none; }
"""

    /**
     * 深色模式的基础变量覆盖。
     *
     * 只在 `prefers-color-scheme: dark` 下生效。WebView 会跟随系统的
     * 深色设置（需要 `setForceDark` 或 API 29+ 的自动行为）。
     */
    private const val DARK_CSS = """
@media (prefers-color-scheme: dark) {
  :root {
    --pf-bg: #141414;
    --pf-surface: #1f1f1f;
    --pf-text: #edeae4;
    --pf-text-muted: #9c9c9c;
    --pf-border: #2e2e2e;
    --pf-primary: #8fa9c6;
    --pf-primary-fg: #141414;
    --pf-danger: #c98780;
    --pf-success: #7fa28c;
  }
}
"""

    /**
     * 拼出完整 HTML。
     *
     * @param content 服务端给的富消息内容
     * @param userVars 用户偏好里的 CSS 变量（`--pf-*`）。空表示用默认值
     * @param dark 是否注入深色变量（由调用方根据系统设置决定）
     * @param state 富消息的交互状态（`item_id → 是否勾选`）。
     *              注入成 `window.__PF_STATE__`，polyfill 渲染时应用
     * @param frozen 是否冻结（只有最新一条富消息是活跃的）。
     *               冻结时给 `<body>` 加 `pf-frozen` 类，CSS 里
     *               `pointer-events: none` 让整页不响应点击
     */
    fun build(
        content: RichContent,
        userVars: Map<String, String> = emptyMap(),
        dark: Boolean = false,
        state: Map<String, Boolean>? = null,
        frozen: Boolean = false,
    ): String {
        // 用户偏好变量：放在最前面，AI 的 CSS 可以覆盖它
        val varsCss = if (userVars.isEmpty()) "" else buildString {
            append(":root {")
            userVars.forEach { (k, v) ->
                // 只接受 --pf- 开头的变量名，且值里不能有 {} 和 <
                // （服务端已经校验过，这里再挡一层，防止拼坏 CSS）
                if (k.startsWith("--") && !v.contains('{') && !v.contains('}') && !v.contains('<')) {
                    append(k).append(": ").append(v).append("; ")
                }
            }
            append("}")
        }

        // 交互状态：注入成全局变量，polyfill 读它
        val stateJs = if (state.isNullOrEmpty()) {
            "window.__PF_STATE__={};"
        } else {
            buildString {
                append("window.__PF_STATE__={")
                state.entries.forEachIndexed { i, (k, v) ->
                    if (i > 0) append(",")
                    // key 只用 JSON 字符串转义。item id 来自 AI 生成的
                    // data-pf-id，服务端已经过滤过 HTML，但这里还是
                    // 走一遍转义，防止拼出非法 JS。
                    append(org.json.JSONObject.quote(k)).append(":").append(v)
                }
                append("};")
            }
        }

        return buildString {
            append("<!DOCTYPE html><html><head>")
            append("<meta charset=\"utf-8\">")
            append("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no\">")
            append("<style>")
            append(BASE_CSS)
            if (dark) append(DARK_CSS)
            if (varsCss.isNotEmpty()) append(varsCss)
            // AI 写的 CSS 放最后，优先级最高
            append(content.css)
            append("</style>")
            // 状态要在 polyfill 之前定义，polyfill 启动时会读它
            append("<script>").append(stateJs).append("</script>")
            append("</head>")
            // 冻结的卡片给 body 加类，CSS 的 pointer-events: none 生效
            append(if (frozen) "<body class=\"pf-frozen\">" else "<body>")
            append(content.html)
            append("<script>")
            append(RichPolyfill.script)
            append("</script>")
            append("</body></html>")
        }
    }
}
