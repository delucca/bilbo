use bilbo_entries::read::refs::Locator;
use bilbo_search::recall::Output;
use bilbo_search::recall::hit::Hit;
use bilbo_store::labels::CaptureLabel;

use crate::console::body::body;
use crate::console::message::{entry_ref, line, renders_as_written, shell_word};
use crate::console::theme::{Style, paint};
use crate::console::view::View;

fn content(hit: &Hit) -> String {
    match &hit.preface {
        Some(preface) => format!("{preface}\n{}", hit.text),
        None => hit.text.clone(),
    }
}

struct Header {
    reference: String,
    lines: String,
    capture: Option<CaptureLabel>,
    kind: Option<String>,
    part: Option<String>,
    cut: bool,
}

fn header(hit: &Hit, content: &str) -> Header {
    let lines = content.matches('\n').count() + 1;
    let locator = Locator {
        generation: None,
        records: Some(hit.found.extent.records),
    };
    let entry = entry_ref(hit.found.entry, hit.shared_short);
    Header {
        reference: format!("{entry}{locator}"),
        lines: format!("{lines} {}", if lines == 1 { "line" } else { "lines" }),
        capture: hit.capture.clone(),
        kind: hit.apart.then(|| hit.found.kind.clone()),
        part: hit
            .found
            .extent
            .part
            .map(|(at, of)| format!("part {}/{of}", at + 1)),
        cut: hit.cut,
    }
}

fn header_line(header: &Header, view: &View) -> String {
    let note = |text: &str| paint(view, Style::Note, text);
    let capture = header
        .capture
        .as_ref()
        .map(|label| note(&line(view, label.as_str())));
    let mut line = format!(
        "{} {}\t{}",
        note("==="),
        paint(view, Style::Name, &header.reference),
        note(&header.lines),
    );
    if let Some(capture) = &capture {
        line = format!("{line}\t{capture}");
    }
    if let Some(kind) = &header.kind {
        line = format!("{line}\t{}", note(kind));
    }
    if let Some(part) = &header.part {
        line = format!("{line}\t{}", note(part));
    }
    if header.cut {
        line = format!("{line}\t{}", note("cut"));
    }
    line
}

/// A reader takes the header, then exactly as many lines as it says: nothing scans the text.
pub fn hit(hit: &Hit) -> String {
    shown(hit, &View::PLAIN)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub page: u64,
    pub scope: Vec<String>,
    pub kinds: Vec<String>,
    pub budget: Option<String>,
    pub query: Vec<String>,
}

impl Default for Asked {
    fn default() -> Asked {
        Asked {
            page: 1,
            scope: Vec::new(),
            kinds: Vec::new(),
            budget: None,
            query: Vec::new(),
        }
    }
}

fn command(asked: &Asked) -> Option<String> {
    let query = asked.query.join(" ");
    if !renders_as_written(&query) || !asked.scope.iter().all(|value| renders_as_written(value)) {
        return None;
    }
    let mut command = format!("bilbo recall --page {}", asked.page + 1);
    for value in &asked.scope {
        command += &format!(" --in={}", shell_word(value));
    }
    for kind in &asked.kinds {
        command += &format!(" --kind {}", shell_word(kind));
    }
    if let Some(budget) = &asked.budget {
        command += &format!(" --budget {}", shell_word(budget));
    }
    Some(format!("{command} -- {}", shell_word(&query)))
}

fn more(asked: &Asked, view: &View) -> String {
    let label = paint(view, Style::Note, "more:");
    match command(asked) {
        Some(command) => format!("{label} {}\n", paint(view, Style::Command, &command)),
        None => format!("{label} the same command with --page {}\n", asked.page + 1),
    }
}

pub fn plain(output: &Output, asked: &Asked) -> String {
    let mut text: String = output.hits.iter().chain(&output.apart).map(hit).collect();
    if output.more {
        text += &more(asked, &View::PLAIN);
    }
    text
}

