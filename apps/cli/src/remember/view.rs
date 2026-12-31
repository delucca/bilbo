use bilbo_entries::exclude::sweep::Left;
use bilbo_entries::remember::{Item, Met, Outcome, Output, Tally};

use crate::console::facts;
use crate::console::message::{Message, line};
use crate::console::summary::Summary;
use crate::console::text::{count, home_path, size};
use crate::console::theme::Mark;
use crate::console::view::View;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Totals {
    pub tally: Tally,
    pub claimed: u64,
    pub records: u64,
    pub raw_bytes: u64,
    pub stored_bytes: u64,
    pub updated: u64,
}

impl Totals {
    pub fn of(outputs: &[Output]) -> Totals {
        let mut totals = Totals::default();
        for output in outputs {
            let tally = output.tally();
            totals.tally.new += tally.new;
            totals.tally.appended += tally.appended;
            totals.tally.new_generation += tally.new_generation;
            totals.tally.unchanged += tally.unchanged;
            totals.tally.refused += tally.refused;
            totals.claimed += output.claimed;
            totals.records += output.records;
            totals.raw_bytes += output.raw_bytes;
            totals.stored_bytes += output.stored_bytes;
            totals.updated += output.items.iter().filter(|item| updated(item)).count() as u64;
        }
        totals
    }

    /// An entry the sweep forgot is one the run updated, and so is each that went with it.
    pub fn forgot(&mut self, left: &[Left]) {
        self.updated += left.iter().map(|left| 1 + left.with).sum::<u64>();
    }

    pub fn kept(&self) -> u64 {
        self.tally.new + self.tally.appended + self.tally.new_generation
    }
}

pub struct Run {
    pub by_hand: bool,
    pub trouble: bool,
}

pub fn troubled(lines: &[Message], close: bool) -> bool {
    close
        || lines
            .iter()
            .any(|line| matches!(line.mark, Mark::Warning | Mark::Error))
}

fn updated(item: &Item) -> bool {
    matches!(item.outcome, Outcome::Unchanged(_) | Outcome::Refused(_))
        && (item.moved.is_some()
            || matches!(item.forgotten, Some(Met::Again { .. }))
            || item.tagged
            || item.recorded)
}

pub fn plain(output: &Output) -> String {
    plain_totals(&Totals::of(std::slice::from_ref(output)))
}

pub fn human(output: &Output, run: &Run, view: &View) -> String {
    human_totals(&Totals::of(std::slice::from_ref(output)), run, view)
}

pub fn counts(totals: &Totals) -> String {
    let tally = &totals.tally;
    format!(
        "new {}, appended {}, new generation {}, unchanged {}, refused {}",
        tally.new, tally.appended, tally.new_generation, tally.unchanged, tally.refused,
    )
}

pub fn plain_totals(totals: &Totals) -> String {
    format!(
        "{}\nrecords {}, raw bytes {}, stored bytes {}\n",
        counts(totals),
        totals.records,
        totals.raw_bytes,
        totals.stored_bytes,
    )
}

pub fn human_totals(totals: &Totals, run: &Run, view: &View) -> String {
    if run.by_hand && totals.claimed == 0 {
        return String::new();
    }
    let kept = totals.kept();
    let changed = kept > 0 || totals.updated > 0;
    let mark = if run.trouble {
        Mark::Warning
    } else if changed {
        Mark::Done
    } else if totals.claimed > 0 {
        Mark::Same
    } else {
        Mark::Nothing
    };
    let clause = if kept > 0 {
        format!("remembered {}", count(kept, "entry", "entries"))
    } else if totals.updated > 0 {
        format!("updated {}", count(totals.updated, "entry", "entries"))
    } else if totals.claimed > 0 {
        "nothing new to remember".to_owned()
    } else {
        "nothing to keep".to_owned()
    };
    let tally = &totals.tally;
    let mut summary = Summary::new(mark, clause).counts(&[
        (tally.new, "new", "new"),
        (tally.appended, "appended", "appended"),
        (tally.new_generation, "new generation", "new generation"),
        (tally.unchanged, "unchanged", "unchanged"),
        (tally.refused, "refused", "refused"),
    ]);
    if totals.records > 0 {
        summary = summary.measure(format!(
            "{}, {} raw, {} stored",
            count(totals.records, "record", "records"),
            size(totals.raw_bytes),
            size(totals.stored_bytes)
        ));
    }
    let mut text = summary.message().human_lines(view).join("\n");
    text.push('\n');
    text
}

pub struct Look {
    pub path: String,
    pub read_as: String,
    pub title: String,
    pub lines: String,
}

