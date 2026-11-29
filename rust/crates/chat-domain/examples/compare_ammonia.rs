//! 对比工具：用 ammonia 净化 HTML，输出结果供 Python 侧对比。
//!
//! 只用于开发期的差异分析，不进入生产路径。
//!
//! ```text
//! cargo run -p chat-domain --example compare_ammonia -- input.json
//! ```
//!
//! 输入：JSON 数组，每项是一个 HTML 字符串。
//! 输出：JSON 数组，每项 `{"input": ..., "output": ...}`。

use std::collections::{HashMap, HashSet};
use std::io::Read;

use ammonia::Builder;

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("用法：compare_ammonia <input.json>");
    let mut raw = String::new();
    std::fs::File::open(&path)
        .and_then(|mut f| f.read_to_string(&mut raw))
        .unwrap_or_else(|e| panic!("读不到 {path}：{e}"));

    let inputs: Vec<String> = serde_json::from_str(&raw).expect("输入必须是字符串数组");

    // 和 Python 的 ALLOWED_TAGS 对齐
    let tags: HashSet<&str> = [
        "div",
        "span",
        "p",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "ul",
        "ol",
        "li",
        "table",
        "thead",
        "tbody",
        "tr",
        "th",
        "td",
        "br",
        "hr",
        "section",
        "article",
        "header",
        "footer",
        "figure",
        "figcaption",
        "strong",
        "em",
        "code",
        "pre",
        "blockquote",
        "pf-checklist",
        "pf-button",
        "pf-form",
        "pf-input",
        "pf-table",
        "pf-tabs",
        "pf-tab",
        "pf-progress",
        "pf-image",
        "pf-chart",
    ]
    .into_iter()
    .collect();

    // 和 Python 的 ALLOWED_ATTRIBUTES 对齐
    let mut generic = HashSet::new();
    generic.insert("class");
    generic.insert("data-pf-id");

    let mut tag_attrs: HashMap<&str, HashSet<&str>> = HashMap::new();
    let mut add = |tag: &'static str, attrs: &[&'static str]| {
        tag_attrs.insert(tag, attrs.iter().copied().collect());
    };
    add("li", &["data-pf-id", "data-label", "data-value"]);
    add("pf-checklist", &["action", "scope"]);
    add("pf-button", &["action", "variant"]);
    add("pf-form", &["action"]);
    add("pf-input", &["name", "placeholder", "type"]);
    add("pf-tabs", &["active"]);
    add("pf-tab", &["label"]);
    add("pf-progress", &["value", "max", "label"]);
    add("pf-image", &["data-src", "alt", "width"]);
    add("pf-chart", &["kind", "label"]);

    let mut builder = Builder::default();
    builder
        .tags(tags)
        .generic_attributes(generic)
        .tag_attributes(tag_attrs)
        // 关闭 ammonia 默认开启的「补全 URL」「加 rel=noopener」等行为，
        // 尽量接近 bleach 的语义
        .link_rel(None)
        .strip_comments(true);

    let mut results = Vec::with_capacity(inputs.len());
    for input in &inputs {
        let output = builder.clean(input).to_string();
        // Python 版的 sanitize_html 在净化后为空时抛 rich.invalid，
        // 这里要复现同样的判断，否则「空结果」会被误判成差异。
        if output.trim().is_empty() {
            results.push(serde_json::json!({
                "input": input,
                "ok": false,
                "code": "rich.invalid",
            }));
        } else {
            results.push(serde_json::json!({
                "input": input,
                "ok": true,
                "output": output,
            }));
        }
    }

    println!("{}", serde_json::to_string(&results).unwrap());
}
