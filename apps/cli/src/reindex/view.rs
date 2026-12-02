use bilbo_search::work::Output;

use crate::console::message::{Message, sanitize};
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
        runs: Vec::new(),
        mark: Mark::Info,
        text: sanitize(&format!(
            "left out {} of kind {kind}: no reader reads it",
            count(*entries, "entry", "entries")
        )),
        details: Vec::new(),
    });
    let failed = output.failed.iter().map(|(id, why)| Message {
        runs: Vec::new(),
        mark: Mark::Warning,
        text: sanitize(&format!("left out {id}: {why}")),
        details: Vec::new(),
    });
    kinds.chain(failed).collect()
}

pub fn human(output: &Output, milliseconds: u128, trouble: bool, view: &View) -> String {
    let mark = if trouble || !output.failed.is_empty() {
        Mark::Warning
    } else if output.entries > 0 {
        Mark::Done
    } else {
        Mark::Nothing
    };
    let clause = if output.entries > 0 {
        format!("indexed {}", count(output.entries, "entry", "entries"))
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

    use super::left_out;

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
}
