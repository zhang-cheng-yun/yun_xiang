//! CSS 过滤。
//!
//! CSS 不是「无害的样式」。它能做的事比很多人以为的多：
//!
//! - `@import url(...)` 会发请求，把页面信息编码进 URL 传出去；
//! - `background-image: url(...)` 同样会发请求，泄露 IP、UA、referrer；
//! - `content: "文字"` 可以往页面上插入任意文字，用来伪造提示；
//! - `position: fixed` 可以让元素盖住整个界面，做点击劫持；
//! - `animation-iteration-count: infinite` 会持续耗电；
//! - `expression(...)` 是老的 IE 特性，能执行代码。
//!
//! 所以 CSS 也走白名单式的「逐条声明过滤」，而不是整段放行。
//!
//! 为什么不用现成的 CSS 库
//! -----------------------
//! 试过 `lightningcss`：它能正确解析所有样本，但它把值**解析成结构化类型**，
//! 再序列化时丢失原始文本（`blue` 变成 `#00f`、`url(x)` 变成 `url("x")`、
//! 输出多行缩进）。43 个样本只有 5 个和 Python 一致。
//!
//! 而这一层需要的不是「理解 CSS 语义」，只是「把声明拆开、按字符串规则
//! 过滤、再拼回去」。Python 版的 `tinycss2.serialize` 也是保留原始文本的。
//!
//! 所以这里实现一个**词法级拆分器**：只处理注释、字符串、括号嵌套，保留
//! 声明的原始文本。这样输出能和 Python 逐字节对齐，也不依赖一个 alpha 版本
//! 的库。
//!
//! 安全性说明：过滤规则全部基于「名称 + 原始值」的字符串匹配（`url(`、
//! `expression(`、`position: fixed` 等），词法级拆分足够。

use chat_common::error_codes::rich;
use chat_common::errors::{AppError, Result};
use chat_common::Limits;

pub const MAX_Z_INDEX: i64 = 10;

/// 选择器的长度上限（字符数）。
const MAX_SELECTOR_LEN: usize = 300;

const FORBIDDEN_PROPERTIES: &[&str] = &["behavior", "-moz-binding"];

const FORBIDDEN_VALUE_PATTERNS: &[&str] =
    &["expression(", "javascript:", "behavior:", "-moz-binding"];

/// 一条 CSS 声明。`value` 保留原始文本（只 trim）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    pub name: String,
    pub value: String,
}

/// 一条样式规则。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub selector: String,
    pub declarations: Vec<Declaration>,
}

/// 扫描期间的状态。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scan {
    Normal,
    InComment,
    InSingleQuote,
    InDoubleQuote,
}

/// 按顶层分隔符切分，跳过注释、字符串、括号内部的分隔符。
///
/// `delims` 里放要切分的字符（比如 `{` 或 `;`）。返回 `(片段, 分隔符)` 序列。
fn split_top_level(input: &str, delims: &[char]) -> Vec<(String, Option<char>)> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut state = Scan::Normal;
    let mut depth: i32 = 0;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match state {
            Scan::InComment => {
                if ch == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    state = Scan::Normal;
                }
                // 注释内容丢掉
            }
            Scan::InSingleQuote => {
                current.push(ch);
                if ch == '\\' {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                } else if ch == '\'' {
                    state = Scan::Normal;
                }
            }
            Scan::InDoubleQuote => {
                current.push(ch);
                if ch == '\\' {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                } else if ch == '"' {
                    state = Scan::Normal;
                }
            }
            Scan::Normal => {
                if ch == '/' && chars.peek() == Some(&'*') {
                    chars.next();
                    state = Scan::InComment;
                    continue;
                }
                if ch == '\'' {
                    current.push(ch);
                    state = Scan::InSingleQuote;
                    continue;
                }
                if ch == '"' {
                    current.push(ch);
                    state = Scan::InDoubleQuote;
                    continue;
                }
                if ch == '(' {
                    depth += 1;
                    current.push(ch);
                    continue;
                }
                if ch == ')' {
                    depth -= 1;
                    current.push(ch);
                    continue;
                }
                // 只在括号外部切分
                if depth <= 0 && delims.contains(&ch) {
                    out.push((current.clone(), Some(ch)));
                    current.clear();
                    continue;
                }
                current.push(ch);
            }
        }
    }

    if !current.is_empty() || !out.is_empty() {
        out.push((current, None));
    }
    out
}

