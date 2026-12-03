use std::collections::HashMap;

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

struct Read {
    anchor: Option<Anchor>,
    quote: Quoted,
}

struct Anchor {
    from: usize,
    to: usize,
}

#[derive(Clone, Copy)]
struct Quoted {
    start: usize,
    close: usize,
    end: usize,
}

enum After {
    Entry,
    Run,
}

struct Search {
    from: usize,
    found: Option<usize>,
}

impl Search {
    fn serves(&self, place: usize) -> bool {
        self.from <= place && self.found.is_none_or(|at| place <= at)
    }
}

struct Closing {
    open: usize,
    quote: Option<Quoted>,
}

struct Paragraph {
    from: usize,
    end: usize,
    curly: Option<Search>,
    straight: HashMap<usize, Option<usize>>,
}

impl Read {
    fn citation(&self, text: &str, entry: String, line: usize) -> Citation {
        Citation {
            entry,
            anchor: self.anchor.as_ref().map(|anchor| {
                text[anchor.from..anchor.to]
                    .trim_end_matches([' ', '\t'])
                    .to_owned()
            }),
            quote: text[self.quote.start..self.quote.close].to_owned(),
            line,
        }
    }
}

struct Scan<'a> {
    text: &'a str,
    paragraph: Option<Paragraph>,
    stop: Option<Search>,
    closing: Option<Closing>,
    shaped: Vec<usize>,
    next_shaped: usize,
}

fn past(marks: &[usize], mut mark: usize, end: usize) -> usize {
    while mark < marks.len() && marks[mark] < end {
        mark += 1;
    }
    mark
}

pub fn citations(text: &str) -> Draft {
    let marks: Vec<usize> = text.match_indices(SCHEME).map(|(at, _)| at).collect();
    let lengths: Vec<usize> = marks
        .iter()
        .map(|&start| {
            text[start + SCHEME.len()..]
                .bytes()
                .take_while(u8::is_ascii_alphanumeric)
                .count()
        })
        .collect();
    let id_shaped = |length: usize| length == Id::LENGTH || length == Short::LENGTH;
    let mut scan = Scan {
        text,
        paragraph: None,
        stop: None,
        closing: None,
        shaped: marks
            .iter()
            .zip(&lengths)
            .filter(|&(_, &length)| id_shaped(length))
            .map(|(&start, _)| start)
            .collect(),
        next_shaped: 0,
    };
    let mut draft = Draft::default();
    let mut line = 1;
    let mut counted = 0;
    let mut mark = 0;
    while mark < marks.len() {
        let start = marks[mark];
        scan.arrive(start);
        line += text[counted..start].matches('\n').count();
        counted = start;
        let after = start + SCHEME.len();
        let length = lengths[mark];
        let next = marks.get(mark + 1).copied();
        mark += 1;
        let (entry, read) = if id_shaped(length) {
            let entry_end = after + length;
            let entry = text[after..entry_end].to_owned();
            match scan.read(entry_end, &After::Entry) {
                Some(read) => (entry, read),
                None => {
                    draft.mentions.push(Mention { entry, line });
                    continue;
                }
            }
        } else {
            let limit = next.unwrap_or(text.len());
            let run_end = text[after..limit]
                .find(|ch: char| ch.is_whitespace() || matches!(ch, '#' | '"' | '“'))
                .map_or(limit, |at| after + at);
            if run_end == after || run_end == limit {
                continue;
            }
            let Some(read) = scan.read(run_end, &After::Run) else {
                continue;
            };
            (text[after..run_end].to_owned(), read)
        };
        draft.citations.push(read.citation(text, entry, line));
        mark = past(&marks, mark, read.quote.end);
    }
    draft
}

