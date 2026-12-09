package com.example.chatapp.ui.rich

/**
 * 平台组件的 JS 实现（polyfill）。
 *
 * ## 这是什么
 *
 * AI 发来的 HTML 里有 `<pf-checklist>`、`<pf-button>` 这类**自定义标签**。
 * 浏览器不认识它们，默认当作 `display: inline` 的空元素——什么都不会显示。
 *
 * 这段 JS 在页面加载后把每个自定义标签**替换成真实的 DOM 结构 + 样式**，
 * 并接上点击事件。
 *
 * ## 为什么不用 Web Components（`customElements.define`）
 *
 * Web Components 需要 `customElements.define()` 和 Shadow DOM，代码更长，
 * 而且在老版本 WebView 上兼容性不一致。这里用「加载后遍历替换」的方式，
 * 简单直接，任何 WebView 都能跑。
 *
 * ## 为什么用 prompt() 而不是跳 URL 或 postMessage
 *
 * 试过两种方式，都不行：
 *
 * **1. 自定义 scheme `pf://`**
 * 第一次测试时看起来能用（服务端收到了 `t3: true`），但行为不稳定——
 * 而且 Android 文档明确写着 `shouldOverrideUrlLoading` 只对 http/https
 * 触发。不能依赖这个。
 *
 * **2. 假域名 `https://pf.local`**
 * 完全不工作。因为 `blockNetworkLoads = true` 时 WebView **不发起任何
 * 网络请求**，导航根本不会走到 `shouldOverrideUrlLoading`。
 *
 * **最终方案：`prompt()`**
 *
 * `prompt()` 是同步阻塞的 JS 内建函数，WebView 一定会把它转给
 * `WebChromeClient.onJsPrompt`。它：
 *
 * - 不受 `blockNetworkLoads` 影响（不是网络请求）
 * - 不受 scheme 限制
 * - 同步返回，能拿到原生的响应（比如「这次操作被拒绝了」）
 *
 * 代价是 `prompt()` 会短暂阻塞 JS 执行。这里只用来传一个小字符串，
 * 阻塞时间是微秒级，用户感受不到。
 *
 * ## 交互协议
 *
 * ```
 * 点击勾选框 → prompt('pf:{"a":"toggle","item":"a","value":true}')
 * 点击按钮   → prompt('pf:{"a":"button","id":"refresh"}')
 * 高度上报   → prompt('pf:{"a":"resize","h":1234}')
 * ```
 *
 * 用 JSON 而不是 query string：转义更简单（文件名、用户输入里的特殊
 * 字符不用手工编码），而且原生端直接 `JSONObject(str)` 就能解析。
 */
object RichPolyfill {

    /** `prompt()` 消息的前缀。原生端只处理带这个前缀的 prompt。 */
    const val PROMPT_PREFIX = "pf:"

