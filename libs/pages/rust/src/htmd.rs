use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use htmd::element_handler::{HandlerResult, Handlers};
use htmd::options::{BulletListMarker, Options};
use htmd::{Element, HtmlToMarkdown, Node};
use markup5ever_rcdom::NodeData;

use crate::convert::{Convert, Converted, Heading, OverBound, Page};
use crate::keys::ConvertBounds;
use crate::text;

const DROPPED: [&str; 6] = ["head", "script", "style", "noscript", "template", "svg"];
const ZERO_WIDTH: [char; 5] = ['\u{200B}', '\u{200C}', '\u{200D}', '\u{2060}', '\u{FEFF}'];

fn tag(node: &Node) -> Option<&str> {
    match &node.data {
        NodeData::Element { name, .. } => Some(&name.local),
        _ => None,
    }
}

fn attr(node: &Node, key: &str) -> Option<String> {
    match &node.data {
        NodeData::Element { attrs, .. } => attrs
            .borrow()
            .iter()
            .find(|a| &*a.name.local == key)
            .map(|a| a.value.to_string()),
        _ => None,
    }
}

fn parent(node: &Rc<Node>) -> Option<Rc<Node>> {
    let weak = node.parent.take();
    let up = weak.as_ref().and_then(std::rc::Weak::upgrade);
    node.parent.set(weak);
    up
}

fn has_ancestor(node: &Rc<Node>, tags: &[&str]) -> bool {
    let mut cur = parent(node);
    while let Some(p) = cur {
        if tag(&p).is_some_and(|t| tags.contains(&t)) {
            return true;
        }
        cur = parent(&p);
    }
    false
}

const HEADINGS: [&str; 6] = ["h1", "h2", "h3", "h4", "h5", "h6"];

fn raw_text(node: &Rc<Node>, out: &mut String) {
    for child in node.children.borrow().iter() {
        match &child.data {
            NodeData::Text { contents } => out.push_str(&contents.borrow()),
            NodeData::Element { name, .. } => match &*name.local {
                "br" => out.push('\n'),
                t if DROPPED.contains(&t) => {}
                _ => raw_text(child, out),
            },
            _ => {}
        }
    }
}

