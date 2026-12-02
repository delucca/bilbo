use bilbo_search::work::Output;

use crate::console::message::{Message, NOTHING_KEPT, sanitize};
use crate::console::summary::Summary;
use crate::console::text::{count, size, span};
use crate::console::theme::Mark;
use crate::console::view::View;

fn unread(output: &Output) -> u64 {
    output.unread.values().sum()
}

pub fn plain(output: &Output, milliseconds: u128) -> String {
    format!(
        "entries {}, chunks {}, unread {}, failed {}\nindex bytes {}, milliseconds {milliseconds}\n",
        output.entries,
        output.chunks,
        unread(output),
        output.failed.len(),
        output.index_bytes,
    )
}

pub fn left_out(output: &Output) -> Vec<Message> {
    let kinds = output.unread.iter().map(|(kind, entries)| Message {
        person_only: false,
        runs: Vec::new(),
        mark: Mark::Info,
        text: sanitize(&format!(
            "left out {} of kind {kind}: no reader reads it",
            count(*entries, "entry", "entries")
        )),
        details: Vec::new(),
    });
    let failed = output.failed.iter().map(|(id, why)| Message {
        person_only: false,
        runs: Vec::new(),
        mark: Mark::Warning,
        text: sanitize(&format!("left out {id}: {why}")),
        details: Vec::new(),
    });
    kinds.chain(failed).collect()
}

pub fn human(output: &Output, milliseconds: u128, trouble: bool, view: &View) -> String {
    human_with(output, milliseconds, trouble, false, view)
}

/// `empty`: the store said, while this run held it, that it holds no entry.
pub fn human_with(
    output: &Output,
    milliseconds: u128,
    trouble: bool,
    empty: bool,
    view: &View,
) -> String {
    let mark = if trouble || !output.failed.is_empty() {
        Mark::Warning
    } else if output.entries > 0 {
        Mark::Done
    } else {
        Mark::Nothing
    };
    let clause = if output.entries > 0 {
        format!("indexed {}", count(output.entries, "entry", "entries"))
    } else if empty && !trouble && output.failed.is_empty() {
        format!("nothing to index: {NOTHING_KEPT}")
    } else {
        "nothing to index".to_owned()
    };
    let message = Summary::new(mark, clause)
        .counts(&[
            (output.chunks, "chunk", "chunks"),
            (unread(output), "unread", "unread"),
            (output.failed.len() as u64, "failed", "failed"),
        ])
        .measure(format!(
            "{} index in {}",
            size(output.index_bytes),
            span(u64::try_from(milliseconds).unwrap_or(u64::MAX))
        ))
        .message();
    let mut text = message.human_lines(view).join("\n");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use bilbo_search::work::Output;

    use super::{human, left_out};
    use crate::console::view::View;

    #[test]
    fn the_count_is_singular_at_one_and_grouped_at_a_thousand() {
        for (entries, text) in [
            (1, "left out 1 entry of kind pdf: no reader reads it"),
            (
                1240,
                "left out 1,240 entries of kind pdf: no reader reads it",
            ),
        ] {
            let output = Output {
                entries: 0,
                chunks: 0,
                unread: [("pdf".to_owned(), entries)].into(),
                failed: Vec::new(),
                index_bytes: 0,
            };
            assert_eq!(left_out(&output)[0].text, text);
        }
    }

    fn indexed(entries: u64, chunks: u64, unread: u64, failed: bool, bytes: u64) -> Output {
        Output {
            entries,
            chunks,
            unread: if unread > 0 {
                [("pdf".to_owned(), unread)].into()
            } else {
                Default::default()
            },
            failed: if failed {
                vec![(
                    bilbo_store::id::Id::from_bytes([7; 16]),
                    "damaged".to_owned(),
                )]
            } else {
                Vec::new()
            },
            index_bytes: bytes,
        }
    }

    fn first(text: &str) -> &str {
        text.lines().next().unwrap_or_default()
    }

    #[test]
    fn each_outcome_has_its_mark_and_its_first_line() {
        let done = human(&indexed(2, 1, 0, false, 4933), 700, false, &View::HUMAN);
        assert_eq!(
            done,
            "\x1b[32m◆\x1b[39m  indexed 2 entries\n   \x1b[2m1 chunk\x1b[22m\n   \x1b[2m4.8 KiB index in 0.7s\x1b[22m\n"
        );
        let one = human(&indexed(1, 3, 0, false, 10), 0, false, &View::HUMAN);
        assert_eq!(first(&one), "\x1b[32m◆\x1b[39m  indexed 1 entry");
        let failed = human(&indexed(2, 1, 0, true, 10), 0, false, &View::HUMAN);
        assert_eq!(first(&failed), "\x1b[33m▲\x1b[39m  indexed 2 entries");
        assert!(failed.contains("1 failed"));
        let empty = human(&indexed(0, 0, 0, false, 10), 0, false, &View::HUMAN);
        assert_eq!(first(&empty), "\x1b[2m○\x1b[22m  nothing to index");
    }

    #[test]
    fn the_measure_line_is_whole_or_absent() {
        let none = human(&indexed(0, 0, 0, false, 0), 0, false, &View::HUMAN);
        assert!(
            none.ends_with("   \x1b[2m0 bytes index in 0.0s\x1b[22m\n"),
            "{none:?}"
        );
        let some = human(&indexed(1, 1, 0, false, 1), 1, false, &View::HUMAN);
        assert!(some.contains("1 byte index in 0.0s"), "{some:?}");
    }

    #[test]
    fn nothing_indexed_is_not_an_empty_store() {
        let unread = human(&indexed(0, 0, 2, false, 10), 5, false, &View::HUMAN);
        assert_eq!(first(&unread), "\x1b[2m○\x1b[22m  nothing to index");
        assert!(unread.contains("2 unread"));
        let refused = human(&indexed(2, 1, 0, false, 10), 5, true, &View::HUMAN);
        assert_eq!(first(&refused), "\x1b[33m▲\x1b[39m  indexed 2 entries");
        assert!(!unread.contains("kept yet"));
    }
}