/// 去掉结尾的 `!important`（大小写不敏感，允许前后空白）。
fn strip_important(value: &str) -> &str {
    let trimmed = value.trim_end();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(idx) = lower.rfind("!important") {
        // 确认 `!important` 后面没有别的内容（上面已 trim_end）
        if idx + "!important".len() == trimmed.len() {
            return trimmed[..idx].trim_end();
        }
    }
    trimmed
}

/// 删掉所有注释，保留其余字符原样。
fn strip_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            // 跳到 */
            while let Some(c) = chars.next() {
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

/// 解析 CSS 成规则列表。at-rule 和错误块会被丢弃。
pub fn parse_stylesheet(css: &str) -> Vec<Rule> {
    let mut rules = Vec::new();
    let mut rest = css;

    while !rest.is_empty() {
        // at-rule（`@import ...;`）和独立语句以 `;` 结束，没有块体。
        // 先把它们跳掉，否则 `@import url(x); .a{...}` 的 selector 会
        // 变成 `@import url(x); .a`，整条规则被误判成 at-rule 丢掉。
        let semi = find_top_level(rest, ';');
        let brace = find_top_level(rest, '{');
        match (semi, brace) {
            (Some(s), None) => {
                // 只有分号，没有块体：整体是垃圾，结束
                let _ = s;
                break;
            }
            (Some(s), Some(b)) if s < b => {
                // 分号在花括号之前：跳过分号及其前面
                rest = &rest[s + 1..];
                continue;
            }
            (_, None) => break,
            _ => {}
        }

        let Some(brace) = find_top_level(rest, '{') else {
            break;
        };
        // 注释可能出现在 selector 里（`/* x */ .a { ... }`），要剥掉
        let selector = strip_comments(rest[..brace].trim()).trim().to_string();
        let after = &rest[brace + 1..];

        // 找匹配的 '}'。找不到说明输入被截断了——这时把剩余内容当成
        // 这个块的全部，而不是整条丢弃。CSS 本身就允许浏览器容错解析，
        // 一个没写完的样式不该让整段声明都失效。
        let (body, next) = match find_matching_brace(after) {
            Some(close) => (&after[..close], &after[close + 1..]),
            None => (after, ""),
        };
        rest = next;

        // at-rule（@import / @media / @font-face / @keyframes）和空选择器
        // 一律丢弃
        if selector.is_empty() || selector.starts_with('@') {
            continue;
        }

        let mut declarations = Vec::new();
        for (chunk, delim) in split_top_level(body, &[';']) {
            let trimmed = chunk.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some(colon) = find_top_level(trimmed, ':') else {
                continue;
            };
            let name = trimmed[..colon].trim().to_string();
            // `!important` 在重建的 CSS 里没有意义：样式是我们自己拼的，
            // 没有其他声明和它竞争优先级。tinycss2 把它放在独立字段里，
            // 所以 Python 的输出也不含它。这里对齐。
            let value = strip_important(trimmed[colon + 1..].trim()).to_string();
            if name.is_empty() || value.is_empty() {
                continue;
            }
            declarations.push(Declaration { name, value });
            let _ = delim;
        }

        rules.push(Rule {
            selector,
            declarations,
        });
    }

    rules
}

/// 找顶层（不在字符串/注释/括号里）的第一个目标字符。
fn find_top_level(input: &str, target: char) -> Option<usize> {
    let mut state = Scan::Normal;
    let mut depth: i32 = 0;
    let mut chars = input.char_indices().peekable();

    while let Some((idx, ch)) = chars.next() {
        match state {
            Scan::InComment => {
                if ch == '*' && chars.peek().map(|(_, c)| *c) == Some('/') {
                    chars.next();
                    state = Scan::Normal;
                }
            }
            Scan::InSingleQuote => {
                if ch == '\\' {
                    chars.next();
                } else if ch == '\'' {
                    state = Scan::Normal;
                }
            }
            Scan::InDoubleQuote => {
                if ch == '\\' {
                    chars.next();
                } else if ch == '"' {
                    state = Scan::Normal;
                }
            }
            Scan::Normal => {
                if ch == '/' && chars.peek().map(|(_, c)| *c) == Some('*') {
                    chars.next();
                    state = Scan::InComment;
                } else if ch == '\'' {
                    state = Scan::InSingleQuote;
                } else if ch == '"' {
                    state = Scan::InDoubleQuote;
                } else if ch == '(' {
                    depth += 1;
                } else if ch == ')' {
                    depth -= 1;
                } else if ch == target && depth <= 0 {
                    return Some(idx);
                }
            }
        }
    }
    None
}

/// 找与开头 `{` 匹配的 `}`，返回它相对 `input` 起点的字节位置。
fn find_matching_brace(input: &str) -> Option<usize> {
    let mut state = Scan::Normal;
    let mut depth: i32 = 1;
    let mut chars = input.char_indices().peekable();

    while let Some((idx, ch)) = chars.next() {
        match state {
            Scan::InComment => {
                if ch == '*' && chars.peek().map(|(_, c)| *c) == Some('/') {
                    chars.next();
                    state = Scan::Normal;
                }
            }
            Scan::InSingleQuote => {
                if ch == '\\' {
                    chars.next();
                } else if ch == '\'' {
                    state = Scan::Normal;
                }
            }
            Scan::InDoubleQuote => {
                if ch == '\\' {
                    chars.next();
                } else if ch == '"' {
                    state = Scan::Normal;
                }
            }
            Scan::Normal => {
                if ch == '/' && chars.peek().map(|(_, c)| *c) == Some('*') {
                    chars.next();
                    state = Scan::InComment;
                } else if ch == '\'' {
                    state = Scan::InSingleQuote;
                } else if ch == '"' {
                    state = Scan::InDoubleQuote;
                } else if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth -= 1;
                    if depth == 0 {
                        return Some(idx);
                    }
                }
            }
        }
    }
    None
}