fn one_line(s: &str) -> String {
    s.chars()
        .filter(|c| !ZERO_WIDTH.contains(c))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn language(class: Option<String>) -> Option<String> {
    class?
        .split_whitespace()
        .find_map(|c| c.strip_prefix("language-").map(str::to_string))
        .filter(|l| !l.is_empty())
}

fn fence(text: &str) -> String {
    let (mut run, mut longest) = (0, 0);
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    "`".repeat(3.max(longest + 1))
}

fn pre(el: &Element) -> Option<HandlerResult> {
    let mut text = String::new();
    raw_text(el.node, &mut text);
    let text = text.strip_suffix('\n').unwrap_or(&text);
    if text.trim().is_empty() {
        return None;
    }
    let code = el
        .node
        .children
        .borrow()
        .iter()
        .find(|c| tag(c) == Some("code"))
        .cloned();
    let lang = code
        .and_then(|c| language(attr(&c, "class")))
        .or_else(|| language(attr(el.node, "class")))
        .filter(|language| !language.contains('`'))
        .unwrap_or_default();
    let f = fence(text);
    Some(format!("\n\n{f}{lang}\n{text}\n{f}\n\n").into())
}
fn escape_closing_hashes(text: &str) -> String {
    let head = text.trim_end_matches('#');
    if head.len() == text.len() || !(head.is_empty() || head.ends_with(' ')) {
        return text.to_string();
    }
    format!("{head}\\{}", &text[head.len()..])
}

fn heading(h: &dyn Handlers, el: &Element) -> Option<HandlerResult> {
    let level: usize = el.tag[1..].parse().ok()?;
    let text = one_line(&h.walk_children(el.node).content);
    if text.is_empty() {
        return None;
    }
    Some(
        format!(
            "\n\n{} {}\n\n",
            "#".repeat(level),
            escape_closing_hashes(&text)
        )
        .into(),
    )
}

fn link(h: &dyn Handlers, el: Element) -> Option<HandlerResult> {
    if has_ancestor(el.node, &HEADINGS) {
        Some(h.walk_children(el.node))
    } else {
        h.fallback(el)
    }
}

fn image(h: &dyn Handlers, el: Element) -> Option<HandlerResult> {
    if has_ancestor(el.node, &HEADINGS) {
        None
    } else {
        h.fallback(el)
    }
}

fn rows(table: &Rc<Node>) -> Vec<Rc<Node>> {
    let mut out = Vec::new();
    for child in table.children.borrow().iter() {
        match tag(child) {
            Some("tr") => out.push(child.clone()),
            Some("thead" | "tbody" | "tfoot") => out.extend(
                child
                    .children
                    .borrow()
                    .iter()
                    .filter(|r| tag(r) == Some("tr"))
                    .cloned(),
            ),
            _ => {}
        }
    }
    out
}

struct Budget {
    left: AtomicU64,
    over: AtomicBool,
}

impl Budget {
    fn starting_at(bound: u64) -> Self {
        Self {
            left: AtomicU64::new(bound),
            over: AtomicBool::new(false),
        }
    }

    fn reset(&self, bound: u64) {
        self.left.store(bound, Ordering::Relaxed);
        self.over.store(false, Ordering::Relaxed);
    }

    fn spend(&self, bytes: Option<u64>) -> bool {
        let left = self.left.load(Ordering::Relaxed);
        match bytes {
            Some(bytes) if bytes <= left => {
                self.left.store(left - bytes, Ordering::Relaxed);
                true
            }
            _ => {
                self.over.store(true, Ordering::Relaxed);
                false
            }
        }
    }
}

fn table_size(widths: &[usize], rows: usize, beyond: usize, captions: &[usize]) -> Option<u64> {
    let mut row = 2u64;
    for width in widths {
        row = row.checked_add(u64::try_from(*width).ok()?.checked_add(3)?)?;
    }
    let mut size = row.checked_mul(u64::try_from(rows).ok()?.checked_add(1)?)?;
    size = size.checked_add(u64::try_from(beyond).ok()?)?;
    for caption in captions {
        size = size.checked_add(u64::try_from(*caption).ok()?.checked_add(2)?)?;
    }
    Some(size)
}

fn table(budget: &Budget, h: &dyn Handlers, el: Element) -> Option<HandlerResult> {
    if has_ancestor(el.node, &["td", "th"]) {
        return h.fallback(el);
    }
    let grid: Vec<Vec<String>> = rows(el.node)
        .iter()
        .map(|r| {
            r.children
                .borrow()
                .iter()
                .filter(|c| matches!(tag(c), Some("td" | "th")))
                .map(|c| one_line(&h.walk_children(c).content).replace('|', "&#124;"))
                .collect()
        })
        .filter(|r: &Vec<String>| !r.is_empty())
        .collect();
    let cols = grid.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return h.fallback(el);
    }
    let mut widths = vec![0; cols];
    let mut beyond = 0;
    for r in &grid {
        for (i, c) in r.iter().enumerate() {
            let characters = c.chars().count();
            widths[i] = widths[i].max(characters);
            beyond += c.len() - characters;
        }
    }
    let captions: Vec<String> = el
        .node
        .children
        .borrow()
        .iter()
        .filter(|c| tag(c) == Some("caption"))
        .map(|caption| one_line(&h.walk_children(caption).content))
        .filter(|text| !text.is_empty())
        .collect();
    let caption_bytes: Vec<usize> = captions.iter().map(String::len).collect();
    if !budget.spend(table_size(&widths, grid.len(), beyond, &caption_bytes)) {
        return None;
    }
    let line = |r: &[String]| {
        let mut s = String::from("|");
        for (i, w) in widths.iter().enumerate() {
            let c = r.get(i).map_or("", String::as_str);
            s.push_str(&format!(" {c}{} |", " ".repeat(w - c.chars().count())));
        }
        s.push('\n');
        s
    };
    let mut md = String::from("\n\n");
    for text in &captions {
        md.push_str(&format!("{text}\n\n"));
    }
    md.push_str(&line(&grid[0]));
    md.push('|');
    for w in &widths {
        md.push_str(&format!(" {} |", "-".repeat(*w)));
    }
    md.push('\n');
    for r in &grid[1..] {
        md.push_str(&line(r));
    }
    md.push('\n');
    Some(md.into())
}