    /** 注入到页面里的完整 `<script>` 内容。 */
    val script: String = """
(function() {
  'use strict';

  // ------------------------------------------------------------------
  // 工具
  // ------------------------------------------------------------------

  /**
   * 发一个事件给原生。
   *
   * 用 prompt 而不是 location.href：prompt 一定会被
   * WebChromeClient.onJsPrompt 接住，不依赖网络栈。
   */
  function fire(action, params) {
    params.a = action;
    try {
      window.prompt('pf:' + JSON.stringify(params), '');
    } catch (e) {
      // prompt 被禁用时不应该让整个页面崩掉
    }
  }

  /** 元素的 data-pf-id 或 id。 */
  function idOf(el) {
    return el.getAttribute('data-pf-id') || el.id || '';
  }

  /** 建一个带 class 的元素。 */
  function el(tag, cls) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    return e;
  }

  // ------------------------------------------------------------------
  // pf-checklist：可勾选清单
  //
  // 输入（AI 写的）：
  //   <pf-checklist action="toggle_item">
  //     <li data-pf-id="a">项目 A</li>
  //     <li data-pf-id="b" data-checked="true">项目 B</li>
  //   </pf-checklist>
  //
  // 输出（替换成的）：
  //   <div class="pf-checklist">
  //     <div class="pf-item checked" data-pf-id="a">
  //       <span class="pf-box">✓</span><span class="pf-label">项目 A</span>
  //     </div>
  //     ...
  //   </div>
  // ------------------------------------------------------------------

  function renderChecklist(node) {
    var wrap = el('div', 'pf-checklist');
    var items = node.querySelectorAll('li');

    // 初始状态从原生注入的 window.__PF_STATE__ 读。
    // 结构：{"item_id": true/false}
    var initial = window.__PF_STATE__ || {};

    Array.prototype.forEach.call(items, function(li) {
      var id = idOf(li);
      // 服务端记着的状态优先于 HTML 里的 data-checked：
      // data-checked 是 AI 生成时的默认值，用户勾过之后应该以用户为准。
      var checked = Object.prototype.hasOwnProperty.call(initial, id)
        ? !!initial[id]
        : li.getAttribute('data-checked') === 'true';

      var row = el('div', 'pf-item' + (checked ? ' checked' : ''));
      row.setAttribute('data-pf-id', id);

      var box = el('span', 'pf-box');
      box.textContent = checked ? '✓' : '';

      var label = el('span', 'pf-label');
      label.textContent = li.textContent;

      row.appendChild(box);
      row.appendChild(label);

      row.addEventListener('click', function() {
        // toggle 的语义是「设成什么」而不是「翻转」——
        // 这样重试是安全的（服务端文档里写明了）。
        var next = !row.classList.contains('checked');
        row.classList.toggle('checked', next);
        box.textContent = next ? '✓' : '';
        fire('toggle', { item: id, value: next });
      });

      wrap.appendChild(row);
    });

    return wrap;
  }

  // ------------------------------------------------------------------
  // pf-button：按钮
  //
  // 输入：<pf-button action="button_click" data-pf-id="refresh">刷新</pf-button>
  // 输出：<button class="pf-button" data-pf-id="refresh">刷新</button>
  // ------------------------------------------------------------------

  function renderButton(node) {
    var btn = el('button', 'pf-button');
    btn.textContent = node.textContent;
    var id = idOf(node);
    btn.setAttribute('data-pf-id', id);
    if (node.getAttribute('variant')) {
      btn.classList.add('pf-button-' + node.getAttribute('variant'));
    }
    btn.addEventListener('click', function() {
      fire('button', { id: id });
    });
    return btn;
  }

  // ------------------------------------------------------------------
  // pf-progress：进度条
  //
  // 输入：<pf-progress value="60" max="100" label="进度"></pf-progress>
  // 输出：<div class="pf-progress"><div class="pf-label">进度</div>
  //        <div class="pf-track"><div class="pf-fill" style="width:60%"></div></div></div>
  // ------------------------------------------------------------------

  function renderProgress(node) {
    var value = parseFloat(node.getAttribute('value')) || 0;
    var max = parseFloat(node.getAttribute('max')) || 100;
    var label = node.getAttribute('label') || '';
    var pct = max > 0 ? Math.max(0, Math.min(100, value / max * 100)) : 0;

    var wrap = el('div', 'pf-progress');
    if (label) {
      var l = el('div', 'pf-label');
      l.textContent = label + ' ' + value + '/' + max;
      wrap.appendChild(l);
    }
    var track = el('div', 'pf-track');
    var fill = el('div', 'pf-fill');
    fill.style.width = pct.toFixed(1) + '%';
    track.appendChild(fill);
    wrap.appendChild(track);
    return wrap;
  }

  // ------------------------------------------------------------------
  // pf-table：表格
  //
  // 后端允许普通 <table>，所以 pf-table 只是给表格套个可横向滚动的壳。
  // ------------------------------------------------------------------

  function renderTable(node) {
    var wrap = el('div', 'pf-table-wrap');
    var table = node.querySelector('table');
    if (table) {
      wrap.appendChild(table.cloneNode(true));
    } else {
      // 没有内部 table 时，把 pf-table 自己的内容当作表格
      var t = el('table');
      t.innerHTML = node.innerHTML;
      wrap.appendChild(t);
    }
    return wrap;
  }

  // ------------------------------------------------------------------
  // pf-image：受控图片
  //
  // 地址在 data-src（不是 src）。后端只允许 /files/ 和 data:image/ 前缀。
  // ------------------------------------------------------------------

  function renderImage(node) {
    var img = el('img', 'pf-image');
    var src = node.getAttribute('data-src') || '';
    if (src.indexOf('/files/') === 0 || src.indexOf('data:image/') === 0) {
      img.src = src;
    }
    if (node.getAttribute('alt')) img.alt = node.getAttribute('alt');
    var w = node.getAttribute('width');
    if (w) img.style.width = w.indexOf('%') >= 0 ? w : w + 'px';
    return img;
  }

  // ------------------------------------------------------------------
  // pf-form + pf-input：表单
  //
  // 输入（AI 写的）：
  //   <pf-form action="form_submit" data-pf-id="f1" submit-label="提交">
  //     <pf-input name="title" placeholder="标题"></pf-input>
  //     <pf-input name="note" placeholder="备注" type="textarea"></pf-input>
  //   </pf-form>
  //
  // 输出：
  //   <div class="pf-form" data-pf-id="f1">
  //     <input class="pf-input" placeholder="标题" data-name="title">
  //     <textarea class="pf-input" placeholder="备注" data-name="note"></textarea>
  //     <button class="pf-button">提交</button>
  //   </div>
  //
  // 点提交时收集所有字段的值，一次性回传：
  //   fire('form', { id: 'f1', fields: '{"title":"...","note":"..."}' })
  //
  // 为什么 fields 传 JSON 字符串而不是展开成多个参数：
  // 字段名是 AI 决定的，可能和桥接协议自己的参数名（id/a/h）撞上。
  // 包成 JSON 字符串就完全隔离开了。
  // ------------------------------------------------------------------

  function renderForm(node) {
    var wrap = el('div', 'pf-form');
    // formId 兜底成 "form"。
    //
    // AI 经常忘写 data-pf-id。服务端要求 form_id 非空，否则直接
    // 返回 rich.invalid_action —— 用户看到的是「点了没反应」。
    // 这里给一个固定值，保证没写 id 的表单也能提交。
    var formId = idOf(node) || 'form';
    wrap.setAttribute('data-pf-id', formId);

    var fields = [];

    // 收集 pf-input 子元素
    Array.prototype.forEach.call(node.querySelectorAll('pf-input'), function(inp) {
      var name = inp.getAttribute('name') || ('field' + fields.length);
      var type = inp.getAttribute('type') || 'text';
      var placeholder = inp.getAttribute('placeholder') || '';
      var value = inp.getAttribute('value') || '';

      var field;
      if (type === 'textarea') {
        field = el('textarea', 'pf-input');
        field.rows = 3;
      } else {
        field = el('input', 'pf-input');
        field.type = (type === 'number' || type === 'date') ? type : 'text';
      }
      field.placeholder = placeholder;
      field.value = value;
      field.setAttribute('data-name', name);
      fields.push({ name: name, node: field });
      wrap.appendChild(field);
    });

    /** 提交：把所有字段的值打包成 JSON 字符串发给原生。 */
    function submit() {
      var values = {};
      fields.forEach(function(f) { values[f.name] = f.node.value; });
      console.log('[PF] 提交表单 ' + formId + ' 字段=' + JSON.stringify(values));
      var params = { id: formId };
      try {
        params.fields = JSON.stringify(values);
      } catch (e) {
        params.fields = '{}';
      }
      fire('form', params);
    }

    // ----------------------------------------------------------------
    // 提交按钮
    //
    // 两种来源，优先级从高到低：
    // 1. AI 在 pf-form 里自己写的 <pf-button>（可以用自定义文案）
    // 2. 平台兜底的「提交」按钮
    //
    // 为什么要处理 1：AI 常写
    //
    //     <pf-form action="note">
    //       <pf-input name="note"></pf-input>
    //       <pf-button>扔给枢机</pf-button>
    //     </pf-form>
    //
    // 之前的实现只取 pf-input，其他子元素全被丢掉——按钮直接消失，
    // 用户以为是自己点错了。
    //
    // 注意：pf-button 在 pf-form 内部时**触发 form_submit**，
    // 不是 button_click。它在语义上就是这个表单的提交动作。
    // ----------------------------------------------------------------
    var innerButtons = node.querySelectorAll('pf-button');

    if (innerButtons.length > 0) {
      Array.prototype.forEach.call(innerButtons, function(b) {
        var btn = el('button', 'pf-button');
        // textContent 取按钮上的文字；没有就退回默认
        btn.textContent = (b.textContent || '').trim() || '提交';
        if (b.getAttribute('variant') === 'secondary') {
          btn.className += ' secondary';
        }
        btn.addEventListener('click', submit);
        wrap.appendChild(btn);
      });
    } else {
      var fallback = el('button', 'pf-button');
      // submit-label 不在 HTML 属性白名单里，实际取不到；
      // 兜底成「提交」。要自定义文案请用上面的 pf-button。
      fallback.textContent = node.getAttribute('submit-label') || '提交';
      fallback.addEventListener('click', submit);
      wrap.appendChild(fallback);
    }

    return wrap;
  }

  // ------------------------------------------------------------------
  // pf-tabs + pf-tab：选项卡
  //
  // 输入：
  //   <pf-tabs>
  //     <pf-tab label="概览">内容一</pf-tab>
  //     <pf-tab label="详情">内容二</pf-tab>
  //   </pf-tabs>
  //
  // 输出：
  //   <div class="pf-tabs">
  //     <div class="pf-tab-bar"><button class="pf-tab active">概览</button>...</div>
  //     <div class="pf-tab-panel">内容一</div>
  //     <div class="pf-tab-panel" hidden>内容二</div>
  //   </div>
  //
  // **选项卡切换是纯前端的**，不发给服务端。因为这只是「看哪一块」，
  // 不是需要记录的状态。刷新页面回到第一个 tab 是预期行为。
  // ------------------------------------------------------------------

  function renderTabs(node) {
    var wrap = el('div', 'pf-tabs');
    var bar = el('div', 'pf-tab-bar');
    var panels = [];

    Array.prototype.forEach.call(node.querySelectorAll('pf-tab'), function(tab) {
      var label = tab.getAttribute('label') || ('标签' + panels.length);

      var btn = el('button', 'pf-tab');
      btn.textContent = label;

      var panel = el('div', 'pf-tab-panel');
      panel.innerHTML = tab.innerHTML;
      if (panels.length > 0) panel.hidden = true;

      panels.push({ btn: btn, panel: panel });

      btn.addEventListener('click', function() {
        panels.forEach(function(p, i) {
          var active = p.btn === btn;
          p.btn.classList.toggle('active', active);
          p.panel.hidden = !active;
        });
      });

      bar.appendChild(btn);
    });

    if (panels.length === 0) {
      wrap.textContent = '[没有内容]';
      return wrap;
    }
    panels[0].btn.classList.add('active');

    wrap.appendChild(bar);
    panels.forEach(function(p) { wrap.appendChild(p.panel); });
    return wrap;
  }

  // ------------------------------------------------------------------
  // pf-chart：图表
  //
  // 输入：
  //   <pf-chart kind="bar" label="销量">
  //     <ul>
  //       <li data-label="一月" data-value="120"></li>
  //       <li data-label="二月" data-value="80"></li>
  //     </ul>
  //   </pf-chart>
  //
  // 后端禁止 SVG，所以图表全用 CSS 画：
  // - bar：横向条形（宽度按比例）
  // - pie：conic-gradient 画饼图
  // - line：**降级成 bar**。CSS 画折线需要 SVG 或 canvas，
  //   两个都被禁了。降级比渲染失败好。
  // ------------------------------------------------------------------

  function renderChart(node) {
    var kind = node.getAttribute('kind') || 'bar';
    var label = node.getAttribute('label') || '';
    var wrap = el('div', 'pf-chart');

    // 收集数据点
    var points = [];
    Array.prototype.forEach.call(node.querySelectorAll('li'), function(li) {
      var l = li.getAttribute('data-label') || '';
      var v = parseFloat(li.getAttribute('data-value'));
      if (!isNaN(v)) points.push({ label: l, value: v });
    });

    if (label) {
      var lt = el('div', 'pf-chart-label');
      lt.textContent = label;
      wrap.appendChild(lt);
    }

    if (points.length === 0) {
      var empty = el('div', 'pf-error');
      empty.textContent = '[没有数据]';
      wrap.appendChild(empty);
      return wrap;
    }

    var max = 0;
    points.forEach(function(p) { if (p.value > max) max = p.value; });

    if (kind === 'pie') {
      // conic-gradient：按累计角度切分
      var total = 0;
      points.forEach(function(p) { total += Math.abs(p.value); });
      if (total <= 0) total = 1;

      var stops = [];
      var acc = 0;
      var palette = ['#4f8ef7', '#34d399', '#fbbf24', '#f87171', '#a78bfa', '#38bdf8'];
      points.forEach(function(p, i) {
        var start = acc / total * 100;
        acc += Math.abs(p.value);
        var end = acc / total * 100;
        stops.push(palette[i % palette.length] + ' ' + start + '% ' + end + '%');
      });

      var pie = el('div', 'pf-pie');
      pie.style.background = 'conic-gradient(' + stops.join(',') + ')';
      wrap.appendChild(pie);

      var legend = el('div', 'pf-legend');
      points.forEach(function(p, i) {
        var row = el('div', 'pf-legend-row');
        var dot = el('span', 'pf-legend-dot');
        dot.style.background = palette[i % palette.length];
        var tx = el('span', 'pf-legend-text');
        tx.textContent = p.label + ' ' + p.value;
        row.appendChild(dot);
        row.appendChild(tx);
        legend.appendChild(row);
      });
      wrap.appendChild(legend);
      return wrap;
    }

    // bar / line 都画成横条
    var bars = el('div', 'pf-bars');
    points.forEach(function(p) {
      var row = el('div', 'pf-bar-row');

      var l = el('span', 'pf-bar-label');
      l.textContent = p.label;

      var track = el('div', 'pf-bar-track');
      var fill = el('div', 'pf-bar-fill');
      var pct = max > 0 ? Math.max(0, p.value / max * 100) : 0;
      fill.style.width = pct.toFixed(1) + '%';
      track.appendChild(fill);

      var v = el('span', 'pf-bar-value');
      v.textContent = String(p.value);

      row.appendChild(l);
      row.appendChild(track);
      row.appendChild(v);
      bars.appendChild(row);
    });
    wrap.appendChild(bars);
    return wrap;
  }

  // ------------------------------------------------------------------
  // 主流程：替换所有自定义标签
  // ------------------------------------------------------------------

  function polyfill() {
    // 打印 body 的 class，确认冻结状态。
    //
    // frozen 时 RichHtml.build 会写 <body class="pf-frozen">，CSS 里
    // 那条 pointer-events: none 会让整个 WebView 不响应点击。
    // 排查「点了没反应」时这是第一个要看的东西——比猜坐标快得多。
    console.log('[PF] body.className=' + (document.body ? document.body.className : '(null)'));

    // 顺序有讲究：PF-FORM 必须排在 PF-BUTTON 前面。
    //
    // renderForm 会把 pf-form 整个替换成一个 div，替换时它自己处理
    // 内部的 pf-input 和 pf-button。所以 pf-form 必须先跑，否则：
    //
    //   1. PF-BUTTON 先把表单里的 <pf-button> 换成 <button class="pf-button">
    //   2. PF-FORM 再跑时 querySelectorAll('pf-button') 找不到任何东西
    //   3. 于是走了兜底分支，AI 自定义的按钮文案（如「扔给枢机」）丢失
    //
    // 这个 bug 只在「AI 在表单里写自定义按钮」时出现，很难从界面看出来
    // ——按钮还在，只是文字变成了默认的「提交」。
    var renames = {
      'PF-FORM': renderForm,
      'PF-CHECKLIST': renderChecklist,
      'PF-BUTTON': renderButton,
      'PF-PROGRESS': renderProgress,
      'PF-TABLE': renderTable,
      'PF-IMAGE': renderImage,
      'PF-TABS': renderTabs,
      'PF-CHART': renderChart
    };

    Object.keys(renames).forEach(function(tag) {
      var nodes = document.getElementsByTagName(tag);
      console.log('[PF] ' + tag + ' 找到 ' + nodes.length + ' 个');
      // 注意：getElementsByTagName 返回的是**活的**集合，
      // 替换元素会让集合变化。所以先转成数组再遍历。
      var list = Array.prototype.slice.call(nodes);
      list.forEach(function(node) {
        try {
          var rendered = renames[tag](node);
          if (node.parentNode) {
            node.parentNode.replaceChild(rendered, node);
            console.log('[PF] ' + tag + ' 渲染成功');
          }
        } catch (e) {
          // 单个组件渲染失败不该让整条消息空掉
          console.error('[PF] ' + tag + ' 渲染失败: ' + (e && e.message ? e.message : e));
          var fallback = el('div', 'pf-error');
          fallback.textContent = '[组件渲染失败]';
          if (node.parentNode) node.parentNode.replaceChild(fallback, node);
        }
      });
    });
  }

  // DOM 就绪后执行
  function run() {
    polyfill();
    setupResizeReporting();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', run);
  } else {
    run();
  }

  // ------------------------------------------------------------------
  // 高度上报
  //
  // WebView 不知道内容有多高。Compose 里如果给固定高度，短卡片会留大片
  // 空白、长卡片会被截断。
  //
  // 做法：量 body 的高度，通过 pf://resize 回传给原生，原生据此调整
  // WebView 的高度。
  //
  // 三个细节：
  // 1. **节流**：图片加载、字体变化都会触发 ResizeObserver，不节流会
  //    在短时间内发几十次事件。
  // 2. **去重**：高度没变就不发。
  // 3. **ResizeObserver 不可用时退回定时检查**：老 WebView 没有这个 API。
  // ------------------------------------------------------------------

  function setupResizeReporting() {
    var lastSent = -1;
    var pending = null;

    function report() {
      var h = Math.ceil(document.body.getBoundingClientRect().height);
      if (h <= 0) return;
      if (Math.abs(h - lastSent) < 2) return;  // 小于 2px 的变化当噪声
      lastSent = h;
      fire('resize', { h: h });
    }

    function schedule() {
      if (pending) return;
      pending = setTimeout(function() {
        pending = null;
        report();
      }, 60);
    }

    if (window.ResizeObserver) {
      new ResizeObserver(schedule).observe(document.body);
    } else {
      // 老 WebView：前 2 秒每 200ms 检查一次
      var ticks = 0;
      var timer = setInterval(function() {
        schedule();
        if (++ticks > 10) clearInterval(timer);
      }, 200);
    }

    // 图片加载会改变高度
    Array.prototype.forEach.call(document.images, function(img) {
      if (!img.complete) {
        img.addEventListener('load', schedule);
        img.addEventListener('error', schedule);
      }
    });

    // 字体加载完后高度可能变
    if (document.fonts && document.fonts.ready) {
      document.fonts.ready.then(schedule);
    }

    schedule();
  }
})();
""".trimIndent()
}
