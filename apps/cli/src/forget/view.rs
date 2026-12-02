use bilbo_entries::forget::{Gone, Named, Output};
use bilbo_store::id::Id;

use crate::console::message::{Message, Piece, then_command_escaped};
use crate::console::summary::Summary;
use crate::console::text::count;
use crate::console::theme::Mark;
use crate::console::view::View;

pub fn counts(output: &Output) -> String {
    let forgotten = output
        .named
        .iter()
        .filter(|named| named.gone.forgot)
        .count();
    let belonging: usize = output.named.iter().map(|named| named.with.len()).sum();
    let unchanged = output.named.len() - forgotten;
    format!("forgotten {forgotten}, belonging {belonging}, unchanged {unchanged}\n")
}

pub fn human(output: &Output, trouble: bool, view: &View) -> String {
    let forgotten = output
        .named
        .iter()
        .filter(|named| named.gone.forgot)
        .count() as u64;
    let belonging: u64 = output
        .named
        .iter()
        .map(|named| named.with.len() as u64)
        .sum();
    let unchanged = output.named.len() as u64 - forgotten;
    let (mark, clause) = if forgotten > 0 {
        (
            Mark::Done,
            format!("forgot {}", count(forgotten, "entry", "entries")),
        )
    } else if belonging > 0 {
        (
            Mark::Done,
            format!(
                "forgot what was left of {}",
                count(unchanged, "entry", "entries")
            ),
        )
    } else {
        (Mark::Same, "nothing new to forget".to_owned())
    };
    let mark = if trouble { Mark::Warning } else { mark };
    let message = Summary::new(mark, clause)
        .counts(&[
            (belonging, "belonging", "belonging"),
            (unchanged, "unchanged", "unchanged"),
        ])
        .message();
    let mut text = message.human_lines(view).join("\n");
    text.push('\n');
    text
}

fn said(gone: &Gone, with: Option<Id>, read: &dyn Fn(&str) -> bool) -> Message {
    let id = gone.id;
    let whose = with.map_or_else(String::new, |named| format!(" with {named}"));
    let label = gone.had.to_string();
    let head = format!("forgot {id}{whose}: its label was ");
    match gone.held {
        Some(generation) if read(&gone.kind) => Message::escaped_of(
            Mark::Info,
            &[
                Piece::Words(&head),
                Piece::Data(&label),
                Piece::Words("; "),
                Piece::Command(&format!("bilbo read {id}#g{}", generation.0)),
                Piece::Words(" prints the outline of what it held"),
            ],
        ),
        _ => Message::escaped_of(Mark::Info, &[Piece::Words(&head), Piece::Data(&label)]),
    }
}

pub fn lines(output: &Output, read: &dyn Fn(&str) -> bool) -> Vec<Message> {
    let mut found = Vec::new();
    for Named { gone, with } in &output.named {
        if gone.forgot {
            found.push(said(gone, None, read));
        }
        for member in with {
            found.push(said(member, Some(gone.id), read));
        }
    }
    found
}

pub fn stopped(named: &[Id]) -> Message {
    let ids: Vec<String> = named.iter().map(ToString::to_string).collect();
    then_command_escaped(
        Mark::Info,
        "stopped part way: ",
        &format!("bilbo forget {}", ids.join(" ")),
        " finishes it",
    )
}

#[cfg(test)]
mod tests {
    use bilbo_entries::forget::{Gone, Named, Output};
    use bilbo_store::entries::Generation;
    use bilbo_store::id::Id;
    use bilbo_store::labels::CaptureLabel;

    use super::{counts, human, lines, stopped};

    const A: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DA";
    const B: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DB";
    const C: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DC";

    fn id(text: &str) -> Id {
        Id::parse(text).expect("an id")
    }

    fn gone(text: &str, forgot: bool, held: Option<u32>, kind: &str, had: &str) -> Gone {
        Gone {
            id: id(text),
            forgot,
            held: held.map(Generation),
            kind: kind.to_owned(),
            had: CaptureLabel::new(had.to_owned()).expect("a label"),
        }
    }

    fn named(gone: Gone, with: Vec<Gone>) -> Named {
        Named { gone, with }
    }

    fn plain(messages: &[crate::console::message::Message]) -> Vec<String> {
        messages
            .iter()
            .flat_map(crate::console::message::Message::plain_lines)
            .collect()
    }

    fn reads(kind: &str) -> bool {
        kind != "summary"
    }

    #[test]
    fn the_counts_are_one_line() {
        let held = |text: &str| gone(text, true, Some(1), "markdown", "file:/n/a.md");
        let one = Output {
            named: vec![named(held(A), vec![])],
        };
        assert_eq!(counts(&one), "forgotten 1, belonging 0, unchanged 0\n");
        let three = Output {
            named: vec![named(
                held(A),
                vec![
                    held(B),
                    held(C),
                    gone(C, true, None, "summary", "summary:x"),
                ],
            )],
        };
        assert_eq!(counts(&three), "forgotten 1, belonging 3, unchanged 0\n");
        let none = Output {
            named: vec![named(
                gone(A, false, Some(1), "markdown", "file:/n/a.md"),
                vec![],
            )],
        };
        assert_eq!(counts(&none), "forgotten 0, belonging 0, unchanged 1\n");
    }

