use bilbo_pages::convert::{Convert, Converted, Heading, Page};
use bilbo_pages::htmd::Htmd;
use bilbo_pages::keys::{Advice, ConvertBounds};
use bilbo_pages::media::ReadAs;
use bilbo_pages::suggest::{Suggestion, Warning, suggest};

fn convert(html: &str) -> Converted {
    Htmd.convert(
        html,
        &ConvertBounds {
            size: 1 << 30,
            depth: 256,
        },
    )
    .expect("within the bound")
}

fn suggestion(converted: &Converted) -> Suggestion {
    let advice = Advice {
        headings_listed: 10,
        navigation_lines: 5,
        column_gap: 4,
        column_share: 0.3,
    };
    suggest(
        &converted.markdown,
        ReadAs::Html,
        Some(&converted.page),
        &advice,
        false,
    )
}

fn lost(converted: &Converted) -> Vec<(u8, String)> {
    suggestion(converted)
        .warnings
        .into_iter()
        .filter_map(|warning| match warning {
            Warning::HeadingLost { level, text } => Some((level, text)),
            _ => None,
        })
        .collect()
}

fn heading(level: u8, text: &str) -> Heading {
    Heading {
        level,
        text: text.to_owned(),
    }
}

fn page(markdown: &str, content: Option<&str>) -> Converted {
    Converted {
        markdown: markdown.to_owned(),
        page: Page {
            headings: Vec::new(),
            content: content.map(str::to_owned),
        },
    }
}

#[test]
fn content_is_the_only_main() {
    let converted = convert("<h1>Site</h1><main><h1>Page</h1><p>body</p></main><p>foot</p>");
    assert_eq!(converted.page.content.as_deref(), Some("# Page\n\nbody\n"));
    let found = suggestion(&converted);
    assert_eq!(found.title, Some((3, "Page".to_owned())));
    assert_eq!(found.advised, (4, 5));
}

#[test]
fn content_occurring_twice_has_no_lines() {
    let converted = convert("<p>dup</p><main><p>dup</p></main>");
    assert_eq!(converted.page.content.as_deref(), Some("dup\n"));
    assert_eq!(suggestion(&converted).advised, (1, 3));
}

#[test]
fn content_lines_trims_blank_lines_and_counts_from_one() {
    let markdown = "a\n\nb\nc\n\nd\n";
    let advised = |content: &str| suggestion(&page(markdown, Some(content))).advised;
    assert_eq!(advised("\nb\nc\n\n"), (3, 4));
    assert_eq!(advised("b\nz\n"), (1, 6));
    assert_eq!(advised("\n\n"), (1, 6));
}

#[test]
fn content_lines_ignores_trailing_whitespace() {
    let markdown = "head\n\nbody  \nlast \n\nfoot\n";
    let advised = |content: &str| suggestion(&page(markdown, Some(content))).advised;
    assert_eq!(advised("body\nlast\n"), (3, 4));
    assert_eq!(advised("body  \nlast   \n"), (3, 4));
    let converted = convert("<p>x</p><main><p>a<br></p></main>");
    assert_eq!(suggestion(&converted).advised, (3, 3));
}

#[test]
fn heading_in_blockquote_is_lost() {
    let converted = convert("<blockquote><h2>Documentation Index</h2></blockquote><h2>Kept</h2>");
    assert_eq!(lost(&converted), [(2, "Documentation Index".to_owned())]);
}

#[test]
fn surviving_headings_are_not_lost() {
    let converted = convert(
        r##"<h1><a href="#x">The <code>[package]</code> section</a></h1><h2>C# &amp; Go</h2>"##,
    );
    assert!(lost(&converted).is_empty());
}

#[test]
fn symbol_only_and_dropped_headings_are_not_counted() {
    let converted =
        convert("<h2>***</h2><noscript><h2>Inside</h2></noscript><template><h2>T</h2></template>");
    assert_eq!(converted.page.headings, [heading(2, "***")]);
    assert!(lost(&converted).is_empty());
}

#[test]
fn image_only_heading_is_still_listed_without_text() {
    let converted = convert(r#"<h2><img src="a.png"></h2>"#);
    assert_eq!(converted.page.headings, [heading(2, "")]);
    assert!(lost(&converted).is_empty());
}

#[test]
fn heading_in_a_list_item_is_lost() {
    let converted = convert("<ul><li><p>intro</p><h2>Inside Item</h2></li></ul>");
    assert_eq!(lost(&converted), [(2, "Inside Item".to_owned())]);
}

#[test]
fn lost_check_ignores_fenced_heading_lines() {
    let converted = Converted {
        markdown: "```\n# Only In Code\n```\n".to_owned(),
        page: Page {
            headings: vec![heading(1, "Only In Code")],
            content: None,
        },
    };
    assert_eq!(lost(&converted).len(), 1);
}

#[test]
fn heading_like_line_in_code_is_not_a_heading() {
    let converted = convert("<pre># install the tool</pre>");
    assert_eq!(converted.markdown, "```\n# install the tool\n```\n");
    assert_eq!(suggestion(&converted).title, None);
}
