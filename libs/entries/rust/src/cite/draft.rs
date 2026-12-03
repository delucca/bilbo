use bilbo_store::id::{Id, Short};

use crate::read::refs::SCHEME;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation {
    pub entry: String,
    pub anchor: Option<String>,
    pub quote: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub entry: String,
    pub line: usize,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Draft {
    pub citations: Vec<Citation>,
    pub mentions: Vec<Mention>,
}

enum Found {
    Citation {
        anchor: Option<String>,
        quote: String,
        end: usize,
    },
    Mention,
}

pub fn citations(text: &str) -> Draft {
    let mut draft = Draft::default();
    let mut at = 0;
    let mut line = 1;
    let mut counted = 0;
    let mut paragraph = None;
    while let Some(found) = text[at..].find(SCHEME) {
        let start = at + found;
        line += text[counted..start].matches('\n').count();
        counted = start;
        let after = start + SCHEME.len();
        let entry_end = after
            + text[after..]
                .bytes()
                .take_while(u8::is_ascii_alphanumeric)
                .count();
        let length = entry_end - after;
        if length != Id::LENGTH && length != Short::LENGTH {
            at = after;
            continue;
        }
        let entry = text[after..entry_end].to_owned();
        match scan(text, entry_end, &mut paragraph) {
            Found::Citation { anchor, quote, end } => {
                draft.citations.push(Citation {
                    entry,
                    anchor,
                    quote,
                    line,
                });
                at = end;
            }
            Found::Mention => {
                draft.mentions.push(Mention { entry, line });
                at = entry_end;
            }
        }
    }
    draft
}

fn scan(text: &str, entry_end: usize, paragraph: &mut Option<(usize, usize)>) -> Found {
    let rest = &text[entry_end..];
    let (anchor, open) = if let Some(anchored) = rest.strip_prefix('#') {
        let Some(quote_at) = anchored.find(['"', '“', '\n']) else {
            return Found::Mention;
        };
        if anchored[quote_at..].starts_with('\n') {
            return Found::Mention;
        }
        let before = &anchored[..quote_at];
        let anchor = before.trim_end_matches([' ', '\t']);
        if anchor.len() == before.len() {
            return Found::Mention;
        }
        (Some(anchor.to_owned()), entry_end + 1 + quote_at)
    } else {
        let blanks = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        if blanks == 0 || !rest[blanks..].starts_with(['"', '“']) {
            return Found::Mention;
        }
        (None, entry_end + blanks)
    };
    match quote(text, open, paragraph) {
        Some((quote, end)) => Found::Citation { anchor, quote, end },
        None => Found::Mention,
    }
}

fn quote(
    text: &str,
    open: usize,
    paragraph: &mut Option<(usize, usize)>,
) -> Option<(String, usize)> {
    let limit = match *paragraph {
        Some((from, end)) if from <= open && open < end => end,
        _ => {
            let end = open + blank_line_end(&text[open..]);
            *paragraph = Some((open, end));
            end
        }
    };
    let (start, close) = if text[open..].starts_with('"') {
        (open + 1, straight_close(text, open + 1, limit)?)
    } else {
        let start = open + '“'.len_utf8();
        let close = start + text[start..limit].find('”')?;
        if close == start || alphanumeric_at(text, close + '”'.len_utf8()) {
            return None;
        }
        (start, close)
    };
    let quote = &text[start..close];
    Some((
        quote.to_owned(),
        close + text[close..].chars().next()?.len_utf8(),
    ))
}

fn straight_close(text: &str, start: usize, limit: usize) -> Option<usize> {
    let mut at = start;
    loop {
        let quote_at = at + text[at..limit].find('"')?;
        if quote_at > start && !alphanumeric_at(text, quote_at + 1) {
            return Some(quote_at);
        }
        at = quote_at + 1 + text[quote_at + 1..limit].find('"')? + 1;
    }
}

fn alphanumeric_at(text: &str, at: usize) -> bool {
    text[at..].chars().next().is_some_and(char::is_alphanumeric)
}

fn blank_line_end(text: &str) -> usize {
    text.match_indices('\n')
        .find_map(|(at, _)| {
            let rest = text[at + 1..].trim_start_matches([' ', '\t', '\r']);
            rest.starts_with('\n').then(|| text.len() - rest.len())
        })
        .unwrap_or(text.len())
}

#[cfg(test)]
mod tests {
    use super::{Citation, Draft, Mention, citations};

    const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE";
    const SHORT: &str = "T6W9YB0DE0";
    const WORDS: &str = "beds were turned and mulched last week";

    fn one(text: &str) -> Citation {
        let draft = citations(text);
        assert!(draft.mentions.is_empty(), "{text:?}: {draft:?}");
        assert_eq!(draft.citations.len(), 1, "{text:?}: {draft:?}");
        draft.citations[0].clone()
    }

    fn mention(text: &str) -> Mention {
        let draft = citations(text);
        assert!(draft.citations.is_empty(), "{text:?}: {draft:?}");
        assert_eq!(draft.mentions.len(), 1, "{text:?}: {draft:?}");
        draft.mentions[0].clone()
    }

    fn nothing(text: &str) {
        assert_eq!(citations(text), Draft::default(), "{text:?}");
    }

    #[test]
    fn a_citation_is_an_entry_blanks_and_a_quote() {
        let table = [
            (format!("bilbo:{ID} \"{WORDS}\""), ID),
            (format!("bilbo:{SHORT}  \"{WORDS}\""), SHORT),
            (format!("bilbo:{ID}\t\"{WORDS}\""), ID),
            (format!("bilbo:{ID} \t \"{WORDS}\""), ID),
            (format!("bilbo:{ID} “{WORDS}”"), ID),
            (format!("see bilbo:{SHORT}\t“{WORDS}” there"), SHORT),
        ];
        for (text, entry) in table {
            let found = one(&text);
            assert_eq!(found.entry, entry, "{text:?}");
            assert_eq!(found.anchor, None, "{text:?}");
            assert_eq!(found.quote, WORDS, "{text:?}");
            assert_eq!(found.line, 1, "{text:?}");
        }
        assert_eq!(
            one(&format!("bilbo:{ID} \"  {WORDS} \"")).quote,
            format!("  {WORDS} ")
        );
    }

    #[test]
    fn an_anchor_runs_to_the_opening_quote_on_its_line() {
        let table = [
            ("#r3-7", Some("r3-7")),
            ("#g2:r3", Some("g2:r3")),
            (
                "#Planting beds > Spring  beds",
                Some("Planting beds > Spring  beds"),
            ),
            ("# ", Some("")),
            ("#r3 \t", Some("r3")),
        ];
        for (anchor, expected) in table {
            for quote in [format!("\"{WORDS}\""), format!("“{WORDS}”")] {
                let found = one(&format!("bilbo:{ID}{anchor} {quote}"));
                assert_eq!(found.anchor.as_deref(), expected, "{anchor:?}");
                assert_eq!(found.quote, WORDS, "{anchor:?}");
            }
        }
    }

    #[test]
    fn what_is_neither_a_citation_nor_a_mention() {
        nothing("bilbo: no store at /home/me/store");
        nothing("bilbo:recall \"garden beds\"");
        nothing("bilbo:5c3a9e1f-0b7d-4c2e-9a41-7f2d8e6b1c03 \"garden beds\"");
        for length in [9, 11, 25, 27] {
            nothing(&format!("bilbo:{} \"{WORDS}\"", "A".repeat(length)));
        }
    }

    #[test]
    fn an_entry_with_no_quote_is_a_mention_with_its_line() {
        let table = [
            format!("bilbo:{ID}."),
            format!("(bilbo:{ID})"),
            format!("bilbo:{ID}"),
            format!("bilbo:{ID} and then"),
            format!("bilbo:{ID}\n\"{WORDS}\""),
            format!("bilbo:{ID}#r3 and the rest"),
            format!("bilbo:{ID}#r3\n\"{WORDS}\""),
            format!("bilbo:{ID}#r3\"{WORDS}\""),
            format!("bilbo:{ID}#\"{WORDS}\""),
            format!("bilbo:{ID} \"{WORDS}"),
            format!("bilbo:{ID} \"words\"more"),
            format!("bilbo:{ID} “words”more"),
        ];
        for text in table {
            let found = mention(&format!("one\ntwo {text}"));
            assert_eq!(
                found,
                Mention {
                    entry: ID.to_owned(),
                    line: 2
                },
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_straight_quote_skips_inner_pairs() {
        let table = [
            (
                "say \"hi\" and \"bye\" to it",
                "say \"hi\" and \"bye\" to it",
            ),
            ("a \"b\"c d", "a \"b\"c d"),
            ("\"inner\" first", "\"inner\" first"),
            ("a \"é\" b", "a \"é\" b"),
            ("a \"½\" b", "a \"½\" b"),
        ];
        for (inside, expected) in table {
            let found = one(&format!("bilbo:{ID} \"{inside}\" after"));
            assert_eq!(found.quote, expected, "{inside:?}");
        }
        mention(&format!("bilbo:{ID} \"a \"b\"c d"));
        let found = one(&format!("bilbo:{SHORT} \"\" inner\" tail\""));
        assert_eq!(found.quote, "\" inner\" tail");
    }

    #[test]
    fn a_curly_quote_runs_to_the_curly_close() {
        let found = one(&format!("bilbo:{ID} “say \"hi\" to it” after"));
        assert_eq!(found.quote, "say \"hi\" to it");
        mention(&format!("bilbo:{ID} “half of it”½"));
        mention(&format!("bilbo:{ID} “”"));
        let found = one(&format!("bilbo:{SHORT} “say \"hi” then \"later\""));
        assert_eq!(found.quote, "say \"hi");
    }

    #[test]
    fn a_quote_runs_over_lines_and_never_over_a_blank_line() {
        let found = one(&format!("bilbo:{ID} \"first line\nsecond line\""));
        assert_eq!(found.quote, "first line\nsecond line");
        for blank in ["\n\n", "\n \t\n", "\n\r\n", "\n  \r\n"] {
            mention(&format!("bilbo:{ID} \"first line{blank}second line\""));
            mention(&format!("bilbo:{ID} “first line{blank}second line”"));
        }
        let draft = citations(&format!(
            "bilbo:{ID} \"one\" and bilbo:{SHORT} \"two\nmore\" then bilbo:{ID} \"never closed\n \t\nhere\" bilbo:{SHORT} \"three\" and bilbo:{ID} \"four\nfive\""
        ));
        let found: Vec<(&str, &str, usize)> = draft
            .citations
            .iter()
            .map(|found| (found.entry.as_str(), found.quote.as_str(), found.line))
            .collect();
        assert_eq!(
            found,
            [
                (ID, "one", 1),
                (SHORT, "two\nmore", 1),
                (SHORT, "three", 4),
                (ID, "four\nfive", 4)
            ]
        );
        assert_eq!(
            draft.mentions,
            [Mention {
                entry: ID.to_owned(),
                line: 2
            }]
        );
    }

    #[test]
    fn citations_keep_their_lines_and_two_on_a_line_stay_apart() {
        let text = format!(
            "intro\nbilbo:{ID} \"one\ntwo\"\nnext bilbo:{SHORT} \"three\" and bilbo:{ID} “four”\n`bilbo:{ID} \"five\"`\n"
        );
        let lines: Vec<usize> = citations(&text)
            .citations
            .iter()
            .map(|found| found.line)
            .collect();
        assert_eq!(lines, [2, 4, 4, 5]);
        let quotes: Vec<String> = citations(&text)
            .citations
            .into_iter()
            .map(|found| found.quote)
            .collect();
        assert_eq!(quotes, ["one\ntwo", "three", "four", "five"]);
    }

    #[test]
    fn an_entry_no_id_can_be_is_still_a_citation() {
        for entry in [
            "01jc5q3v7xkm4p8r2t6w9yb0de",
            "ILOU5Q3V7XKM4P8R2T6W9YB0DE",
            "ilou5q3v7x",
        ] {
            let found = one(&format!("bilbo:{entry} \"{WORDS}\""));
            assert_eq!(found.entry, entry);
        }
    }

    #[test]
    fn the_search_goes_on_after_a_citation_a_mention_and_what_is_neither() {
        let found = one(&format!("bilbo:bilbo:{ID} \"{WORDS}\""));
        assert_eq!(found.entry, ID);

        let inside = format!("bilbo:{ID} “as in bilbo:{SHORT} \"{WORDS}\" here”");
        let found = one(&inside);
        assert_eq!(found.entry, ID);
        assert!(found.quote.contains("bilbo:"));

        let anchored = format!("bilbo:{ID}#see bilbo:{SHORT} \"{WORDS}\"");
        let found = one(&anchored);
        assert_eq!(
            found.anchor.as_deref(),
            Some(&*format!("see bilbo:{SHORT}"))
        );

        let draft = citations(&format!(
            "bilbo:{ID} \"never closed\n\nbilbo:{SHORT} \"{WORDS}\""
        ));
        assert_eq!(draft.mentions.len(), 1);
        assert_eq!(draft.citations.len(), 1);
        assert_eq!(draft.citations[0].entry, SHORT);
        assert_eq!(draft.citations[0].line, 3);
    }
}