pub fn human(output: &Output, view: &View, asked: &Asked) -> String {
    let mut text: String = output
        .hits
        .iter()
        .chain(&output.apart)
        .map(|hit| shown(hit, view))
        .collect();
    if output.more {
        text += &more(asked, view);
    }
    text
}

fn shown(hit: &Hit, view: &View) -> String {
    let content = content(hit);
    let header = header(hit, &content);
    format!("{}\n{}\n", header_line(&header, view), body(view, &content))
}

#[cfg(test)]
mod tests {
    use bilbo_entries::read::refs::{Ref, Target};
    use bilbo_search::index::Extent;
    use bilbo_search::lookup::Found;
    use bilbo_search::recall::hit::Hit;
    use bilbo_search::recall::select::Skipped;
    use bilbo_search::recall::{Output, Stand};
    use bilbo_store::entries::{Generation, RecordRange};
    use bilbo_store::id::Id;
    use bilbo_store::labels::CaptureLabel;

    use super::{Asked, hit, human, plain};
    use crate::console::view::View;

    const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE";
    const SHORT: &str = "2T6W9YB0DE";
    const DATE: i64 = 1_794_069_552_000;

    fn made(
        first: u64,
        count: u64,
        part: Option<(u32, u32)>,
        preface: Option<&str>,
        text: &str,
        cut: bool,
    ) -> Hit {
        Hit {
            found: Found {
                entry: Id::parse(ID).expect("an id"),
                kind: "session".to_owned(),
                extent: Extent {
                    generation: Generation(1),
                    records: RecordRange { first, count },
                    part,
                    date: DATE,
                },
                digest: 0,
            },
            capture: None,
            preface: preface.map(str::to_owned),
            text: text.to_owned(),
            cut,
            apart: false,
            headed: false,
            shared_short: false,
        }
    }

    fn output(hits: Vec<Hit>) -> Output {
        Output {
            hits,
            apart: Vec::new(),
            searched: 3,
            stand: Stand::Current,
            left_out: 0,
            skipped: Skipped::default(),
            scope: None,
            expanded: Vec::new(),
            corrected: None,
            more: false,
            ended: None,
        }
    }

    fn unpainted() -> View {
        View {
            paint: false,
            ..View::HUMAN
        }
    }

    fn content(printed: &str) -> (String, String) {
        let (header, rest) = printed.split_once('\n').expect("a header line");
        let lines: usize = header
            .split('\t')
            .nth(1)
            .and_then(|field| field.split(' ').next())
            .and_then(|count| count.parse().ok())
            .expect("a line count");
        let mut taken: Vec<&str> = rest.split('\n').collect();
        assert_eq!(
            taken.pop(),
            Some(""),
            "one line feed ends the hit: {printed:?}"
        );
        assert_eq!(taken.len(), lines, "{printed:?}");
        (header.to_owned(), taken.join("\n"))
    }

    #[test]
    fn a_hits_header_counts_its_lines_exactly() {
        let forged = "=== 2T6W9YB0DF#r1\t1 line\nx";
        for (preface, text) in [
            (None, "one line"),
            (None, "two\nlines"),
            (None, "ends with a line feed\n"),
            (None, "blank\n\nlines\n\n"),
            (None, ""),
            (None, forged),
            (
                Some("Session started 2026-11-07 08:01 UTC:"),
                "after a preface",
            ),
            (Some("Session date unknown:"), "a\nb\n"),
        ] {
            let one = made(5, 1, None, preface, text, false);
            let printed = hit(&one);
            let (header, joined) = content(&printed);
            let expected = match preface {
                Some(preface) => format!("{preface}\n{text}"),
                None => text.to_owned(),
            };
            assert_eq!(joined, expected, "{printed:?}");
            assert!(header.starts_with(&format!("=== {SHORT}#r5\t")));
        }
        let two = format!(
            "{}{}",
            hit(&made(1, 2, None, None, "a", false)),
            hit(&one_line())
        );
        let (first, rest) = two.split_at(two.find("\n=== ").expect("a second hit") + 1);
        assert_eq!(content(first).1, "a");
        assert_eq!(content(rest).1, "b");
        assert_eq!(
            plain(&output(vec![one_line()]), &Asked::default()),
            hit(&one_line())
        );
    }

