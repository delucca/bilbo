use bilbo_search::index::{Index, IndexError};
use bilbo_search::position::Manifest;
use bilbo_search::update::{self, Plan, Reason};
use bilbo_search::work::Error;
use bilbo_store::segments::Store;

use crate::console::indexing::Indexing;
use crate::console::message::{Message, sanitize, then_command_escaped};
use crate::console::text::count;
use crate::console::theme::Mark;

#[derive(Default)]
pub struct Updated {
    pub messages: Vec<Message>,
    /// The index is not at the store's cursor, or an entry was left out: the run exits 1.
    pub refused: bool,
    /// The update stopped for an error, so the index is as it was: no later update is tried.
    pub fatal: bool,
}

/// Leaves no writer open on any path. A build of no more entries than `kept` says nothing: nothing was lost to it.
pub fn update(
    store: &Store,
    index: &mut dyn Index,
    tries: u8,
    kept: u64,
    indexing: &Indexing<'_>,
) -> Updated {
    indexing.progress.indexing();
    let manifest = Manifest::new(
        indexing.request.chunk,
        indexing.tokenizer_id,
        &indexing.request.render,
    );
    let work = match update::plan(&manifest, tries, store, index) {
        Ok(Plan::Current) => return Updated::default(),
        Ok(Plan::Work(work)) => work,
        Err(error) => return failed(&describe(&error)),
    };
    let mut updated = Updated::default();
    match work.rebuilds() {
        Some(Reason::Unmade) if work.entries() as u64 > kept => {
            indexing.progress.said(&building(work.entries() as u64));
        }
        Some(Reason::Manifest) => indexing.progress.said(&Message::info(
            "rebuilding the search index: its settings or this bilbo's rules changed",
        )),
        Some(Reason::Catalog) => indexing.progress.said(&Message::info(
            "rebuilding the search index: the store's catalog is not the one it was made from",
        )),
        _ => {}
    }
    let tokenizer = match (indexing.tokenizer)() {
        Ok(tokenizer) => tokenizer,
        Err(failure) => {
            let mut said = failed(&failure.message());
            updated.messages.append(&mut said.messages);
            updated.refused = true;
            updated.fatal = true;
            return updated;
        }
    };
    match update::apply(
        work,
        &indexing.request,
        store,
        store,
        indexing.readers,
        &tokenizer,
        index,
    ) {
        Ok(output) => {
            updated.refused = !output.failed.is_empty();
            updated.messages.extend(
                output
                    .failed
                    .iter()
                    .map(|(id, why)| Message::warning(&format!("left out {id}: {why}"))),
            );
        }
        Err(error) => {
            let mut said = failed(&describe(&error));
            updated.messages.append(&mut said.messages);
            updated.refused = true;
            updated.fatal = true;
        }
    }
    updated
}

fn building(entries: u64) -> Message {
    Message::info(&format!(
        "building the search index: {}",
        count(entries, "entry", "entries")
    ))
}

/// Only the index's own failure is something `bilbo reindex` repairs: a folder that is not
/// bilbo's is left alone by everything.
fn describe(error: &Error) -> Message {
    match error {
        Error::Index(IndexError::Failed { .. } | IndexError::Inconsistent(_)) => {
            then_command_escaped(
                Mark::Error,
                &format!("{error}; "),
                "bilbo reindex",
                " makes the index again",
            )
        }
        _ => Message::error(sanitize(&error.to_string())),
    }
}

fn failed(error: &Message) -> Updated {
    Updated {
        messages: vec![error.clone().after("the search index was not updated: ")],
        refused: true,
        fatal: true,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bilbo_search::index::IndexError;
    use bilbo_search::work::Error;

    use super::{building, describe};

    #[test]
    fn the_count_is_singular_at_one_and_grouped_at_a_thousand() {
        assert_eq!(building(1).text, "building the search index: 1 entry");
        assert_eq!(
            building(1240).text,
            "building the search index: 1,240 entries"
        );
    }

    #[test]
    fn remember_names_reindex_for_an_index_that_does_not_agree_with_itself() {
        let remedy = "; bilbo reindex makes the index again";
        let text = |error: &Error| describe(error).text;
        let inconsistent = Error::Index(IndexError::Inconsistent(
            "a posting names a document outside the index",
        ));
        assert!(text(&inconsistent).ends_with(remedy));
        let foreign = Error::Index(IndexError::Foreign(PathBuf::from("/c/index")));
        assert!(!text(&foreign).contains("reindex"));
    }
}