    #[test]
    fn each_entry_forgotten_has_its_line() {
        let output = Output {
            named: vec![
                named(
                    gone(A, true, Some(2), "session", "file:/home/me/a.jsonl"),
                    vec![
                        gone(B, true, Some(1), "session", "file:/home/me/b.jsonl"),
                        gone(C, true, None, "markdown", "file:/home/me/c.md"),
                        gone(A, true, Some(1), "summary", "summary:x"),
                    ],
                ),
                named(gone(B, false, Some(1), "markdown", "file:/n/x.md"), vec![]),
            ],
        };
        assert_eq!(
            plain(&lines(&output, &reads)),
            [
                format!(
                    "bilbo: forgot {A}: its label was file:/home/me/a.jsonl; bilbo read {A}#g2 prints the outline of what it held"
                ),
                format!(
                    "bilbo: forgot {B} with {A}: its label was file:/home/me/b.jsonl; bilbo read {B}#g1 prints the outline of what it held"
                ),
                format!("bilbo: forgot {C} with {A}: its label was file:/home/me/c.md"),
                format!("bilbo: forgot {A} with {A}: its label was summary:x"),
            ]
        );
        let odd = Output {
            named: vec![named(
                gone(A, true, None, "markdown", "file:/n/a\tb\nc.md"),
                vec![],
            )],
        };
        let said = plain(&lines(&odd, &reads));
        assert_eq!(said.len(), 1);
        assert_eq!(
            said[0],
            format!("bilbo: forgot {A}: its label was file:/n/a\\tb\\nc.md")
        );
    }

    fn first(text: &str) -> &str {
        text.lines().next().unwrap_or_default()
    }

    #[test]
    fn each_outcome_has_its_mark_and_its_first_line() {
        use crate::console::view::View;
        let held = |text: &str| gone(text, true, Some(1), "markdown", "file:/n/a.md");
        let done = Output {
            named: vec![named(held(A), vec![held(B), held(C), held(B)])],
        };
        assert_eq!(
            human(&done, false, &View::HUMAN),
            "\x1b[32m◆\x1b[39m  forgot 1 entry\n   \x1b[2m3 belonging\x1b[22m\n"
        );
        let left = Output {
            named: vec![named(
                gone(A, false, Some(1), "markdown", "file:/n/a.md"),
                vec![held(B)],
            )],
        };
        let said = human(&left, false, &View::HUMAN);
        assert_eq!(
            first(&said),
            "\x1b[32m◆\x1b[39m  forgot what was left of 1 entry"
        );
        assert!(said.contains("1 belonging, 1 unchanged"));
        let nothing = Output {
            named: vec![named(
                gone(A, false, Some(1), "markdown", "file:/n/a.md"),
                vec![],
            )],
        };
        let said = human(&nothing, false, &View::HUMAN);
        assert_eq!(first(&said), "\x1b[2m◇\x1b[22m  nothing new to forget");
        assert!(said.contains("1 unchanged"));
        for output in [&done, &left, &nothing] {
            let failed = human(output, true, &View::HUMAN);
            assert!(
                first(&failed).starts_with("\x1b[33m▲\x1b[39m  "),
                "{failed}"
            );
        }
        assert!(!human(&done, true, &View::HUMAN).contains("0 entries"));
        let many = Output {
            named: vec![named(held(A), vec![]), named(held(B), vec![])],
        };
        assert_eq!(
            first(&human(&many, false, &View::HUMAN)),
            "\x1b[32m◆\x1b[39m  forgot 2 entries"
        );
    }

    #[test]
    fn the_command_in_a_forgotten_line_is_a_piece() {
        let output = Output {
            named: vec![named(
                gone(A, true, Some(2), "session", "file:/home/me/a.jsonl"),
                vec![],
            )],
        };
        let said = &lines(&output, &reads)[0];
        let command = format!("bilbo read {A}#g2");
        let runs: Vec<&str> = said
            .runs
            .iter()
            .filter(|run| run.kind == crate::console::message::Kind::Command)
            .map(|run| &said.text[run.start..run.end])
            .collect();
        assert_eq!(runs, [command.as_str()]);
        let data: Vec<&str> = said
            .runs
            .iter()
            .filter(|run| run.kind == crate::console::message::Kind::Data)
            .map(|run| &said.text[run.start..run.end])
            .collect();
        assert_eq!(data, ["file:/home/me/a.jsonl"]);
    }

    #[test]
    fn a_run_that_stopped_names_its_entries_by_id() {
        assert_eq!(
            stopped(&[id(A)]).text,
            format!("stopped part way: bilbo forget {A} finishes it")
        );
        assert_eq!(
            stopped(&[id(C), id(A), id(B)]).text,
            format!("stopped part way: bilbo forget {C} {A} {B} finishes it")
        );
    }
}
