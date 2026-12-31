use bilbo_entries::remember::{self, Output};
use bilbo_store::labels::Tag;

use crate::console::message::{
    Message, Piece, new_tags, renders_as_written, shell_word, then_command_escaped,
};
use crate::console::outcome::{Failure, Outcome};
use crate::console::text::count;
use crate::console::theme::Mark;

pub fn for_person(messages: Vec<Message>) -> Vec<Message> {
    messages.into_iter().map(Message::for_person).collect()
}

pub fn refusals(outputs: &[Output]) -> Vec<Message> {
    outputs
        .iter()
        .flat_map(|output| &output.items)
        .filter_map(|item| match &item.outcome {
            remember::Outcome::Refused(reason) => Some(refusal(item, reason)),
            _ => None,
        })
        .collect()
}

fn refusal(item: &remember::Item, reason: &str) -> Message {
    let head = format!("refused {}: ", item.path.display());
    let label = item.held_by.as_ref().map(ToString::to_string);
    let held = label.as_deref().and_then(|label| {
        let at = reason.find(HELD_BY)? + HELD_BY.len();
        reason[at..]
            .starts_with(label)
            .then(|| (at, at + label.len()))
    });
    match (label.as_deref(), held) {
        (Some(label), Some((from, to))) => Message::escaped_of(
            Mark::Warning,
            &[
                Piece::Words(&format!("{head}{}", &reason[..from])),
                Piece::Data(label),
                Piece::Words(&reason[to..]),
            ],
        ),
        _ => Message::warning(&format!("{head}{reason}")),
    }
}

const HELD_BY: &str = " is held by ";

pub fn moves(outputs: &[Output]) -> Vec<Message> {
    outputs
        .iter()
        .flat_map(|output| &output.items)
        .filter_map(|item| {
            let moved = item.moved.as_ref()?;
            Some(Message::escaped_of(
                Mark::Info,
                &[
                    Piece::Words(&format!(
                        "moved {}: its id {} was held by ",
                        item.path.display(),
                        moved.id
                    )),
                    Piece::Data(&moved.from.to_string()),
                ],
            ))
        })
        .collect()
}

pub fn withdrawals(outputs: &[Output]) -> Vec<Message> {
    outputs
        .iter()
        .flat_map(|output| &output.items)
        .filter_map(|item| {
            let (remember::Outcome::NewGeneration(id), Some(generation)) =
                (&item.outcome, item.withdrew)
            else {
                return None;
            };
            Some(then_command_escaped(
                Mark::Info,
                &format!("withdrew {}: its file is gone; ", item.path.display()),
                &format!("bilbo read {id}#g{}", generation.0),
                " prints the outline of what it held",
            ))
        })
        .collect()
}

pub fn passed(outputs: &[Output]) -> Vec<Message> {
    outputs
        .iter()
        .flat_map(|output| &output.items)
        .filter_map(|item| {
            let Some(remember::Met::Own { id, .. }) = item.forgotten.as_ref() else {
                return None;
            };
            let path = item.path.to_string_lossy();
            let said = format!("passed over {path}: its entry {id} was forgotten");
            Some(if renders_as_written(&path) {
                then_command_escaped(
                    Mark::Info,
                    &format!("{said}; "),
                    &format!("bilbo remember {}", shell_word(&path)),
                    " keeps it again",
                )
            } else {
                Message::info(&said)
            })
        })
        .collect()
}

pub fn left(outputs: &[Output]) -> Vec<Message> {
    outputs
        .iter()
        .filter(|output| output.left_in_recall > 0)
        .map(|output| {
            Message::info(&format!(
                "recall still gives {} whose file is gone from {}; a follow that keeps no file withdraws nothing",
                count(output.left_in_recall, "entry", "entries"),
                output.target.display()
            ))
        })
        .collect()
}