    fn one_line() -> Hit {
        made(9, 1, None, None, "b", false)
    }

    #[test]
    fn a_hits_header_is_its_short_ref_its_line_count_its_part_and_cut() {
        assert_eq!(
            hit(&made(3, 5, None, None, "a\nb\nc\nd", false)),
            format!("=== {SHORT}#r3-7\t4 lines\na\nb\nc\nd\n")
        );
        assert_eq!(
            hit(&made(1, 1, None, None, "a", false)),
            format!("=== {SHORT}#r1\t1 line\na\n")
        );
        assert_eq!(
            hit(&made(1, 1, Some((1, 3)), None, "a", true)),
            format!("=== {SHORT}#r1\t1 line\tpart 2/3\tcut\na\n")
        );
    }

    #[test]
    fn a_hit_apart_carries_its_kind_after_the_line_count() {
        let apart = |part, cut| {
            let mut one = made(4, 1, part, None, "a\nb", cut);
            one.found.kind = "note".to_owned();
            one.apart = true;
            one
        };
        assert_eq!(
            hit(&apart(None, false)),
            format!("=== {SHORT}#r4\t2 lines\tnote\na\nb\n")
        );
        assert_eq!(
            hit(&apart(Some((1, 3)), true)),
            format!("=== {SHORT}#r4\t2 lines\tnote\tpart 2/3\tcut\na\nb\n")
        );
        let mut plain_hit = apart(None, false);
        plain_hit.apart = false;
        assert_eq!(hit(&plain_hit), format!("=== {SHORT}#r4\t2 lines\na\nb\n"));
        let painted = human(
            &Output {
                apart: vec![apart(Some((1, 3)), true)],
                ..output(Vec::new())
            },
            &View::HUMAN,
            &Asked::default(),
        );
        assert_eq!(
            painted,
            format!(
                "\u{1b}[2m===\u{1b}[22m \u{1b}[1m{SHORT}#r4\u{1b}[22m\t\u{1b}[2m2 lines\u{1b}[22m\t\
                 \u{1b}[2mnote\u{1b}[22m\t\u{1b}[2mpart 2/3\u{1b}[22m\t\u{1b}[2mcut\u{1b}[22m\na\nb\n"
            )
        );
        let unpainted = human(
            &Output {
                apart: vec![apart(None, false)],
                ..output(Vec::new())
            },
            &unpainted(),
            &Asked::default(),
        );
        assert_eq!(unpainted, hit(&apart(None, false)));
    }

    #[test]
    fn a_hit_with_a_capture_label_carries_it_escaped_after_the_line_count() {
        let labelled = |label: &str, part, cut| Hit {
            capture: CaptureLabel::new(label.to_owned()),
            ..made(4, 1, part, None, "a\nb", cut)
        };
        for label in [
            "file:/home/me/notes/the beds.md",
            "url:https://example.org/garden/beds",
            "doc:beds",
        ] {
            assert_eq!(
                hit(&labelled(label, None, false)),
                format!("=== {SHORT}#r4\t2 lines\t{label}\na\nb\n")
            );
            assert_eq!(
                hit(&labelled(label, Some((1, 3)), true)),
                format!("=== {SHORT}#r4\t2 lines\t{label}\tpart 2/3\tcut\na\nb\n")
            );
        }
        let hostile = labelled("file:/a\tb\n=== c\\d\u{1b}[2J\u{202e}.md", None, false);
        assert_eq!(
            hit(&hostile),
            format!(
                "=== {SHORT}#r4\t2 lines\tfile:/a\\tb\\n=== c\\d\\u{{1b}}[2J\u{202e}.md\na\nb\n"
            )
        );
        assert_eq!(
            human(&output(vec![hostile]), &View::HUMAN, &Asked::default()),
            format!(
                "\u{1b}[2m===\u{1b}[22m \u{1b}[1m{SHORT}#r4\u{1b}[22m\t\u{1b}[2m2 lines\u{1b}[22m\t\
                 \u{1b}[2mfile:/a\\tb\\n=== c\\d\\u{{1b}}[2J\\u{{202e}}.md\u{1b}[22m\na\nb\n"
            )
        );
    }