fn converter(budget: &Arc<Budget>) -> HtmlToMarkdown {
    let budget = Arc::clone(budget);
    HtmlToMarkdown::builder()
        .options(Options {
            bullet_list_marker: BulletListMarker::Dash,
            ul_bullet_spacing: 1,
            ol_number_spacing: 1,
            ..Options::default()
        })
        .skip_tags(DROPPED.to_vec())
        .add_handler(vec!["pre"], |_: &dyn Handlers, el: Element| pre(&el))
        .add_handler(HEADINGS.to_vec(), |h: &dyn Handlers, el: Element| {
            heading(h, &el)
        })
        .add_handler(vec!["a"], link)
        .add_handler(vec!["img"], image)
        .add_handler(vec!["table"], move |h: &dyn Handlers, el: Element| {
            table(&budget, h, el)
        })
        .build()
}

fn find_all(node: &Rc<Node>, name: &str, out: &mut Vec<Rc<Node>>) {
    for child in node.children.borrow().iter() {
        match tag(child) {
            Some(t) if DROPPED.contains(&t) => {}
            Some(t) if t == name => {
                out.push(child.clone());
                find_all(child, name, out);
            }
            _ => find_all(child, name, out),
        }
    }
}

fn page_headings(node: &Rc<Node>, out: &mut Vec<Heading>) {
    for child in node.children.borrow().iter() {
        match tag(child) {
            Some(t) if DROPPED.contains(&t) => {}
            Some(t) if HEADINGS.contains(&t) => {
                let mut s = String::new();
                raw_text(child, &mut s);
                out.push(Heading {
                    level: t.as_bytes()[1] - b'0',
                    text: one_line(&s),
                });
            }
            _ => page_headings(child, out),
        }
    }
}

fn finish(markdown: &str) -> String {
    let mut unix = text::line_feeds(markdown);
    unix.truncate(unix.trim_end().len());
    if !unix.is_empty() {
        unix.push('\n');
    }
    unix
}

fn nests_deeper_than(root: &Rc<Node>, depth: usize) -> bool {
    let mut open = vec![(Rc::clone(root), 0usize)];
    while let Some((node, level)) = open.pop() {
        for child in node.children.borrow().iter() {
            if tag(child).is_some() {
                if level + 1 > depth {
                    return true;
                }
                open.push((Rc::clone(child), level + 1));
            }
        }
    }
    false
}

pub struct Htmd;