pub fn again(outputs: &[Output]) -> Vec<Message> {
    outputs
        .iter()
        .flat_map(|output| &output.items)
        .filter_map(|item| {
            let remember::Met::Again { id, .. } = item.forgotten.as_ref()? else {
                return None;
            };
            let path = item.path.display();
            Some(Message::info(&match item.outcome {
                remember::Outcome::Refused(_) => format!(
                    "took {path} back as entry {id}, which was forgotten; its file was refused"
                ),
                _ => format!("kept {path} again: its entry {id} was forgotten"),
            }))
        })
        .collect()
}

pub fn tagged(output: &Output, fresh: &[Tag]) -> Vec<Message> {
    if output.tagged == 0 {
        return Vec::new();
    }
    std::iter::once(Message::info(&format!(
        "tagged {}",
        count(output.tagged, "entry", "entries")
    )))
    .chain(new_tags(fresh))
    .collect()
}

pub fn stopped(
    outputs: &[Output],
    mut diagnostics: Vec<Message>,
    failure: &Failure,
    by_hand: bool,
) -> Outcome {
    diagnostics.extend(for_person(refusals(outputs)));
    let outcome = Outcome::stopped(diagnostics, failure, "");
    let totals = super::view::Totals::of(outputs);
    if totals.kept() + totals.updated == 0 {
        return outcome;
    }
    let run = super::view::Run {
        by_hand,
        trouble: true,
    };
    outcome.with_human(move |view| super::view::human_totals(&totals, &run, view))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bilbo_entries::remember::{Item, Met, Moved, Outcome, Output};
    use bilbo_store::entries::Generation;
    use bilbo_store::id::Id;
    use bilbo_store::labels::CaptureLabel;

    use super::{again, moves, passed, refusals, withdrawals};
    use crate::console::theme::Mark;
    use crate::console::view::View;

    const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE";

    fn output(items: Vec<Item>) -> Output {
        Output {
            target: PathBuf::from("/home/me/notes"),
            kind: Some("markdown".to_owned()),
            claimed: items.len() as u64,
            items,
            records: 0,
            raw_bytes: 0,
            stored_bytes: 0,
            tagged: 0,
            left_in_recall: 0,
        }
    }

    fn item(path: &str, outcome: Outcome, moved: bool) -> Item {
        Item {
            path: PathBuf::from(path),
            outcome,
            moved: moved.then(|| Moved {
                id: Id::parse(ID).expect("an id"),
                from: CaptureLabel::new("file:/home/me/notes/decision-shed.md".into())
                    .expect("a label"),
                bytes: 90,
            }),
            carried: None,
            withdrew: None,
            forgotten: None,
            held_by: None,
            tagged: false,
            recorded: false,
        }
    }

    fn lines(messages: &[crate::console::message::Message]) -> Vec<String> {
        messages
            .iter()
            .flat_map(crate::console::message::Message::plain_lines)
            .collect()
    }

    #[test]
    fn a_moved_file_says_the_label_its_id_was_held_by() {
        let id = Id::parse(ID).expect("an id");
        let output = output(vec![
            item("/home/me/notes/a.md", Outcome::Unchanged(id), false),
            item(
                "/home/me/notes/report-shed.md",
                Outcome::Unchanged(id),
                true,
            ),
            item("/home/me/notes/b.md", Outcome::Unchanged(id), true),
        ]);
        let messages = moves(&[output]);
        assert!(messages.iter().all(|message| message.mark == Mark::Info));
        assert_eq!(
            lines(&messages),
            [
                format!(
                    "bilbo: moved /home/me/notes/report-shed.md: its id {ID} was held by file:/home/me/notes/decision-shed.md"
                ),
                format!(
                    "bilbo: moved /home/me/notes/b.md: its id {ID} was held by file:/home/me/notes/decision-shed.md"
                ),
            ]
        );
    }

    #[test]
    fn a_file_that_moved_and_was_then_refused_says_both() {
        let output = output(vec![item(
            "/home/me/notes/report-shed.md",
            Outcome::Refused("its entry would carry more than tag.cap tags (2)".to_owned()),
            true,
        )]);
        assert_eq!(
            lines(&refusals(std::slice::from_ref(&output))),
            [
                "bilbo: refused /home/me/notes/report-shed.md: its entry would carry more than tag.cap tags (2)"
            ]
        );
        assert_eq!(
            lines(&moves(std::slice::from_ref(&output))),
            [format!(
                "bilbo: moved /home/me/notes/report-shed.md: its id {ID} was held by file:/home/me/notes/decision-shed.md"
            )]
        );
    }

    #[test]
    fn a_withdrawn_entry_says_how_to_read_what_it_held() {
        let id = Id::parse(ID).expect("an id");
        let mut gone = item(
            "/home/me/notes/decision-shed.md",
            Outcome::NewGeneration(id),
            false,
        );
        gone.withdrew = Some(Generation(2));
        let output = output(vec![
            item("/home/me/notes/a.md", Outcome::Unchanged(id), false),
            item("/home/me/notes/b.md", Outcome::NewGeneration(id), false),
            gone,
        ]);
        let messages = withdrawals(&[output]);
        assert!(messages.iter().all(|message| message.mark == Mark::Info));
        assert_eq!(
            lines(&messages),
            [format!(
                "bilbo: withdrew /home/me/notes/decision-shed.md: its file is gone; bilbo read {ID}#g2 prints the outline of what it held"
            )]
        );
    }

    #[test]
    fn a_file_passed_over_says_whose_it_was_and_how_to_keep_it_again() {
        let id = Id::parse(ID).expect("an id");
        let mut over = item("/home/me/notes/shed.md", Outcome::Unchanged(id), false);
        over.forgotten = Some(Met::Own { id, bytes: 0 });
        let mut odd = item("/home/me/notes/x$(id)'s.md", Outcome::Unchanged(id), false);
        odd.forgotten = Some(Met::Own { id, bytes: 0 });
        let mut broken = item("/home/me/notes/x\ny.md", Outcome::Unchanged(id), false);
        broken.forgotten = Some(Met::Own { id, bytes: 0 });
        let mut reordering = item(
            "/home/me/notes/x\u{202e}y.md",
            Outcome::Unchanged(id),
            false,
        );
        reordering.forgotten = Some(Met::Own { id, bytes: 0 });
        let output = output(vec![
            item("/home/me/notes/a.md", Outcome::Unchanged(id), false),
            over,
            odd,
            broken,
            reordering,
        ]);
        let messages = passed(&[output]);
        assert!(messages.iter().all(|message| message.mark == Mark::Info));
        assert_eq!(
            lines(&messages),
            [
                format!(
                    "bilbo: passed over /home/me/notes/shed.md: its entry {ID} was forgotten; bilbo remember /home/me/notes/shed.md keeps it again"
                ),
                format!(
                    "bilbo: passed over /home/me/notes/x$(id)'s.md: its entry {ID} was forgotten; bilbo remember '/home/me/notes/x$(id)'\\''s.md' keeps it again"
                ),
                format!("bilbo: passed over /home/me/notes/x\\ny.md: its entry {ID} was forgotten"),
                format!(
                    "bilbo: passed over /home/me/notes/x\u{202e}y.md: its entry {ID} was forgotten"
                ),
            ]
        );
        let wide = View {
            columns: 400,
            ..View::HUMAN
        };
        for view in [&View::PLAIN, &wide] {
            let said: Vec<String> = messages
                .iter()
                .flat_map(|message| message.lines(view))
                .collect();
            assert_eq!(said.len(), 4, "{said:?}");
            for (at, line) in said.iter().enumerate() {
                assert_eq!(line.contains("keeps it again"), at < 2, "{line}");
            }
        }
    }

    fn forgotten(path: &str) -> Item {
        let id = Id::parse(ID).expect("an id");
        let mut passed = item(path, Outcome::Unchanged(id), false);
        passed.forgotten = Some(Met::Own { id, bytes: 64 });
        passed
    }

    #[test]
    fn the_count_is_singular_at_one_and_grouped_at_a_thousand() {
        for (tagged, text) in [(1, "tagged 1 entry"), (1240, "tagged 1,240 entries")] {
            let mut out = output(Vec::new());
            out.tagged = tagged;
            assert_eq!(super::tagged(&out, &[])[0].text, text);
        }
    }

    #[test]
    fn a_label_inside_a_refusal_is_data() {
        let narrow = View {
            columns: 40,
            paint: false,
            home: Some("/home/me"),
            ..View::HUMAN
        };
        let label = "file:/tmp/old /home/me/a.md";
        let reason = format!("its id {ID} is held by {label}");
        for (reason, rows) in [
            (
                reason.clone(),
                vec![
                    "▲  refused ~/notes/b.md: its id".to_owned(),
                    format!("   {ID} is held by"),
                    format!("   {label}"),
                ],
            ),
            (
                format!("{reason}, but this path was kept as entry {ID}"),
                vec![
                    "▲  refused ~/notes/b.md: its id".to_owned(),
                    format!("   {ID} is held by"),
                    format!("   {label}, but this"),
                    "   path was kept as entry".to_owned(),
                    format!("   {ID}"),
                ],
            ),
        ] {
            let mut refused = item(
                "/home/me/notes/b.md",
                Outcome::Refused(reason.clone()),
                false,
            );
            refused.held_by = Some(CaptureLabel::new(label.to_owned()).expect("a label"));
            let said = refusals(&[output(vec![refused])]);
            assert_eq!(said.len(), 1);
            assert_eq!(said[0].human_lines(&narrow), rows);
            assert_eq!(
                said[0].plain_lines(),
                [format!("bilbo: refused /home/me/notes/b.md: {reason}")]
            );
        }
        let mut other = item(
            "/home/me/notes/c.md",
            Outcome::Refused("too large".into()),
            false,
        );
        other.held_by = None;
        assert_eq!(
            refusals(&[output(vec![other])])[0].plain_lines(),
            ["bilbo: refused /home/me/notes/c.md: too large"]
        );
    }

    #[test]
    fn a_hint_that_does_not_apply_is_not_said() {
        let view = View {
            paint: false,
            columns: 400,
            ..View::HUMAN
        };
        for path in ["/home/me/notes/x\ny.md", "/home/me/notes/x\u{202e}y.md"] {
            let said = passed(&[output(vec![forgotten(path)])]);
            for line in said[0]
                .lines(&view)
                .into_iter()
                .chain(said[0].plain_lines())
            {
                assert!(!line.contains("bilbo remember"), "{line}");
                assert!(!line.contains("keeps it again"), "{line}");
            }
            assert!(said[0].runs.is_empty());
        }
        let said = passed(&[output(vec![forgotten("/home/me/notes/shed.md")])]);
        assert_eq!(said[0].runs.len(), 1);
    }

    #[test]
    fn a_file_kept_again_says_which_entry_came_back() {
        let id = Id::parse(ID).expect("an id");
        let mut kept = item("/home/me/notes/shed.md", Outcome::Appended(id), false);
        kept.forgotten = Some(Met::Again { id, bytes: 64 });
        let mut refused = item(
            "/home/me/notes/garden.md",
            Outcome::Refused("it is too large to keep: a frame holds at most 4 GiB".to_owned()),
            false,
        );
        refused.forgotten = Some(Met::Again { id, bytes: 64 });
        let mut over = item("/home/me/notes/b.md", Outcome::Unchanged(id), false);
        over.forgotten = Some(Met::Own { id, bytes: 0 });
        let output = output(vec![
            item("/home/me/notes/a.md", Outcome::Unchanged(id), false),
            kept,
            refused,
            over,
        ]);
        let messages = again(&[output]);
        assert!(messages.iter().all(|message| message.mark == Mark::Info));
        assert_eq!(
            lines(&messages),
            [
                format!("bilbo: kept /home/me/notes/shed.md again: its entry {ID} was forgotten"),
                format!(
                    "bilbo: took /home/me/notes/garden.md back as entry {ID}, which was forgotten; its file was refused"
                ),
            ]
        );
    }
}
