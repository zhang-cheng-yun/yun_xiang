//! 把富消息的 HTML 转成纯文本。
//!
//! 为什么平台侧要做这件事
//! ----------------------
//! 富消息的 HTML 是给浏览器渲染的。但读消息的一方（尤其是 AI）需要的往往
//! 只是「这条消息说了什么」。让它自己写正则去剥标签，是重复劳动，而且每个
//! agent 写得都不一样。
//!
//! 为什么不追求完美
//! ----------------
//! 这是一个**有损**转换：表格的列变成空格分隔、`pf-tabs` 里所有页签的文字
//! 都会出现、图片和图表变成空、样式和按钮全部丢失。对「让模型读内容」这个
//! 用途够用；要精确还原请用 HTML。
//!
//! 实现上和 Python 版**用同一组正则**，这样两边的输出能逐字节对齐。
//! 换成正则以外的做法（比如用 html5ever 解析）会更「正确」，但会和 Python
//! 产生差异，而 golden test 的判据就是「和 Python 一致」。

use std::sync::OnceLock;

use regex::Regex;

fn cell_end() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // 单元格结束补空格，否则表格会挤成 "项目完成需求8"
    RE.get_or_init(|| Regex::new(r"</t[dh]\s*>").expect("cell_end 正则有误"))
}

fn block_end() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)<(br|/p|/div|/li|/tr|/h[1-6])\b[^>]*>").expect("block_end 正则有误")
    })
}

fn any_tag() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<[^>]+>").expect("any_tag 正则有误"))
}

fn multi_space() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[ \t]{2,}").expect("multi_space 正则有误"))
}

fn multi_newline() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\n{2,}").expect("multi_newline 正则有误"))
}

/// 剥掉标签，保留可读的换行和空格。
///
/// 和 Python 的 `chatsrv.domain.richtext.plain_text.plain_text_of` 行为一致。
pub fn plain_text_of(html: &str) -> String {
    if html.is_empty() {
        return String::new();
    }

    let text = cell_end().replace_all(html, " ");
    let text = block_end().replace_all(&text, "\n");
    let text = any_tag().replace_all(&text, "");
    let text = multi_space().replace_all(&text, " ");
    let text = multi_newline().replace_all(&text, "\n");

    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_simple_tags() {
        assert_eq!(plain_text_of("<p>hello</p>"), "hello");
    }

    #[test]
    fn plain_text_passes_through() {
        assert_eq!(plain_text_of("hello"), "hello");
    }

    #[test]
    fn empty_input_gives_empty() {
        assert_eq!(plain_text_of(""), "");
        assert_eq!(plain_text_of("   "), "");
    }

    #[test]
    fn block_elements_become_newlines() {
        assert_eq!(plain_text_of("<div>a</div><div>b</div>"), "a\nb");
        assert_eq!(plain_text_of("<p>a</p><p>b</p>"), "a\nb");
    }

    #[test]
    fn table_cells_get_spaces() {
        assert_eq!(
            plain_text_of("<table><tr><td>a</td><td>b</td></tr></table>"),
            "a b"
        );
    }

    #[test]
    fn consecutive_whitespace_collapses() {
        assert_eq!(plain_text_of("a   b"), "a b");
        assert_eq!(plain_text_of("a\t\tb"), "a b");
        assert_eq!(plain_text_of("a\n\n\nb"), "a\nb");
    }

    #[test]
    fn attribute_containing_gt_is_truncated() {
        // 已知限制：`<[^>]+>` 遇到属性值里的 `>` 会提前结束标签匹配，
        // 于是 `title='a > b'` 的后半截会漏成正文。
        //
        // Python 版用的是同一个正则，输出完全一样（golden test 里有这个样本）。
        // 这里保留这个行为而不是「修好」它：修了就和 Python 不一致，而协议
        // 已经冻结。真要修，两边一起改成用 html5ever 解析。
        assert_eq!(plain_text_of("<div title='a > b'>text</div>"), "b'>text");
    }

    #[test]
    fn uppercase_tags_are_stripped() {
        assert_eq!(plain_text_of("<DIV>A</DIV>"), "A");
    }

    #[test]
    fn structural_only_html_gives_empty() {
        assert_eq!(plain_text_of("<div></div>"), "");
    }
}
