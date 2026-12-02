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
            "left out {entries} {} of kind {kind}: no reader reads it",
            if *entries == 1 { "entry" } else { "entries" }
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