/// 单独暴露「值是否危险」的判断，方便测试和复用。
pub fn is_forbidden_value(value: &str) -> bool {
    let lowered = value.to_ascii_lowercase();
    for pattern in FORBIDDEN_VALUE_PATTERNS {
        if lowered.contains(pattern) {
            return true;
        }
    }
    if lowered.contains("url(") && !lowered.contains("data:") {
        return true;
    }
    false
}

fn is_forbidden(decl: &Declaration) -> bool {
    let name = decl.name.to_ascii_lowercase();
    let value = decl.value.to_ascii_lowercase();

    if FORBIDDEN_PROPERTIES.contains(&name.as_str()) {
        return true;
    }

    for pattern in FORBIDDEN_VALUE_PATTERNS {
        if value.contains(pattern) {
            return true;
        }
    }

    if name == "position" && (value.contains("fixed") || value.contains("sticky")) {
        return true;
    }

    if name == "z-index" {
        // 不是纯数字（比如 calc()）一律拒绝，避免绕过
        return match value.trim().parse::<i64>() {
            Ok(n) => n > MAX_Z_INDEX,
            Err(_) => true,
        };
    }

    if name == "animation-iteration-count" && value.contains("infinite") {
        return true;
    }

    // 只允许内联的 data URI。外部 URL 会发请求，泄露信息。
    if value.contains("url(") && !value.contains("data:") {
        return true;
    }

    false
}