impl Convert for Htmd {
    fn convert(&self, html: &str, bounds: &ConvertBounds) -> Result<Converted, OverBound> {
        let bound = bounds.size;
        let budget = Arc::new(Budget::starting_at(bound));
        let c = converter(&budget);
        let tree = c
            .html_to_tree(html)
            .expect("html5ever never fails on a &str");
        if nests_deeper_than(&tree, bounds.depth) {
            return Err(OverBound::Depth);
        }
        let mut headings = Vec::new();
        page_headings(&tree, &mut headings);
        let markdown = finish(&c.tree_to_markdown(&tree));
        if budget.over.load(Ordering::Relaxed) || markdown.len() as u64 > bound {
            return Err(OverBound::Size);
        }
        budget.reset(bound);
        let one = |name| {
            let mut v = Vec::new();
            find_all(&tree, name, &mut v);
            (v.len() == 1).then(|| v.remove(0))
        };
        let content_node = one("main").or_else(|| {
            let mut mains = Vec::new();
            find_all(&tree, "main", &mut mains);
            if mains.is_empty() {
                one("article")
            } else {
                None
            }
        });
        let content = content_node
            .map(|n| finish(&c.tree_to_markdown(&n)))
            .filter(|content| {
                !budget.over.load(Ordering::Relaxed) && content.len() as u64 <= bound
            });
        Ok(Converted {
            markdown,
            page: Page { headings, content },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Htmd, table_size};
    use crate::convert::{Convert, Converted, OverBound};
    use crate::keys::ConvertBounds;

    const BIG: u64 = 1 << 30;

    fn bounds(size: u64) -> ConvertBounds {
        ConvertBounds { size, depth: 256 }
    }

    fn convert(html: &str) -> Converted {
        Htmd.convert(html, &bounds(BIG)).expect("within the bound")
    }

    fn md(html: &str) -> String {
        convert(html).markdown
    }

    fn has_line(md: &str, line: &str) -> bool {
        md.lines().any(|l| l == line)
    }

    #[test]
    fn each_page_fixture_converts_byte_for_byte() {
        for (name, html, markdown) in [
            (
                "code",
                include_str!("../fixtures/pages/code.html"),
                include_str!("../fixtures/pages/code.md"),
            ),
            (
                "escapes",
                include_str!("../fixtures/pages/escapes.html"),
                include_str!("../fixtures/pages/escapes.md"),
            ),
            (
                "headings",
                include_str!("../fixtures/pages/headings.html"),
                include_str!("../fixtures/pages/headings.md"),
            ),
            (
                "main",
                include_str!("../fixtures/pages/main.html"),
                include_str!("../fixtures/pages/main.md"),
            ),
            (
                "tables",
                include_str!("../fixtures/pages/tables.html"),
                include_str!("../fixtures/pages/tables.md"),
            ),
        ] {
            assert_eq!(convert(html).markdown, markdown, "{name}");
        }
    }
    #[test]
    fn heading_self_link_keeps_code_span() {
        let m = md(r##"<h2 id="x"><a href="#x">The <code>[package]</code> section</a></h2>"##);
        assert!(has_line(&m, "## The `[package]` section"), "{m}");
    }

    #[test]
    fn heading_with_break_and_block() {
        let m = md(
            r##"<h3>Sub<br>heading</h3><h2><div><a href="#b">&#8203;</a></div>Bundled skills</h2>"##,
        );
        assert!(has_line(&m, "### Sub heading"), "{m}");
        assert!(has_line(&m, "## Bundled skills"), "{m}");
    }

    #[test]
    fn empty_headings_make_no_line() {
        let m = md(r##"<h4></h4><h4><a href="#y"><img src="link.svg"></a></h4><p>x</p>"##);
        assert!(!m.lines().any(|l| l.starts_with("#### ")), "{m}");
    }

    #[test]
    fn bare_pre_is_fenced() {
        let m = md(r#"<pre><span class="kw">func</span> main() {}</pre>"#);
        assert_eq!(m, "```\nfunc main() {}\n```\n");
    }

    #[test]
    fn fence_outgrows_backticks_and_takes_language() {
        let m = md(r#"<pre><code class="language-rust">// ```</code></pre>"#);
        assert_eq!(m, "````rust\n// ```\n````\n");
    }

    #[test]
    fn a_code_blocks_language_that_holds_a_backtick_is_left_out() {
        let m = md("<pre><code class=\"language-x`y\">a\n# b</code></pre>");
        let lines: Vec<&str> = m.lines().collect();
        assert_eq!(lines.first(), Some(&"```"), "{m}");
        assert_eq!(lines.last(), Some(&"```"), "{m}");
        let mut fences = crate::lines::Fences::default();
        let outside: Vec<bool> = lines.iter().map(|line| fences.outside(line)).collect();
        let at = lines
            .iter()
            .position(|line| *line == "# b")
            .expect("a line");
        assert!(!outside[at], "{m}");
        assert_eq!(
            md(r#"<pre><code class="language-rust">a</code></pre>"#),
            "```rust\na\n```\n"
        );
        assert_eq!(
            md("<pre class=\"language-rust\"><code class=\"language-a`b\">x</code></pre>"),
            "```\nx\n```\n"
        );
    }

    #[test]
    fn language_on_pre_and_on_code() {
        assert_eq!(
            md(r#"<pre class="x language-go">a</pre>"#),
            "```go\na\n```\n"
        );
        assert_eq!(
            md(r#"<pre class="language-sh"><code class="language-go">a</code></pre>"#),
            "```go\na\n```\n"
        );
    }

    #[test]
    fn pre_keeps_whitespace() {
        let m = md("<pre>a\n  b\n\n    c</pre>");
        assert_eq!(m, "```\na\n  b\n\n    c\n```\n");
    }

    #[test]
    fn pre_in_a_list_item_stays_fenced() {
        let m = md("<ul><li>step<pre>run it\n  now</pre></li><li>next</li></ul>");
        let lines: Vec<&str> = m.lines().collect();
        let open = lines.iter().position(|l| l.trim() == "```").unwrap();
        assert!(lines[open + 1].trim() == "run it", "{m}");
        assert!(lines[open + 3].trim() == "```", "{m}");
        assert!(
            has_line(&m, "- next") || lines.iter().any(|l| l.starts_with("- next")),
            "{m}"
        );
    }

    #[test]
    fn table_with_header() {
        let m = md(
            "<table><tr><th>Key</th><th>Type</th></tr><tr><td>name</td><td>string | null</td></tr></table>",
        );
        let rows: Vec<&str> = m.lines().filter(|l| l.starts_with('|')).collect();
        assert_eq!(rows.len(), 3, "{m}");
        assert!(rows[0].contains("Key") && rows[0].contains("Type"));
        assert!(rows[1].contains("---"));
        assert!(rows[2].contains("name") && rows[2].contains("string"));
        assert!(
            rows[2].contains("string \\| null") || rows[2].contains("&#124;"),
            "{m}"
        );
    }

    #[test]
    fn table_without_header_uses_first_row() {
        let m = md("<table><tr><td>no</td><td>head</td></tr><tr><td>a</td><td>b</td></tr></table>");
        let rows: Vec<&str> = m.lines().filter(|l| l.starts_with('|')).collect();
        assert_eq!(rows.len(), 3, "{m}");
        assert!(rows[0].contains("no") && rows[0].contains("head"));
        assert!(rows[1].contains("---"));
        assert!(rows[2].contains('a') && rows[2].contains('b'));
        assert!(!m.lines().any(|l| l.trim() == "no"));
    }

    #[test]
    fn headerless_table_escapes_pipe_and_joins_lines() {
        let m = md("<table><tr><td>a | b</td><td>x<br>y</td></tr></table>");
        let row = m.lines().find(|l| l.starts_with('|')).unwrap();
        assert!(row.contains("a &#124; b"), "{m}");
        assert_eq!(row.matches('|').count(), 3, "{m}");
        assert!(row.contains("x y"), "{m}");
    }

    #[test]
    fn nested_table_stays_on_one_row() {
        let m = md(
            "<table><tr><td>outer</td><td><table><tr><td>in1</td><td>in2</td></tr></table></td></tr><tr><td>c</td><td>d</td></tr></table>",
        );
        let rows: Vec<&str> = m.lines().filter(|l| l.starts_with('|')).collect();
        assert!(
            rows.iter()
                .any(|r| r.contains("outer") && r.contains("in1")),
            "{m}"
        );
        assert!(
            rows.iter().any(|r| r.contains('c') && r.contains('d')),
            "{m}"
        );
    }

    #[test]
    fn dropped_elements_leave_no_text() {
        let m = md(
            "<html><head><title>T1tle</title><style>.s1{}</style><script>var s2;</script></head><body><script>var s3;</script><noscript>n0s</noscript><template>t3m</template><svg><text>sv9</text></svg><p>kept</p></body></html>",
        );
        assert_eq!(m, "kept\n");
    }

    #[test]
    fn navigation_is_kept() {
        let m = md(r#"<nav><ul><li><a href="/">Home</a></li></ul></nav><main><p>x</p></main>"#);
        assert!(has_line(&m, "- [Home](/)"), "{m}");
    }

    #[test]
    fn ordered_lists_escapes_and_final_newline() {
        let m = md("<ol><li>a</li><li>b</li></ol><p>1. not a list</p>");
        assert!(has_line(&m, "1. a"), "{m}");
        assert!(!has_line(&m, "1. not a list"), "{m}");
        assert!(m.ends_with('\n') && !m.ends_with("\n\n"));
        assert!(!m.contains('\r'));
    }

    #[test]
    fn content_falls_back_to_the_only_article() {
        let c = convert("<p>a</p><article><p>b</p></article>");
        assert_eq!(c.page.content.as_deref(), Some("b\n"));
        let c = convert("<article><p>a</p></article><article><p>b</p></article>");
        assert_eq!(c.page.content, None);
    }

    #[test]
    fn two_mains_have_no_content() {
        let c = convert("<main><p>a</p></main><main><p>b</p></main><article><p>c</p></article>");
        assert_eq!(c.page.content, None);
    }

    #[test]
    fn no_main_or_article_has_no_content() {
        assert_eq!(convert("<p>a</p>").page.content, None);
    }

    #[test]
    fn convert_normalizes_crlf() {
        let m = md("<pre>a\r\nb</pre>");
        assert!(!m.contains('\r'), "{m:?}");
        assert!(m.ends_with("```\n"));
    }

    #[test]
    fn row_headers_keep_every_cell() {
        let m = md(
            r#"<table><tr><th scope="row">Name</th><td>x1</td></tr><tr><th scope="row">Age</th><td>y2</td></tr></table>"#,
        );
        for t in ["Name", "x1", "Age", "y2"] {
            assert!(m.contains(t), "{t} in {m}");
        }
        assert_eq!(m.lines().filter(|l| l.starts_with('|')).count(), 3, "{m}");
    }

    #[test]
    fn thead_and_tbody_headers_keep_every_cell() {
        let m = md(
            "<table><thead><tr><th>K</th><th>V</th></tr></thead><tbody><tr><th>name</th><td>x3</td></tr></tbody></table>",
        );
        for t in ["K", "V", "name", "x3"] {
            assert!(m.contains(t), "{t} in {m}");
        }
    }

    #[test]
    fn two_thead_rows_keep_both() {
        let m = md(
            "<table><thead><tr><th>a1</th><th>b1</th></tr><tr><th>a2</th><th>b2</th></tr></thead><tbody><tr><td>c</td><td>d</td></tr></tbody></table>",
        );
        for t in ["a1", "b1", "a2", "b2"] {
            assert!(m.contains(t), "{t} in {m}");
        }
    }

    #[test]
    fn caption_is_its_own_paragraph_before_the_table() {
        let m = md("<table><caption>Prices</caption><tr><td>a</td><td>b</td></tr></table>");
        assert!(m.starts_with("Prices\n\n| a"), "{m}");
    }

    #[test]
    fn closing_hash_run_in_a_heading_is_escaped() {
        let m = md("<h2>Section #</h2><h3>#</h3><h2>C#</h2>");
        assert!(has_line(&m, "## Section \\#"), "{m}");
        assert!(has_line(&m, "### \\#"), "{m}");
        assert!(has_line(&m, "## C#"), "{m}");
    }

    const BOUND: u64 = 64 * 1024;

    fn table_of(wide: &str, others: usize) -> String {
        let rows = std::iter::once(wide)
            .chain(std::iter::repeat_n("x", others))
            .map(|cell| format!("<tr><td>{cell}</td></tr>"))
            .collect::<String>();
        format!("<table>{rows}</table>")
    }

    fn laid_out(html: &str, size: u64) -> Result<Converted, OverBound> {
        Htmd.convert(html, &bounds(size))
    }

    #[test]
    fn a_table_whose_bytes_would_pass_what_the_budget_has_left_is_refused() {
        let wide = "x".repeat(2_000);
        assert_eq!(
            laid_out(&table_of(&wide, 2_000), BOUND),
            Err(OverBound::Size)
        );
        let twenty = laid_out(&table_of(&wide, 20), BOUND).expect("fits");
        assert!(twenty.markdown.len() < BOUND as usize);

        let two_bytes = "\u{e9}".repeat(2_000);
        let all_wide = format!(
            "<table>{}</table>",
            format!("<tr><td>{two_bytes}</td></tr>").repeat(20)
        );
        let by_characters = 21 * (2_000 + 5);
        assert!(by_characters < BOUND as usize);
        assert_eq!(laid_out(&all_wide, BOUND), Err(OverBound::Size));

        let two = format!("{0}{0}", table_of(&wide, 20));
        assert_eq!(laid_out(&two, BOUND), Err(OverBound::Size));

        let inside = format!("<p>x</p><main>{}</main>", table_of(&wide, 20));
        let page = laid_out(&inside, BOUND).expect("a table counts once a page");
        let content = page.page.content.expect("the content");
        assert!(content.len() as u64 > BOUND / 2 && content.contains(&wide));

        let in_a_heading = format!("<h2>{}</h2>", table_of(&wide, 2_000));
        assert_eq!(laid_out(&in_a_heading, BOUND), Err(OverBound::Size));
        let hundred = "y".repeat(380);
        let heading_table = format!("<h2>{}</h2>", table_of(&hundred, 100));
        let one = laid_out(&heading_table, BOUND).expect("each alone fits");
        assert!(one.markdown.len() < 3_000);
        let both = format!("{heading_table}{heading_table}");
        assert_eq!(laid_out(&both, BOUND), Err(OverBound::Size));
    }

    #[test]
    fn a_page_nested_deeper_than_the_depth_is_refused_before_anything_recurses() {
        let nest = |divs: usize| format!("{}word{}", "<div>".repeat(divs), "</div>".repeat(divs));
        let depth = |depth: usize| ConvertBounds { size: BIG, depth };
        assert!(Htmd.convert(&nest(6), &depth(8)).is_ok());
        assert_eq!(Htmd.convert(&nest(7), &depth(8)), Err(OverBound::Depth));
        let svg = format!("<svg>{}{}</svg>", "<g>".repeat(10), "</g>".repeat(10));
        let page = format!("{}{svg}", nest(6));
        assert_eq!(Htmd.convert(&page, &depth(8)), Err(OverBound::Depth));

        let objects = format!(
            "{}x{}",
            "<object>".repeat(50_000),
            "</object>".repeat(50_000)
        );
        assert_eq!(on_a_small_stack(objects), Err(OverBound::Depth));
    }

    fn on_a_small_stack(html: String) -> Result<Converted, OverBound> {
        std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || {
                Htmd.convert(
                    &html,
                    &ConvertBounds {
                        size: BIG,
                        depth: 256,
                    },
                )
            })
            .expect("a thread")
            .join()
            .expect("no overflow")
    }

    #[test]
    fn what_stands_in_a_dropped_element_counts_in_the_depth_the_renderer_walks() {
        let captioned = |inner: usize| {
            format!(
                "<table><caption>Beds<svg>{}{}</svg></caption></table>",
                "<g>".repeat(inner),
                "</g>".repeat(inner)
            )
        };
        assert_eq!(on_a_small_stack(captioned(100_000)), Err(OverBound::Depth));
        let small = on_a_small_stack(captioned(2)).expect("two elements convert");
        assert!(small.markdown.contains("Beds"), "{}", small.markdown);
    }

    #[test]
    fn the_renderer_keeps_inside_a_threads_stack_at_twice_the_depths_top() {
        let blockquotes = format!(
            "{}word{}",
            "<blockquote>".repeat(510),
            "</blockquote>".repeat(510)
        );
        let lists = format!("{}word{}", "<ul><li>".repeat(255), "</li></ul>".repeat(255));
        let bold = format!("<p>{}word{}</p>", "<b>".repeat(509), "</b>".repeat(509));
        for (what, html) in [
            ("blockquote", blockquotes),
            ("ul and li", lists),
            ("b", bold),
        ] {
            let (html, name) = (html, what);
            let (converted, one_less) = std::thread::Builder::new()
                .stack_size(2 << 20)
                .spawn(move || {
                    let at = |depth| Htmd.convert(&html, &ConvertBounds { size: BIG, depth });
                    (at(512), at(511))
                })
                .expect("a thread")
                .join()
                .unwrap_or_else(|_| panic!("{name} overflowed the stack"));
            assert!(converted.expect(name).markdown.contains("word"), "{name}");
            assert_eq!(one_less, Err(OverBound::Depth), "{name}");
        }
    }

    #[test]
    fn the_contents_render_has_a_budget_of_its_own_and_never_refuses_the_page() {
        let wide = "x".repeat(2_000);
        let page = |others: usize| format!("<pre><main>{}</main></pre>", table_of(&wide, others));
        let big = laid_out(&page(2_000), BOUND).expect("the pre is raw text");
        assert_eq!(big.page.content, None);
        assert!(big.markdown.contains("```"));
        let small = laid_out(&page(20), BOUND).expect("converts");
        let content = small.page.content.expect("a content");
        assert!(content.contains(&wide) && content.contains("| ---"));
        let heading = format!(
            "<pre><main><h2>{}</h2></main></pre>",
            table_of(&wide, 2_000)
        );
        let converted = laid_out(&heading, BOUND).expect("the pre is raw text");
        assert_eq!(converted.page.content, None);
    }

    #[test]
    fn a_tables_size_is_its_rows_its_rule_and_its_captions() {
        assert_eq!(table_size(&[1, 2], 2, 1, &[4]), Some(40));
        assert_eq!(table_size(&[usize::MAX], 1, 0, &[]), None);
        let page = "<table><caption>Beds</caption><tr><td>\u{e9}</td><td>bb</td></tr><tr><td>c</td></tr></table>";
        assert_eq!(laid_out(page, BIG).expect("converts").markdown.len(), 40);
        let column = |cell: usize| {
            format!(
                "<table><tr><td>{}</td></tr><tr><td>x</td></tr><tr><td>x</td></tr></table>",
                "y".repeat(cell)
            )
        };
        let fits = laid_out(&column(251), 1024).expect("exactly the bound");
        assert_eq!(fits.markdown.len(), 1024);
        assert_eq!(laid_out(&column(252), 1024), Err(OverBound::Size));
        let cells = "<td>x</td>".repeat(3_000);
        let rows = "<tr><td>x</td></tr>".repeat(3_000);
        let sprawl = format!("<table><tr>{cells}</tr>{rows}</table>");
        assert_eq!(laid_out(&sprawl, BOUND), Err(OverBound::Size));
    }

    #[test]
    fn a_carriage_return_in_a_pages_text_is_a_line_end() {
        for html in ["<pre>a&#13;b</pre>", "<pre>a&#13;&#10;b</pre>"] {
            let page = convert(html);
            assert_eq!(page.markdown, "```\na\nb\n```\n", "{html}");
            let inside = convert(&format!("<main>{html}</main>"));
            let content = inside.page.content.expect("the content");
            assert!(
                !content.contains('\r') && content.contains("a\nb"),
                "{html}"
            );
        }
    }

    #[test]
    fn what_stands_in_a_dropped_element_is_neither_a_heading_nor_the_content() {
        let page = convert(
            "<svg><foreignObject><h2>Inside</h2><main><p>in</p></main></foreignObject></svg>\
             <h2>Kept</h2><article><p>art</p></article>",
        );
        let texts: Vec<&str> = page.page.headings.iter().map(|h| h.text.as_str()).collect();
        assert_eq!(texts, ["Kept"]);
        assert_eq!(page.page.content.as_deref(), Some("art\n"));
    }

    #[test]
    fn markdown_over_the_bound_is_refused() {
        let paragraph = "<p>".to_owned() + &"y".repeat(99) + "</p>";
        let page = |count: usize| paragraph.repeat(count);
        assert!(Htmd.convert(&page(300), &bounds(BOUND)).is_ok());
        assert_eq!(
            Htmd.convert(&page(700), &bounds(BOUND)),
            Err(OverBound::Size)
        );
        let exact = "z".repeat(BOUND as usize - 1);
        let html = format!("<p>{exact}</p>");
        assert!(Htmd.convert(&html, &bounds(BOUND)).is_ok());
        let html = format!("<p>{exact}z</p>");
        assert_eq!(Htmd.convert(&html, &bounds(BOUND)), Err(OverBound::Size));
    }

    #[test]
    fn the_content_is_the_only_main_or_with_no_main_the_only_article() {
        let content = |html: &str| convert(html).page.content;
        assert_eq!(
            content("<h1>Site</h1><main><p>a</p></main><article><p>b</p></article>").as_deref(),
            Some("a\n")
        );
        assert_eq!(
            content("<p>x</p><article><p>b</p></article>").as_deref(),
            Some("b\n")
        );
        assert_eq!(
            content("<main><p>a</p></main><main><p>b</p></main><article><p>c</p></article>"),
            None
        );
        assert_eq!(
            content("<template><main><p>a</p></main></template><article><p>b</p></article>")
                .as_deref(),
            Some("b\n")
        );
        assert_eq!(
            content("<p>x</p><template><main><p>a</p></main></template>"),
            None
        );
    }
}