impl Scan<'_> {
    fn first_stop(&mut self, from: usize) -> Option<usize> {
        if let Some(search) = &self.stop
            && search.serves(from)
        {
            return search.found;
        }
        let found = self.text[from..].find(['"', '“', '\n']).map(|at| from + at);
        self.stop = Some(Search { from, found });
        found
    }

    fn closing_of(&mut self, open: usize) -> Option<Quoted> {
        if let Some(closing) = &self.closing
            && closing.open == open
        {
            return closing.quote;
        }
        let quote = self.quote(open);
        self.closing = Some(Closing { open, quote });
        quote
    }

    fn arrive(&mut self, start: usize) {
        if self
            .paragraph
            .as_ref()
            .is_some_and(|paragraph| start >= paragraph.end)
        {
            self.paragraph = None;
        }
        while self
            .shaped
            .get(self.next_shaped)
            .is_some_and(|&at| at < start)
        {
            self.next_shaped += 1;
        }
    }

    fn holds_an_entry(&self, to: usize) -> bool {
        self.shaped
            .get(self.next_shaped)
            .is_some_and(|&start| start < to)
    }

    fn read(&mut self, from: usize, after: &After) -> Option<Read> {
        let text = self.text;
        let run = matches!(after, After::Run);
        let rest = &text[from..];
        let (anchor, open) = if rest.starts_with('#') {
            let open = self.first_stop(from + 1)?;
            if text[open..].starts_with('\n') || !text[..open].ends_with([' ', '\t']) {
                return None;
            }
            if run && self.holds_an_entry(open) {
                return None;
            }
            (
                Some(Anchor {
                    from: from + 1,
                    to: open,
                }),
                open,
            )
        } else {
            let blanks = rest.len() - rest.trim_start_matches([' ', '\t']).len();
            if blanks == 0 || !rest[blanks..].starts_with(['"', '“']) {
                return None;
            }
            (None, from + blanks)
        };
        let quote = self.closing_of(open)?;
        if run && self.holds_an_entry(quote.end) {
            return None;
        }
        Some(Read { anchor, quote })
    }

    fn quote(&mut self, open: usize) -> Option<Quoted> {
        let text = self.text;
        let paragraph = match &mut self.paragraph {
            Some(paragraph) if paragraph.from <= open && open < paragraph.end => paragraph,
            kept => kept.insert(Paragraph {
                from: open,
                end: open + blank_line_end(&text[open..]),
                curly: None,
                straight: HashMap::new(),
            }),
        };
        let (start, close) = if text[open..].starts_with('"') {
            (open + 1, straight_close(text, open + 1, paragraph)?)
        } else {
            let start = open + '“'.len_utf8();
            let curly = match &paragraph.curly {
                Some(search) if search.serves(start) => search.found,
                _ => {
                    let found = text[start..paragraph.end].find('”').map(|at| start + at);
                    paragraph.curly = Some(Search { from: start, found });
                    found
                }
            };
            let close = curly?;
            if close == start || alphanumeric_at(text, close + '”'.len_utf8()) {
                return None;
            }
            (start, close)
        };
        Some(Quoted {
            start,
            close,
            end: close + text[close..].chars().next()?.len_utf8(),
        })
    }
}