impl Look {
    fn rows(&self) -> [(&'static str, &str); 4] {
        [
            ("capture", &self.path),
            ("read as", &self.read_as),
            ("title", &self.title),
            ("lines", &self.lines),
        ]
    }
}

pub fn look_outcome(look: Look) -> crate::console::outcome::Outcome {
    crate::console::outcome::Outcome::new(look_plain(&look))
        .with_human(move |shown| look_human(&look, shown))
        .on_every_terminal()
}

pub fn look_plain(look: &Look) -> String {
    look.rows()
        .iter()
        .map(|(key, value)| format!("{key}: {value}\n"))
        .collect()
}

pub fn look_human(look: &Look, view: &View) -> String {
    let rows: Vec<(&str, String)> = look
        .rows()
        .iter()
        .map(|(key, value)| {
            let value = match *key {
                "capture" if view.human => home_path(value, view.home),
                "capture" => (*value).to_owned(),
                "title" => line(view, value),
                _ => (*value).to_owned(),
            };
            (*key, value)
        })
        .collect();
    facts::lines(view, &rows)
        .into_iter()
        .map(|fact| fact + "\n")
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bilbo_entries::remember::{Item, Outcome, Output};
    use bilbo_store::id::Id;

    use super::{Run, Totals, human, plain, plain_totals};
    use crate::console::view::View;

    fn output(claimed: u64, outcomes: Vec<Outcome>) -> Output {
        Output {
            target: PathBuf::from("/notes"),
            kind: Some("markdown".to_owned()),
            claimed,
            items: outcomes
                .into_iter()
                .map(|outcome| Item {
                    path: PathBuf::from("/notes/a.md"),
                    outcome,
                    moved: None,
                    carried: None,
                    withdrew: None,
                    forgotten: None,
                    held_by: None,
                    tagged: false,
                    recorded: false,
                })
                .collect(),
            records: 3,
            raw_bytes: 40,
            stored_bytes: 50,
            tagged: 0,
            left_in_recall: 0,
        }
    }

    fn id() -> Id {
        Id::from_bytes([1; 16])
    }

    #[test]
    fn the_plain_output_is_two_lines_of_counts() {
        let output = output(
            3,
            vec![
                Outcome::New(id()),
                Outcome::Appended(id()),
                Outcome::Refused("x".to_owned()),
            ],
        );
        assert_eq!(
            plain(&output),
            "new 1, appended 1, new generation 0, unchanged 0, refused 1\n\
             records 3, raw bytes 40, stored bytes 50\n"
        );
    }

    fn said(output: &Output, by_hand: bool, trouble: bool) -> String {
        let run = Run { by_hand, trouble };
        human(output, &run, &View::HUMAN)
    }

    #[test]
    fn each_outcome_has_its_mark_and_its_first_line() {
        let cases = [
            (
                output(2, vec![Outcome::New(id()), Outcome::Appended(id())]),
                false,
                "\x1b[32m◆\x1b[39m  remembered 2 entries\n   \x1b[2m1 new, 1 appended\x1b[22m\n   \x1b[2m3 records, 40 bytes raw, 50 bytes stored\x1b[22m\n",
            ),
            (
                output(1, vec![Outcome::New(id())]),
                false,
                "\x1b[32m◆\x1b[39m  remembered 1 entry\n   \x1b[2m1 new\x1b[22m\n   \x1b[2m3 records, 40 bytes raw, 50 bytes stored\x1b[22m\n",
            ),
            (
                output(2, vec![Outcome::Unchanged(id()), Outcome::Unchanged(id())]),
                true,
                "\x1b[2m◇\x1b[22m  nothing new to remember\n   \x1b[2m2 unchanged\x1b[22m\n   \x1b[2m3 records, 40 bytes raw, 50 bytes stored\x1b[22m\n",
            ),
        ];
        for (output, _, expected) in cases {
            assert_eq!(said(&output, true, false), expected.to_owned());
        }
    }

    #[test]
    fn a_run_by_hand_that_claimed_nothing_prints_no_summary_and_a_pass_says_so() {
        let nothing = output(0, vec![]);
        assert_eq!(said(&nothing, true, false), "");
        assert_eq!(said(&nothing, true, true), "");
        assert!(said(&nothing, false, false).starts_with("\x1b[2m○\x1b[22m  nothing to keep\n"));
    }

    #[test]
    fn the_mark_is_the_first_of_trouble_change_nothing_to_do_nothing_there() {
        let mark = |text: String| text.lines().next().unwrap_or_default().to_owned();
        let tagged = |outcome| {
            let mut out = output(1, vec![outcome]);
            out.items[0].tagged = true;
            out
        };
        let rows = [
            (
                output(0, vec![]),
                false,
                true,
                "\x1b[33m▲\x1b[39m  nothing to keep",
            ),
            (
                output(2, vec![Outcome::New(id()), Outcome::Appended(id())]),
                true,
                true,
                "\x1b[33m▲\x1b[39m  remembered 2 entries",
            ),
            (
                tagged(Outcome::Unchanged(id())),
                true,
                false,
                "\x1b[32m◆\x1b[39m  updated 1 entry",
            ),
            (
                output(1, vec![Outcome::Unchanged(id())]),
                true,
                true,
                "\x1b[33m▲\x1b[39m  nothing new to remember",
            ),
            (
                output(1, vec![Outcome::Unchanged(id())]),
                true,
                false,
                "\x1b[2m◇\x1b[22m  nothing new to remember",
            ),
        ];
        for (output, by_hand, trouble, first) in rows {
            let by_hand = by_hand && output.claimed > 0;
            assert_eq!(mark(said(&output, by_hand, trouble)), first);
        }
        assert!(!mark(said(&tagged(Outcome::Unchanged(id())), true, false)).contains("nothing"));
    }

    #[test]
    fn an_entry_updated_is_counted_once() {
        let mut out = output(4, vec![Outcome::Unchanged(id()); 4]);
        out.items[0].moved = Some(bilbo_entries::remember::Moved {
            id: id(),
            from: bilbo_store::labels::CaptureLabel::new("file:/n/old.md".to_owned())
                .expect("a label"),
            bytes: 1,
        });
        out.items[0].tagged = true;
        out.items[1].tagged = true;
        out.items[2].forgotten = Some(bilbo_entries::remember::Met::Again { id: id(), bytes: 1 });
        out.items[3].recorded = true;
        assert_eq!(Totals::of(std::slice::from_ref(&out)).updated, 4);
        assert!(said(&out, true, false).starts_with("\x1b[32m◆\x1b[39m  updated 4 entries"));
        let mut kept = output(1, vec![Outcome::New(id())]);
        kept.items[0].tagged = true;
        assert_eq!(Totals::of(std::slice::from_ref(&kept)).updated, 0);
        let mut refused = output(1, vec![Outcome::Refused("x".into())]);
        refused.items[0].forgotten =
            Some(bilbo_entries::remember::Met::Again { id: id(), bytes: 1 });
        assert_eq!(Totals::of(std::slice::from_ref(&refused)).updated, 1);
        let mut only = output(1, vec![Outcome::Unchanged(id())]);
        only.items[0].recorded = true;
        assert!(said(&only, true, false).starts_with("\x1b[32m◆\x1b[39m  updated 1 entry"));
    }

    #[test]
    fn the_measure_line_is_whole_or_absent() {
        let mut none = output(1, vec![Outcome::Unchanged(id())]);
        none.records = 0;
        assert!(!said(&none, true, false).contains("raw"));
        let mut empty = output(1, vec![Outcome::New(id())]);
        empty.records = 1;
        empty.raw_bytes = 0;
        empty.stored_bytes = 0;
        assert!(said(&empty, true, false).contains("1 record, 0 bytes raw, 0 bytes stored"));
    }

    #[test]
    fn the_totals_of_several_outputs_add_up() {
        let outputs = [
            output(2, vec![Outcome::New(id()), Outcome::Unchanged(id())]),
            output(1, vec![Outcome::Refused("x".to_owned())]),
        ];
        let totals = Totals::of(&outputs);
        assert_eq!(totals.claimed, 3);
        assert_eq!(
            plain_totals(&totals),
            "new 1, appended 0, new generation 0, unchanged 1, refused 1\n\
             records 6, raw bytes 80, stored bytes 100\n"
        );
        assert_eq!(
            plain_totals(&Totals::of(&[])),
            plain_totals(&Totals::default())
        );
    }

    #[test]
    fn a_looks_title_is_escaped_on_every_terminal() {
        use super::{Look, look_plain};
        let look = || Look {
            path: "/home/me/state/.looks/a-b.capture".to_owned(),
            read_as: "html".to_owned(),
            title: "Beds \u{202e}evil".to_owned(),
            lines: "1-2 of 2".to_owned(),
        };
        let agent = View {
            terminal: true,
            human: false,
            paint: false,
            ..View::HUMAN
        };
        let outcome = super::look_outcome(look());
        for view in [&View::HUMAN, &agent] {
            let shown = outcome.stdout(view);
            assert!(
                shown.contains("title: Beds \\u{202e}evil") || shown.contains("Beds \\u{202e}evil"),
                "{shown:?}"
            );
            assert!(!shown.contains('\u{202e}'), "{shown:?}");
        }
        let pipe = outcome.stdout(&View::PLAIN);
        assert!(pipe.contains('\u{202e}'), "{pipe:?}");
        assert_eq!(pipe, look_plain(&look()));
    }

    #[test]
    fn a_looks_path_is_shortened_only_at_the_home_folder_itself() {
        use super::{Look, look_human};
        let at = View {
            home: Some("/home/me"),
            ..View::HUMAN
        };
        let show = |path: &str| {
            look_human(
                &Look {
                    path: path.to_owned(),
                    read_as: "text".to_owned(),
                    title: "-".to_owned(),
                    lines: "1-1 of 1".to_owned(),
                },
                &at,
            )
        };
        assert!(
            show("/home/me backup/state/.looks/a-b.capture").contains(" /home/me backup/state/")
        );
        assert!(show("/home/me/state/.looks/a-b.capture").contains(" ~/state/"));
    }
}
