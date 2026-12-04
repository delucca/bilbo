use std::collections::BTreeSet;

use crate::convert::Page;
use crate::keys::Advice;
use crate::lines::{self, Fences};
use crate::media::ReadAs;
use crate::text;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    UnclosedFence {
        line: usize,
    },
    Navigation {
        first: usize,
        last: usize,
        count: usize,
    },
    HeadingLost {
        level: u8,
        text: String,
    },
    HeadingsLost {
        more: usize,
    },
    Columns {
        gap: usize,
        gapped: usize,
        texted: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub title: Option<(usize, String)>,
    pub advised: (usize, usize),
    pub count: usize,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, Copy)]
struct Line<'a> {
    whole: &'a str,
    stretch: &'a str,
}

impl<'a> Line<'a> {
    fn new(whole: &'a str) -> Self {
        Self {
            whole,
            stretch: whole.trim_end(),
        }
    }
}

impl PartialEq for Line<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.stretch == other.stretch
    }
}

fn table(text: &str) -> Vec<Line<'_>> {
    lines::each(text).map(Line::new).collect()
}

fn content_of(all: &[Line<'_>], page: Option<&Page>) -> Option<(usize, usize)> {
    page.and_then(|page| page.content.as_deref())
        .and_then(|content| content_lines(all, content))
}

fn title_of(all: &[Line<'_>], content: Option<(usize, usize)>) -> Option<(usize, String)> {
    let title_in = |within: Option<(usize, usize)>| {
        let mut fences = Fences::default();
        all.iter().enumerate().find_map(|(index, line)| {
            if !fences.outside(line.whole) {
                return None;
            }
            if within.is_some_and(|(from, to)| !(from..=to).contains(&(index + 1))) {
                return None;
            }
            lines::title(line.whole).map(|text| (index + 1, text))
        })
    };
    content
        .and_then(|within| title_in(Some(within)))
        .or_else(|| title_in(None))
}

pub fn title(capture: &str, page: Option<&Page>) -> Option<(usize, String)> {
    let all = table(capture);
    let content = content_of(&all, page);
    title_of(&all, content)
}

pub fn suggest(
    capture: &str,
    read_as: ReadAs,
    page: Option<&Page>,
    advice: &Advice,
    columns: bool,
) -> Suggestion {
    let all = table(capture);
    let content = content_of(&all, page);
    let title = title_of(&all, content);

    let last = match content {
        Some((_, to)) => all[..to]
            .iter()
            .rposition(|line| !text::is_blank(line.whole)),
        None => all.iter().rposition(|line| !text::is_blank(line.whole)),
    }
    .map_or(0, |index| index + 1);
    let first = match (&title, content) {
        (Some((line, _)), None) => line + 1,
        (Some((line, _)), Some((from, to))) if (from..=to).contains(line) => line + 1,
        (_, Some((from, _))) => from,
        (None, None) => all
            .iter()
            .position(|line| !text::is_blank(line.whole))
            .map_or(1, |index| index + 1),
    };
    let advised = if first <= last {
        (first, last)
    } else {
        (1, all.len())
    };

    let mut warnings = capture_warnings(&all, advice.navigation_lines);
    if let Some(page) = page {
        warnings.extend(lost_headings(&all, page, advice.headings_listed));
    }
    if read_as == ReadAs::Pdf && !columns {
        warnings.extend(columns_suspect(&all, advice));
    }
    Suggestion {
        title,
        advised,
        count: all.len(),
        warnings,
    }
}

enum Places {
    None,
    One(usize),
    Many,
}

fn places<T: PartialEq>(hay: &[T], needle: &[T]) -> Places {
    if needle.is_empty() || needle.len() > hay.len() {
        return Places::None;
    }
    let mut fall = vec![0; needle.len()];
    let mut matched = 0;
    for at in 1..needle.len() {
        loop {
            if needle[at] == needle[matched] {
                matched += 1;
                break;
            }
            if matched == 0 {
                break;
            }
            matched = fall[matched - 1];
        }
        fall[at] = matched;
    }
    let mut found = None;
    matched = 0;
    for (at, item) in hay.iter().enumerate() {
        loop {
            if *item == needle[matched] {
                matched += 1;
                break;
            }
            if matched == 0 {
                break;
            }
            matched = fall[matched - 1];
        }
        if matched == needle.len() {
            if found.is_some() {
                return Places::Many;
            }
            found = Some(at + 1 - needle.len());
            matched = fall[matched - 1];
        }
    }
    found.map_or(Places::None, Places::One)
}

fn content_lines(all: &[Line<'_>], content: &str) -> Option<(usize, usize)> {
    let mut want = table(content);
    while want.last().is_some_and(|line| text::is_blank(line.whole)) {
        want.pop();
    }
    let lead = want
        .iter()
        .take_while(|line| text::is_blank(line.whole))
        .count();
    let want = &want[lead..];
    match places(all, want) {
        Places::One(first) => Some((first + 1, first + want.len())),
        Places::None | Places::Many => None,
    }
}

#[derive(Default)]
struct Run {
    first: usize,
    last: usize,
    count: usize,
}

fn close_run(run: &mut Run, found: &mut Vec<Warning>, navigation_lines: usize) {
    let done = std::mem::take(run);
    if done.count >= navigation_lines {
        found.push(Warning::Navigation {
            first: done.first,
            last: done.last,
            count: done.count,
        });
    }
}

fn capture_warnings(all: &[Line<'_>], navigation_lines: usize) -> Vec<Warning> {
    let mut fence: Option<(char, usize, usize)> = None;
    let mut run = Run::default();
    let mut navigation = Vec::new();
    for (index, line) in all
        .iter()
        .enumerate()
        .map(|(index, line)| (index, line.whole))
    {
        match (fence, lines::fence_run(line)) {
            (Some((mark, length, _)), Some((found, run_length, rest)))
                if found == mark && run_length >= length && rest.trim().is_empty() =>
            {
                fence = None;
                close_run(&mut run, &mut navigation, navigation_lines);
            }
            (Some(_), _) => {}
            (None, Some((mark, length, _))) => {
                fence = Some((mark, length, index + 1));
                close_run(&mut run, &mut navigation, navigation_lines);
            }
            (None, None) if text::is_blank(line) => {}
            (None, None) if links_only(line) => {
                if run.count == 0 {
                    run.first = index + 1;
                }
                run.last = index + 1;
                run.count += 1;
            }
            (None, None) => close_run(&mut run, &mut navigation, navigation_lines),
        }
    }
    close_run(&mut run, &mut navigation, navigation_lines);
    let mut warnings = Vec::new();
    if let Some((_, _, line)) = fence {
        warnings.push(Warning::UnclosedFence { line });
    }
    warnings.extend(navigation);
    warnings
}

fn links_only(line: &str) -> bool {
    let mut rest = strip_marker(line.trim()).trim_start();
    let Some(length) = link_len(rest) else {
        return false;
    };
    rest = &rest[length..];
    loop {
        if rest.is_empty() {
            return true;
        }
        rest = rest
            .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '|' | '·' | '•' | ','));
        match link_len(rest) {
            Some(length) => rest = &rest[length..],
            None => return false,
        }
    }
}

fn strip_marker(line: &str) -> &str {
    if let Some(rest) = ["- ", "* ", "+ "]
        .iter()
        .find_map(|marker| line.strip_prefix(marker))
    {
        return rest;
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if (1..=9).contains(&digits)
        && let Some(rest) = line[digits..].strip_prefix(['.', ')'])
        && rest.starts_with(' ')
    {
        return rest;
    }
    line
}

fn link_len(text: &str) -> Option<usize> {
    let open = usize::from(text.starts_with("!["));
    let mut end = open + balanced(&text[open..], '[', ']')?;
    if !text[end..].starts_with('(') {
        return None;
    }
    end += balanced(&text[end..], '(', ')')?;
    Some(end)
}

fn balanced(text: &str, open: char, close: char) -> Option<usize> {
    if !text.starts_with(open) {
        return None;
    }
    let mut depth = 0usize;
    let mut chars = text.char_indices();
    while let Some((index, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            c if c == open => depth += 1,
            c if c == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(index + c.len_utf8());
                }
            }
            _ => {}
        }
    }
    None
}

fn has_gap(line: &str, gap: usize) -> bool {
    let mut run = 0;
    for c in line.trim_matches(' ').chars() {
        if c == ' ' {
            run += 1;
            if run >= gap {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

fn alphanumerics(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

fn lost<K: Ord>(
    kept: impl Iterator<Item = K>,
    page: impl Iterator<Item = Option<K>>,
    listed: usize,
) -> (Vec<usize>, usize) {
    let kept: BTreeSet<K> = kept.collect();
    let mut first = Vec::new();
    let mut total = 0;
    for (index, key) in page.enumerate() {
        if key.is_some_and(|key| !kept.contains(&key)) {
            if first.len() < listed {
                first.push(index);
            }
            total += 1;
        }
    }
    (first, total)
}

fn lost_headings(all: &[Line<'_>], page: &Page, listed: usize) -> Vec<Warning> {
    let mut fences = Fences::default();
    let kept = all
        .iter()
        .filter(|line| fences.outside(line.whole))
        .filter_map(|line| lines::heading(line.whole))
        .map(|(_, text)| alphanumerics(&text));
    let page_keys = page
        .headings
        .iter()
        .map(|heading| Some(alphanumerics(&heading.text)).filter(|key| !key.is_empty()));
    let (first, total) = lost(kept, page_keys, listed);
    let mut warnings: Vec<Warning> = first
        .iter()
        .map(|&index| Warning::HeadingLost {
            level: page.headings[index].level,
            text: page.headings[index].text.clone(),
        })
        .collect();
    if total > first.len() {
        warnings.push(Warning::HeadingsLost {
            more: total - first.len(),
        });
    }
    warnings
}

fn columns_suspect(all: &[Line<'_>], advice: &Advice) -> Option<Warning> {
    if advice.column_share <= 0.0 {
        return None;
    }
    let (mut texted, mut gapped) = (0, 0);
    for line in all
        .iter()
        .filter(|line| line.whole.chars().any(|c| c != ' '))
    {
        texted += 1;
        gapped += usize::from(has_gap(line.whole, advice.column_gap));
    }
    (texted > 0 && gapped as f64 / texted as f64 >= advice.column_share).then_some(
        Warning::Columns {
            gap: advice.column_gap,
            gapped,
            texted,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{Line, Places, Warning, lost, places, suggest, table, title};
    use crate::convert::{Heading, Page};
    use crate::keys::Advice;
    use crate::media::ReadAs;

    fn advice() -> Advice {
        Advice {
            headings_listed: 10,
            navigation_lines: 5,
            column_gap: 4,
            column_share: 0.3,
        }
    }

    fn converted(content: Option<&str>, headings: &[(u8, &str)]) -> Page {
        Page {
            headings: headings
                .iter()
                .map(|(level, text)| Heading {
                    level: *level,
                    text: (*text).to_owned(),
                })
                .collect(),
            content: content.map(str::to_owned),
        }
    }

    fn text_warnings(capture: &str, advice: &Advice) -> Vec<Warning> {
        suggest(capture, ReadAs::Text, None, advice, false).warnings
    }

    fn menu(count: usize) -> String {
        (0..count).map(|n| format!("- [P{n}](/{n})\n")).collect()
    }

    #[test]
    fn the_contents_lines_are_where_its_markdown_stands_once() {
        let capture = "# Site\n\nnav\n\n# Beds   \n\nsoil  \n\nfooter\n";
        let content = "\n# Beds\n\nsoil\n\n\n";
        let page = converted(Some(content), &[]);
        let suggestion = suggest(capture, ReadAs::Html, Some(&page), &advice(), false);
        assert_eq!(suggestion.title, Some((5, "Beds".to_owned())));
        assert_eq!(suggestion.advised, (6, 7));
        let twice = "# Beds\n\nsoil\n\n# Beds\n\nsoil\n";
        let page = converted(Some("# Beds\n\nsoil\n"), &[]);
        let suggestion = suggest(twice, ReadAs::Html, Some(&page), &advice(), false);
        assert_eq!(suggestion.title, Some((1, "Beds".to_owned())));
        assert_eq!(suggestion.advised, (2, 7));
        for content in ["not there\n", "\n\n   \n"] {
            let page = converted(Some(content), &[]);
            let suggestion = suggest(capture, ReadAs::Html, Some(&page), &advice(), false);
            assert_eq!(
                suggestion.title,
                Some((1, "Site".to_owned())),
                "{content:?}"
            );
            assert_eq!(suggestion.advised, (2, 9), "{content:?}");
        }
    }

    #[test]
    fn the_title_asked_alone_is_the_suggestions_title() {
        let capture = "banner\n# Site\nnav\nintro\n# Beds\nsoil\n\nfooter\n\n";
        for content in [Some("intro\n# Beds\nsoil\n"), Some("intro\n"), None] {
            let page = converted(content, &[]);
            assert_eq!(
                title(capture, Some(&page)),
                suggest(capture, ReadAs::Html, Some(&page), &advice(), false).title,
                "{content:?}"
            );
        }
        every_title_case_agrees();
    }

    const TITLE_CASES: [&str; 9] = [
        "\nfirst\nsecond\n",
        "one\ntwo\n\n",
        "# Only\n\n",
        "a\n# T\n",
        "# A\tB\n# Next\ntext\n",
        "# A\u{1b}B\n# Next\ntext\n",
        "# A\u{0}B\n# Next\ntext\n",
        "# A\tB\ntext\n",
        "\u{feff}# Beds\ntext\n",
    ];

    fn every_title_case_agrees() {
        for text in TITLE_CASES {
            assert_eq!(
                title(text, None),
                suggest(text, ReadAs::Text, None, &advice(), false).title,
                "{text:?}"
            );
        }
    }

    #[test]
    fn the_title_and_the_lines_are_advised_from_the_content() {
        let capture = "banner\n# Site\nnav\nintro\n# Beds\nsoil\n\nfooter\n\n";
        let advised = |content: Option<&str>| {
            let page = converted(content, &[]);
            let suggestion = suggest(capture, ReadAs::Html, Some(&page), &advice(), false);
            (suggestion.title, suggestion.advised)
        };
        assert_eq!(
            advised(Some("intro\n# Beds\nsoil\n")),
            (Some((5, "Beds".to_owned())), (6, 6))
        );
        assert_eq!(
            advised(Some("intro\n")),
            (Some((2, "Site".to_owned())), (4, 4))
        );
        assert_eq!(advised(None), (Some((2, "Site".to_owned())), (3, 8)));
        let leading = suggest("\nfirst\nsecond\n", ReadAs::Text, None, &advice(), false);
        assert_eq!(
            (leading.title, leading.advised, leading.count),
            (None, (2, 3), 3)
        );
        let none = suggest("one\ntwo\n\n", ReadAs::Text, None, &advice(), false);
        assert_eq!((none.title, none.advised, none.count), (None, (1, 2), 3));
        let past = suggest("# Only\n\n", ReadAs::Text, None, &advice(), false);
        assert_eq!(
            (past.title, past.advised),
            (Some((1, "Only".to_owned())), (1, 2))
        );
        let past_the_end = suggest("a\n# T\n", ReadAs::Text, None, &advice(), false);
        assert_eq!(past_the_end.advised, (1, 2));

        for skipped in ["# A\tB", "# A\u{1b}B", "# A\u{0}B"] {
            let capture = format!("{skipped}\n# Next\ntext\n");
            let suggestion = suggest(&capture, ReadAs::Text, None, &advice(), false);
            assert_eq!(
                suggestion.title,
                Some((2, "Next".to_owned())),
                "{skipped:?}"
            );
        }
        let only = suggest("# A\tB\ntext\n", ReadAs::Text, None, &advice(), false);
        assert_eq!(only.title, None);
        let marked = suggest(
            "\u{feff}# Beds\ntext\n",
            ReadAs::Text,
            None,
            &advice(),
            false,
        );
        assert_eq!(marked.title, None);
        every_title_case_agrees();
    }

    #[test]
    fn an_unclosed_fence_is_said_at_its_line() {
        let fence = |text: &str| {
            text_warnings(text, &advice())
                .into_iter()
                .filter(|warning| matches!(warning, Warning::UnclosedFence { .. }))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            fence("a\n```rust\nfn main() {}\n"),
            [Warning::UnclosedFence { line: 2 }]
        );
        assert!(fence("a\n```\nx\n```\n").is_empty());
        assert_eq!(
            fence("a\n~~~\nx\n```\n"),
            [Warning::UnclosedFence { line: 2 }]
        );
        assert_eq!(
            fence("````\nx\n```\n"),
            [Warning::UnclosedFence { line: 1 }]
        );
        assert!(fence("    ```\ncode\n").is_empty());
        assert_eq!(
            fence("```\nline\n``` word\n"),
            [Warning::UnclosedFence { line: 1 }]
        );
    }

    #[test]
    fn link_lines_in_a_row_are_a_navigation_suspect_from_the_number_on() {
        let nine: String = (0..9).map(|n| format!("- [P{n}](/{n})\n\n")).collect();
        let text = format!("{}{nine}", "text\n".repeat(28));
        assert_eq!(
            text_warnings(&text, &advice()),
            [Warning::Navigation {
                first: 29,
                last: 45,
                count: 9
            }]
        );
        assert!(text_warnings(&menu(4), &advice()).is_empty());
        assert_eq!(text_warnings(&menu(5), &advice()).len(), 1);
        let broken = "- [a](/a)\n- [b](/b)\n- [c](/c)\nSee [the spec](/s) for details.\n- [d](/d)\n- [e](/e)\n- [f](/f)\n";
        assert!(text_warnings(broken, &advice()).is_empty());
        let split = "- [a](/a)\n- [b](/b)\n- [c](/c)\n## More\n- [d](/d)\n- [e](/e)\n- [f](/f)\n";
        assert!(text_warnings(split, &advice()).is_empty());
        let three = Advice {
            navigation_lines: 3,
            ..advice()
        };
        assert_eq!(
            text_warnings(&menu(3), &three),
            [Warning::Navigation {
                first: 1,
                last: 3,
                count: 3
            }]
        );
        let mixed = "[a](/a) | [b](/b)\n[![logo](/l.png)](/home) · [c](/c)\n* ![i](/i.png) • [d](/d), [e](/e)\n1. [`x`](/x)\n\n[f [g]](/f)\n";
        assert_eq!(
            text_warnings(mixed, &advice()),
            [Warning::Navigation {
                first: 1,
                last: 6,
                count: 5
            }]
        );
        let not_links = "[a](/a) and [b](/b)\n[a](/a\n- \n| [a](/a) | [b](/b) |\n[a](/a),\n";
        assert!(text_warnings(&not_links.repeat(3), &advice()).is_empty());
    }

    #[test]
    fn lost_headings_are_listed_up_to_the_number_then_counted_and_one_with_no_letter_is_skipped() {
        let names: Vec<String> = (1..=14).map(|n| format!("Lost {n}")).collect();
        let mut headings: Vec<(u8, &str)> = names.iter().map(|name| (2, name.as_str())).collect();
        headings.push((3, "Kept 1"));
        headings.push((3, "***"));
        let page = converted(None, &headings);
        let capture = "# T\n\n### Kept1\n\n```\n## Lost 99\n```\n";
        let lost = |listed: usize| {
            let advice = Advice {
                headings_listed: listed,
                ..advice()
            };
            suggest(capture, ReadAs::Html, Some(&page), &advice, false).warnings
        };
        let warnings = lost(10);
        assert_eq!(warnings.len(), 11);
        assert_eq!(
            warnings[0],
            Warning::HeadingLost {
                level: 2,
                text: "Lost 1".to_owned()
            }
        );
        assert_eq!(
            warnings[9],
            Warning::HeadingLost {
                level: 2,
                text: "Lost 10".to_owned()
            }
        );
        assert_eq!(warnings[10], Warning::HeadingsLost { more: 4 });
        let two = lost(2);
        assert_eq!(two.len(), 3);
        assert_eq!(two[2], Warning::HeadingsLost { more: 12 });
    }

    #[test]
    fn the_warnings_come_in_their_order() {
        let mut capture = String::from("intro\n");
        capture.push_str(&menu(5));
        capture.push_str("text\n");
        capture.push_str(&menu(6));
        capture.push_str("text\n```\nnever closed\n");
        let page = converted(None, &[(2, "Gone"), (3, "Missing")]);
        let warnings = suggest(&capture, ReadAs::Html, Some(&page), &advice(), false).warnings;
        assert_eq!(
            warnings,
            [
                Warning::UnclosedFence { line: 15 },
                Warning::Navigation {
                    first: 2,
                    last: 6,
                    count: 5
                },
                Warning::Navigation {
                    first: 8,
                    last: 13,
                    count: 6
                },
                Warning::HeadingLost {
                    level: 2,
                    text: "Gone".to_owned()
                },
                Warning::HeadingLost {
                    level: 3,
                    text: "Missing".to_owned()
                },
            ]
        );
        let mut capture = "a        b\n".repeat(4);
        capture.push_str(&menu(5));
        capture.push_str("```\nopen\n");
        let warnings = suggest(&capture, ReadAs::Pdf, None, &advice(), false).warnings;
        assert_eq!(
            warnings,
            [
                Warning::UnclosedFence { line: 10 },
                Warning::Navigation {
                    first: 5,
                    last: 9,
                    count: 5
                },
                Warning::Columns {
                    gap: 4,
                    gapped: 4,
                    texted: 11
                },
            ]
        );
    }

    #[test]
    fn a_pdfs_lines_with_a_wide_inner_gap_are_a_columns_suspect_at_the_share() {
        let mut capture = String::new();
        for _ in 0..6 {
            capture.push_str("left    right\n");
        }
        for _ in 0..4 {
            capture.push_str("one column here\n");
        }
        capture.push_str("\n\n");
        let share = |share: f64, read_as: ReadAs, columns: bool| {
            let advice = Advice {
                column_share: share,
                ..advice()
            };
            suggest(&capture, read_as, None, &advice, columns).warnings
        };
        let said = [Warning::Columns {
            gap: 4,
            gapped: 6,
            texted: 10,
        }];
        assert_eq!(share(0.3, ReadAs::Pdf, false), said);
        assert_eq!(share(0.6, ReadAs::Pdf, false), said);
        assert!(share(0.7, ReadAs::Pdf, false).is_empty());
        assert!(share(0.0, ReadAs::Pdf, false).is_empty());
        assert!(share(0.3, ReadAs::Pdf, true).is_empty());
        assert!(share(0.3, ReadAs::Text, false).is_empty());
        let three = "a   b\n".repeat(10);
        assert!(
            suggest(&three, ReadAs::Pdf, None, &advice(), false)
                .warnings
                .is_empty()
        );
        let indented = "        indented\n".repeat(10);
        assert!(
            suggest(&indented, ReadAs::Pdf, None, &advice(), false)
                .warnings
                .is_empty()
        );
        let trailing = "indented        \n".repeat(10);
        assert!(
            suggest(&trailing, ReadAs::Pdf, None, &advice(), false)
                .warnings
                .is_empty()
        );
        let gap2 = Advice {
            column_gap: 2,
            ..advice()
        };
        assert_eq!(
            suggest(&three, ReadAs::Pdf, None, &gap2, false).warnings,
            [Warning::Columns {
                gap: 2,
                gapped: 10,
                texted: 10
            }]
        );
    }

    fn line(text: &str) -> Line<'_> {
        Line::new(text)
    }

    fn counted<'a>(
        lines: &[Line<'a>],
        comparisons: &'a std::cell::Cell<usize>,
    ) -> Vec<Counted<'a, Line<'a>>> {
        lines
            .iter()
            .map(|&item| Counted { item, comparisons })
            .collect()
    }

    #[derive(Clone, Copy)]
    struct Counted<'a, T> {
        item: T,
        comparisons: &'a std::cell::Cell<usize>,
    }

    impl<T: PartialEq> PartialEq for Counted<'_, T> {
        fn eq(&self, other: &Self) -> bool {
            self.comparisons.set(self.comparisons.get() + 1);
            self.item == other.item
        }
    }

    #[test]
    fn a_run_of_lines_is_found_in_time_linear_in_the_page_and_twice_where_it_overlaps() {
        let comparisons = std::cell::Cell::new(0);
        let item = |item: u8| Counted {
            item,
            comparisons: &comparisons,
        };
        let hay: Vec<_> = (0..20_000).map(|_| item(0)).collect();
        let mut needle: Vec<_> = (0..10_000).map(|_| item(0)).collect();
        needle.push(item(1));
        assert!(matches!(places(&hay, &needle), Places::None));
        assert!(comparisons.get() <= 4 * (hay.len() + needle.len()));

        let three = [line("a"), line("a "), line("a")];
        assert!(matches!(places(&three, &three[..2]), Places::Many));
        let spread = [line("x"), line("a"), line("b "), line("y")];
        assert!(matches!(places(&spread, &spread[1..3]), Places::One(1)));
        assert!(matches!(
            places(&spread, &[line("b"), line("a")]),
            Places::None
        ));
        let ends = [line("a"), line("b"), line("a"), line("b")];
        assert!(matches!(places(&ends, &ends[..2]), Places::Many));
        assert!(matches!(places(&ends[..3], &ends[..2]), Places::One(0)));

        let spaces = " ".repeat(5_000);
        let capture = format!("{}x{spaces}\ny\n", "x\n".repeat(5_000));
        let content = format!("x{spaces}\ny\n");
        let (hay, needle) = (table(&capture), table(&content));
        let stretches = |lines: &[Line<'_>]| lines.iter().map(|line| line.stretch.len()).sum();
        assert_eq!((stretches(&hay), stretches(&needle)), (5_002, 2));
        let comparisons = std::cell::Cell::new(0);
        let (hay, needle) = (counted(&hay, &comparisons), counted(&needle, &comparisons));
        assert!(matches!(places(&hay, &needle), Places::One(5_000)));
        assert!(comparisons.get() <= 4 * (hay.len() + needle.len()));
    }

    #[derive(Clone, Copy)]
    struct Key<'a> {
        id: u32,
        comparisons: &'a std::cell::Cell<usize>,
    }

    impl PartialEq for Key<'_> {
        fn eq(&self, other: &Self) -> bool {
            self.comparisons.set(self.comparisons.get() + 1);
            self.id == other.id
        }
    }

    impl Eq for Key<'_> {}

    impl PartialOrd for Key<'_> {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }

    impl Ord for Key<'_> {
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            self.comparisons.set(self.comparisons.get() + 1);
            self.id.cmp(&other.id)
        }
    }

    #[test]
    fn a_pages_headings_are_looked_up_in_a_set_of_the_captures() {
        let comparisons = std::cell::Cell::new(0);
        let key = |id| Key {
            id,
            comparisons: &comparisons,
        };
        let kept = (0..5_000).map(|n| key(n * 2));
        let page = (0..5_000).map(|n| Some(key(n * 2 + n % 2)));
        let (first, total) = lost(kept, page, 3);
        assert_eq!(total, 2_500);
        assert_eq!(first, [1, 3, 5]);
        assert!(comparisons.get() < 40 * 5_000, "{}", comparisons.get());
        let (none, count) = lost([key(1)].into_iter(), [None, Some(key(1))].into_iter(), 10);
        assert_eq!((none, count), (Vec::new(), 0));
    }
}