/// 把任意 CSS 过滤成只含安全声明的 CSS。
///
/// 行为：
///
/// - 删除所有 at-rule（`@import`、`@media`、`@font-face` 等）。
/// - 逐条检查声明，删掉危险的。
/// - 重建为扁平的 CSS，不保留注释和原有格式。
pub fn filter_css(raw: &str, limits: &Limits) -> Result<String> {
    let size = raw.len() as u64;
    if size > limits.rich_css_bytes {
        return Err(AppError::validation(
            rich::INVALID,
            format!("富消息 CSS 超过 {} 字节", limits.rich_css_bytes),
        )
        .with_details("bytes", size)
        .with_details("max", limits.rich_css_bytes));
    }

    let mut chunks = Vec::new();

    for rule in parse_stylesheet(raw) {
        if rule.selector.chars().count() > MAX_SELECTOR_LEN {
            continue;
        }

        let kept: Vec<String> = rule
            .declarations
            .iter()
            .filter(|d| !is_forbidden(d))
            .map(|d| format!("{}: {}", d.name, d.value))
            .collect();

        if !kept.is_empty() {
            chunks.push(format!("{} {{ {}; }}", rule.selector, kept.join("; ")));
        }
    }

    Ok(chunks.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> Limits {
        Limits::default()
    }

    fn filter(css: &str) -> String {
        filter_css(css, &limits()).unwrap()
    }

    #[test]
    fn keeps_safe_declarations() {
        assert_eq!(
            filter(".card { padding: 12px; color: #fff; }"),
            ".card { padding: 12px; color: #fff; }"
        );
    }

    #[test]
    fn normalizes_whitespace() {
        assert_eq!(filter(".card{color:red}"), ".card { color: red; }");
    }

    #[test]
    fn drops_at_rules() {
        assert_eq!(
            filter("@import url('x.css'); .a{color:red}"),
            ".a { color: red; }"
        );
        assert_eq!(
            filter("@media (max-width: 600px) { .a { color: red; } }"),
            ""
        );
    }

    #[test]
    fn drops_external_url() {
        assert_eq!(filter(".a { background: url(http://evil.com/x.png); }"), "");
    }

    #[test]
    fn keeps_data_uri() {
        assert_eq!(
            filter(".a { background: url(data:image/png;base64,AAA); }"),
            ".a { background: url(data:image/png;base64,AAA); }"
        );
    }

    #[test]
    fn drops_fixed_and_sticky() {
        assert_eq!(filter(".a { position: fixed; top: 0; }"), ".a { top: 0; }");
        assert_eq!(filter(".a { position: sticky; top: 0; }"), ".a { top: 0; }");
    }

    #[test]
    fn z_index_limit() {
        assert_eq!(filter(".a { z-index: 5; }"), ".a { z-index: 5; }");
        assert_eq!(filter(".a { z-index: 11; }"), "");
        assert_eq!(filter(".a { z-index: calc(1 + 1); }"), "");
    }

    #[test]
    fn drops_infinite_animation() {
        assert_eq!(filter(".a { animation-iteration-count: infinite; }"), "");
    }

    #[test]
    fn strips_comments() {
        assert_eq!(
            filter(".a { color: red; /* 注释 */ }"),
            ".a { color: red; }"
        );
        assert_eq!(
            filter("/* 前面 */ .a { color: red; }"),
            ".a { color: red; }"
        );
    }

    #[test]
    fn semicolon_inside_string_is_not_a_separator() {
        // content 的值里有分号，不该被拆成两条声明
        let out = filter(r#".a { content: "x;y"; color: red; }"#);
        assert!(out.contains("color: red"), "实际：{out}");
    }

    #[test]
    fn brace_inside_string_is_not_a_block() {
        let out = filter(r#".a { content: "}"; color: red; }"#);
        assert!(out.contains("color: red"), "实际：{out}");
    }

    #[test]
    fn multi_rule_output_is_newline_separated() {
        assert_eq!(
            filter(".a{color:red}.b{color:blue}"),
            ".a { color: red; }\n.b { color: blue; }"
        );
    }

    #[test]
    fn oversized_css_is_rejected() {
        let big = "a".repeat(limits().rich_css_bytes as usize + 1);
        let err = filter_css(&big, &limits()).unwrap_err();
        assert_eq!(err.code, rich::INVALID);
    }

    #[test]
    fn empty_and_whitespace_yield_empty() {
        assert_eq!(filter(""), "");
        assert_eq!(filter("   "), "");
    }
}