fn straight_close(text: &str, start: usize, paragraph: &mut Paragraph) -> Option<usize> {
    let limit = paragraph.end;
    let next = |from: usize| text[from..limit].find('"').map(|at| from + at);
    let mut quote_at = next(start)?;
    let mut first = quote_at == start;
    let mut walked = Vec::new();
    let close = loop {
        if !first {
            if let Some(&known) = paragraph.straight.get(&quote_at) {
                break known;
            }
            walked.push(quote_at);
            if !alphanumeric_at(text, quote_at + 1) {
                break Some(quote_at);
            }
        }
        first = false;
        let Some(partner) = next(quote_at + 1) else {
            break None;
        };
        let Some(after) = next(partner + 1) else {
            break None;
        };
        quote_at = after;
    };
    for place in walked {
        paragraph.straight.insert(place, close);
    }
    close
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
    const LAST_TEN: &str = "2T6W9YB0DE";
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
    fn a_bilbo_with_no_run_or_no_quote_is_prose() {
        let long_chain = "bilbo:".repeat(1000);
        let chain_of_runs = "bilbo:a".repeat(1000);
        let anchors_with_no_quote = "bilbo:x# ".repeat(1000);
        for text in [
            "bilbo: no store at /home/me/store",
            "bilbo:\"garden beds\"",
            "bilbo:#r3 \"garden beds\"",
            "bilbo:recall",
            "bilbo:recall.",
            "bilbo:recall and then",
            "bilbo:5c3a9e1f-0b7d-4c2e-9a41-7f2d8e6b1c03",
            "bilbo:5c3a9e1f#r3 and the rest",
            "bilbo:recall\"garden beds\"",
            "bilbo:recall#r3\"garden beds\"",
            "bilbo:recall \"never closed",
            "bilbo:recall \"words\"more",
            "bilbo:recall “words”more",
            "bilbo:recall “”",
            "bilbo:recall \"first\n\nsecond\"",
            "bilbo:bad\u{a0}tail \"garden beds\"",
            "bilbo:bad\u{a0}\u{2003}\n\"garden beds\"",
            "bilbo:bad\n\"garden beds\"",
            &long_chain,
            &chain_of_runs,
            &anchors_with_no_quote,
        ] {
            nothing(text);
        }
        let curly = format!("{}bilbo:0000000000 here”", "bilbo:x “".repeat(1000));
        let draft = citations(&curly);
        assert!(draft.citations.is_empty());
        assert_eq!(
            draft.mentions,
            [Mention {
                entry: "0000000000".to_owned(),
                line: 1
            }]
        );
        nothing(&"bilbo:x \"open ".repeat(1000));
        let draft = citations(&"bilbo:2T6W9YB0DG \"open ".repeat(1000));
        assert!(draft.citations.is_empty());
        assert_eq!(draft.mentions.len(), 1000);
        let kept = citations("bilbo:x \"a \"p bilbo:0000000000 \"b \"c\" d\"");
        assert_eq!(
            kept,
            Draft {
                citations: vec![Citation {
                    entry: "0000000000".to_owned(),
                    anchor: None,
                    quote: "b \"c\" d".to_owned(),
                    line: 1
                }],
                mentions: Vec::new()
            }
        );
        let passed = citations(&format!("bilbo:x \"a bilbo:{LAST_TEN} \"b\" c\" d"));
        assert!(passed.mentions.is_empty(), "{passed:?}");
        assert_eq!(passed.citations.len(), 1, "{passed:?}");
        assert_eq!(passed.citations[0].entry, LAST_TEN);
        assert_eq!(passed.citations[0].quote, "b");
        let empty = citations(&format!("bilbo:x \"p \"q bilbo:{LAST_TEN} \"\" tail\""));
        assert!(empty.citations.is_empty(), "{empty:?}");
        assert_eq!(
            empty.mentions,
            [Mention {
                entry: LAST_TEN.to_owned(),
                line: 1
            }]
        );
        let candidates = "bilbo:x# ".repeat(1000);
        for text in [
            format!(
                "{candidates}\"{} see bilbo:0000000000 here\"",
                "a".repeat(1000)
            ),
            format!("{candidates}{}\"see bilbo:0000000000\"", " ".repeat(1000)),
        ] {
            let draft = citations(&text);
            assert!(draft.citations.is_empty(), "{}", draft.citations.len());
            assert_eq!(
                draft.mentions,
                [Mention {
                    entry: "0000000000".to_owned(),
                    line: 1
                }]
            );
        }
    }

    #[test]
    fn a_run_that_is_no_entry_is_a_citation_when_a_quote_follows() {
        let uuid = "5c3a9e1f-0b7d-4c2e-9a41-7f2d8e6b1c03";
        let table: Vec<(String, &str, Option<&str>, &str)> = vec![
            (format!("bilbo:{uuid} \"{WORDS}\""), uuid, None, WORDS),
            (
                format!("bilbo:5c3a9e1f \"{WORDS}\""),
                "5c3a9e1f",
                None,
                WORDS,
            ),
            (
                "bilbo:recall \"garden beds\"".to_owned(),
                "recall",
                None,
                "garden beds",
            ),
            (
                format!("bilbo:5c3a9e1f#r3 \"{WORDS}\""),
                "5c3a9e1f",
                Some("r3"),
                WORDS,
            ),
            (
                format!("bilbo:notes/garden.md “{WORDS}”"),
                "notes/garden.md",
                None,
                WORDS,
            ),
            (format!("bilbo:café \"{WORDS}\""), "café", None, WORDS),
            (format!("bilbo:recall\t\"{WORDS}\""), "recall", None, WORDS),
            (
                "bilbo:bad “the manual calls it bilbo:recall here”".to_owned(),
                "bad",
                None,
                "the manual calls it bilbo:recall here",
            ),
            (
                format!("bilbo:bad#see bilbo:recall \"{WORDS}\""),
                "bad",
                Some("see bilbo:recall"),
                WORDS,
            ),
            (
                "bilbo:bad \"see bilbo:worse \"inner words\" there\"".to_owned(),
                "bad",
                None,
                "see bilbo:worse \"inner words\" there",
            ),
            (format!("bilbo:x-bilbo:bad \"{WORDS}\""), "bad", None, WORDS),
        ];
        for length in [9, 11, 25, 27] {
            let run = "A".repeat(length);
            let text = format!("bilbo:{run} \"{WORDS}\"");
            let found = one(&text);
            assert_eq!(found.entry, run, "{text:?}");
            assert_eq!(found.anchor, None, "{text:?}");
            assert_eq!(found.quote, WORDS, "{text:?}");
            assert_eq!(found.line, 1, "{text:?}");
        }
        for (text, entry, anchor, quote) in table {
            let found = one(&text);
            assert_eq!(found.entry, entry, "{text:?}");
            assert_eq!(found.anchor.as_deref(), anchor, "{text:?}");
            assert_eq!(found.quote, quote, "{text:?}");
            assert_eq!(found.line, 1, "{text:?}");
        }
        let two = citations(&format!("bilbo:a#x \"{WORDS}\" bilbo:b#y \"{WORDS}\""));
        assert!(two.mentions.is_empty());
        let found: Vec<(&str, Option<&str>)> = two
            .citations
            .iter()
            .map(|found| (found.entry.as_str(), found.anchor.as_deref()))
            .collect();
        assert_eq!(found, [("a", Some("x")), ("b", Some("y"))]);
    }

    #[test]
    fn a_new_citation_takes_no_bilbo_the_base_reaches() {
        for (text, entry) in [
            (format!("bilbo:{ID}.md \"{WORDS}\""), ID),
            (format!("bilbo:{ID}. \"{WORDS}\""), ID),
            (format!("bilbo:{LAST_TEN}-old \"{WORDS}\""), LAST_TEN),
            (format!("bilbo:recall \"as in bilbo:{ID}\" and on"), ID),
        ] {
            assert_eq!(
                mention(&text),
                Mention {
                    entry: entry.to_owned(),
                    line: 1
                },
                "{text:?}"
            );
        }
        for (text, entry) in [
            (format!("bilbo:bilbo:{ID} \"{WORDS}\""), ID),
            (format!("bilbo:x-bilbo:{ID} \"{WORDS}\""), ID),
            (
                format!("bilbo:recall#see bilbo:{LAST_TEN} \"{WORDS}\""),
                LAST_TEN,
            ),
            (
                format!("{}bilbo:{ID} \"{WORDS}\"", "bilbo:x# ".repeat(1000)),
                ID,
            ),
        ] {
            let found = one(&text);
            assert_eq!(found.entry, entry);
            assert_eq!(found.quote, WORDS);
        }
    }

    #[test]
    fn the_scan_visits_a_bilbo_that_begins_in_a_mentions_letters() {
        let lead = Mention {
            entry: "12345bilbo".to_owned(),
            line: 1,
        };
        for entry in ["bad", ID] {
            let draft = citations(&format!("bilbo:12345bilbo:{entry} \"{WORDS}\""));
            assert_eq!(draft.mentions, std::slice::from_ref(&lead));
            assert_eq!(draft.citations.len(), 1, "{draft:?}");
            assert_eq!(draft.citations[0].entry, entry);
        }
        let inside = format!("as in bilbo:{LAST_TEN} \"{WORDS}\" here");
        let draft = citations(&format!("bilbo:12345bilbo:{ID} “{inside}”"));
        assert_eq!(draft.mentions, std::slice::from_ref(&lead));
        assert_eq!(draft.citations.len(), 1, "{draft:?}");
        assert_eq!(draft.citations[0].entry, ID);
        assert_eq!(draft.citations[0].quote, inside);
        let draft = citations("bilbo:12345bilbo:recall");
        assert_eq!(draft.mentions, [lead]);
        assert!(draft.citations.is_empty());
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