    #[test]
    fn a_hit_whose_short_id_is_shared_prints_its_whole_id() {
        let mut shared = made(3, 5, None, None, "a\nb\nc\nd", false);
        shared.shared_short = true;
        let printed = hit(&shared);
        assert_eq!(
            printed.lines().next(),
            Some(format!("=== {ID}#r3-7\t4 lines").as_str())
        );
        let (header, _) = content(&printed);
        let reference = header
            .strip_prefix("=== ")
            .and_then(|rest| rest.split('\t').next())
            .expect("a ref");
        let parsed = Ref::parse(reference).expect("a ref read takes");
        assert_eq!(parsed.target, Target::Entry(Id::parse(ID).expect("an id")));
        assert_eq!(
            parsed.locator.records,
            Some(RecordRange { first: 3, count: 5 })
        );
    }

    #[test]
    fn a_window_names_its_part_and_a_cut_hit_says_cut() {
        assert_eq!(
            hit(&made(4, 1, Some((0, 3)), None, "w", false)),
            format!("=== {SHORT}#r4\t1 line\tpart 1/3\nw\n")
        );
        assert_eq!(
            hit(&made(4, 1, Some((2, 3)), None, "w\nx", true)),
            format!("=== {SHORT}#r4\t2 lines\tpart 3/3\tcut\nw\nx\n")
        );
        assert_eq!(
            hit(&made(4, 1, None, None, "w", true)),
            format!("=== {SHORT}#r4\t1 line\tcut\nw\n")
        );
    }

    #[test]
    fn a_single_record_and_a_range_are_written_as_read_takes_them() {
        let header = |first, count| {
            hit(&made(first, count, None, None, "x", false))
                .lines()
                .next()
                .map(str::to_owned)
                .expect("a header")
        };
        assert!(header(7, 1).starts_with(&format!("=== {SHORT}#r7\t")));
        assert!(header(7, 4).starts_with(&format!("=== {SHORT}#r7-10\t")));
        let short = Id::parse(ID).expect("an id").short();
        for (first, count) in [(7, 1), (7, 4)] {
            let line = header(first, count);
            let reference = line
                .strip_prefix("=== ")
                .and_then(|rest| rest.split('\t').next())
                .expect("a ref");
            let parsed = Ref::parse(reference).expect("a ref read takes");
            assert_eq!(parsed.target, Target::Short(short));
            assert_eq!(parsed.locator.records, Some(RecordRange { first, count }));
        }
    }

    #[test]
    fn a_terminal_escape_in_a_hit_is_shown_escaped() {
        let hostile = made(
            1,
            1,
            None,
            Some("pre\u{1b}[2J"),
            "a\u{1b}[31mred\tkept\rx\nb",
            false,
        );
        let out = output(vec![hostile]);
        for view in [View::HUMAN, unpainted()] {
            let shown = human(&out, &view, &Asked::default());
            assert!(!shown.contains('\u{1b}') || view.paint, "{shown:?}");
            let body: Vec<&str> = shown.lines().skip(1).collect();
            assert_eq!(
                body,
                ["pre\\u{1b}[2J", "a\\u{1b}[31mred\tkept\\rx", "b"],
                "{shown:?}"
            );
        }
    }

    #[test]
    fn off_a_terminal_the_text_is_as_kept() {
        let raw = made(1, 1, None, None, "a\u{1b}[31mred\rx", false);
        let out = output(vec![raw]);
        assert!(plain(&out, &Asked::default()).contains("a\u{1b}[31mred\rx\n"));
        assert_eq!(
            human(&out, &View::PLAIN, &Asked::default()),
            plain(&out, &Asked::default())
        );
    }

    #[test]
    fn the_header_is_painted_only_for_a_person() {
        let out = output(vec![made(2, 1, Some((0, 2)), None, "text", true)]);
        let painted = human(&out, &View::HUMAN, &Asked::default());
        let header = painted.lines().next().expect("a header");
        assert_eq!(
            header,
            format!(
                "\u{1b}[2m===\u{1b}[22m \u{1b}[1m{SHORT}#r2\u{1b}[22m\t\u{1b}[2m1 line\u{1b}[22m\t\
                 \u{1b}[2mpart 1/2\u{1b}[22m\t\u{1b}[2mcut\u{1b}[22m"
            )
        );
        assert_eq!(
            human(&out, &unpainted(), &Asked::default()),
            plain(&out, &Asked::default())
        );
        assert_eq!(painted.lines().nth(1), Some("text"));
    }

    fn asked(
        page: u64,
        scope: &[&str],
        kinds: &[&str],
        budget: Option<&str>,
        query: &[&str],
    ) -> Asked {
        let owned = |items: &[&str]| items.iter().map(|item| (*item).to_owned()).collect();
        Asked {
            page,
            scope: owned(scope),
            kinds: owned(kinds),
            budget: budget.map(str::to_owned),
            query: owned(query),
        }
    }

    fn more_line(asked: &Asked) -> String {
        let said = Output {
            more: true,
            ..output(Vec::new())
        };
        plain(&said, asked)
    }

    #[test]
    fn the_more_line_is_the_next_pages_command_with_what_the_run_was_given() {
        let table = [
            (
                asked(1, &[], &[], None, &["carrots"]),
                "more: bilbo recall --page 2 -- carrots\n",
            ),
            (
                asked(
                    2,
                    &["garden", "-x"],
                    &["session", "note"],
                    Some("1500"),
                    &["thin", "the", "carrot", "rows"],
                ),
                "more: bilbo recall --page 3 --in=garden --in=-x --kind session --kind note --budget 1500 -- 'thin the carrot rows'\n",
            ),
            (
                asked(1, &["tag:beds"], &[], None, &["carrots"]),
                "more: bilbo recall --page 2 --in=tag:beds -- carrots\n",
            ),
        ];
        for (given, line) in table {
            assert_eq!(more_line(&given), line);
        }
        let painted = human(
            &Output {
                more: true,
                ..output(Vec::new())
            },
            &View::HUMAN,
            &asked(1, &[], &[], None, &["carrots"]),
        );
        assert_eq!(
            painted,
            "\u{1b}[2mmore:\u{1b}[22m \u{1b}[36mbilbo recall --page 2 -- carrots\u{1b}[39m\n"
        );
    }

    #[test]
    fn the_more_line_quotes_for_a_shell_and_gives_no_command_for_a_value_a_line_would_escape() {
        assert_eq!(
            more_line(&asked(
                1,
                &["/home/me/src/my shed"],
                &[],
                None,
                &["what's", "left", "$HOME"]
            )),
            "more: bilbo recall --page 2 --in='/home/me/src/my shed' -- 'what'\\''s left $HOME'\n"
        );
        assert_eq!(
            more_line(&asked(1, &[], &[], None, &["=ls"])),
            "more: bilbo recall --page 2 -- '=ls'\n"
        );
        for (scope, query) in [
            (&[][..], &["one\ntwo"][..]),
            (&[][..], &["a\u{202e}b"][..]),
            (&["x\ty"][..], &["q"][..]),
            (&["x\u{2066}"][..], &["q"][..]),
        ] {
            assert_eq!(
                more_line(&asked(4, scope, &[], Some("300"), query)),
                "more: the same command with --page 5\n"
            );
        }
    }
}
