use bilbo_entries::follows::{self, Follow, Planned};
use bilbo_entries::kind::Kind;
use bilbo_entries::remember::{self, Output};
use bilbo_search::index::Index;
use bilbo_store::entries::{Entries, StoreError};
use bilbo_store::segments::{Closed, Held, Options, Store};

use super::disk::Disk;
use super::index::update;
use super::messages::{moves, passed, refusals, withdrawals};
use super::view;
use crate::console::closing::Closing;
use crate::console::env::Env;
use crate::console::indexing::Indexing;
use crate::console::message::{Message, notice_message, sanitize};
use crate::console::outcome::{Exit, Failure, Outcome};
use crate::console::settings::Settings;

/// Said instead of the store's Busy text, which says less.
const BUSY: &str = "another bilbo is writing the store; requested another pass over the follows";

#[derive(Default)]
pub struct Progress {
    /// Entries this invocation kept: a build of no more says nothing.
    pub kept: u64,
    /// An update failed for the whole index: none is tried again.
    pub fatal: bool,
}

pub struct Pass<'k> {
    planned: Vec<Planned<'k>>,
    pub messages: Vec<Message>,
    /// A follow could not run: the run exits 1.
    pub failed: bool,
}

impl<'k> Pass<'k> {
    pub fn plan(follows: &[Follow], kinds: &'k [Box<dyn Kind>]) -> Pass<'k> {
        Pass::plan_in(follows, kinds, &Disk)
    }

    pub fn plan_in(
        follows: &[Follow],
        kinds: &'k [Box<dyn Kind>],
        files: &dyn bilbo_entries::files::Files,
    ) -> Pass<'k> {
        let planned = follows::plan(follows, kinds, files);
        Pass {
            messages: planned_messages(&planned),
            failed: planned
                .iter()
                .any(|planned| matches!(planned, Planned::Failed(..))),
            planned,
        }
    }

    pub fn keep(&self, entries: &mut dyn Entries) -> Result<Vec<Output>, remember::Error> {
        follows::keep(&self.planned, &Disk, entries)
    }

    pub fn keep_into(
        &self,
        entries: &mut dyn Entries,
        outputs: &mut Vec<Output>,
    ) -> Result<(), remember::Error> {
        follows::keep_into(&self.planned, &Disk, entries, outputs)
    }
}

/// The store is opened even when nothing is claimed, so the timer's pass seals and rebuilds; a
/// bilbo that holds it is asked to rerun instead.
pub fn run(
    env: &mut Env,
    settings: &Settings,
    kinds: &[Box<dyn Kind>],
    indexing: &Indexing<'_>,
) -> Result<Outcome, Failure> {
    let pass = Pass::plan(&settings.follow.value, kinds);
    let mut diagnostics = pass.messages.clone();
    let layout = settings.layout();
    if let Err(error) = Store::check(&layout) {
        return Ok(Outcome::stopped(diagnostics, &Failure::from(error), ""));
    }
    let options = Options {
        held: Held::Flag,
        ..settings.store.options()
    };
    let notice = &mut env.notice;
    let mut store = match Store::open(&layout, options, &mut |n| notice(&notice_message(&n))) {
        Ok(store) => store,
        Err(StoreError::Busy) => {
            diagnostics.push(Message::info(BUSY));
            return Ok(Outcome::new("").with_diagnostics(diagnostics));
        }
        Err(error) => return Ok(Outcome::stopped(diagnostics, &Failure::from(error), "")),
    };
    let mut outputs = Vec::new();
    if let Err(error) = pass.keep_into(&mut store, &mut outputs) {
        let outcome = Outcome::stopped(
            diagnostics,
            &Failure::Refused(sanitize(&error.to_string())),
            "",
        );
        let outcome = outcome.with_person_diagnostics(refusals(&outputs));
        let totals = view::Totals::of(&outputs);
        if totals.kept() + totals.updated == 0 {
            return Ok(outcome);
        }
        let run = view::Run {
            by_hand: false,
            trouble: true,
        };
        return Ok(outcome.with_human(move |out| view::human_totals(&totals, &run, out)));
    }
    let kept = view::Totals::of(&outputs).kept();
    let closing = finish(
        store,
        &settings.follow.value,
        kinds,
        indexing,
        &mut *env.notice,
        kept,
    );
    diagnostics.extend(refusals(&outputs));
    if !closing.failed {
        diagnostics.extend(moves(&outputs));
        diagnostics.extend(withdrawals(&outputs));
        diagnostics.extend(passed(&outputs));
    }
    let person = closing.person;
    diagnostics.extend(closing.messages);
    Ok(outcome(
        &outputs,
        diagnostics,
        pass.failed || closing.failed || closing.refused,
    )
    .with_person_diagnostics(person))
}

pub fn finish(
    store: Store,
    follows: &[Follow],
    kinds: &[Box<dyn Kind>],
    indexing: &Indexing<'_>,
    notice: &mut dyn FnMut(&Message),
    kept: u64,
) -> Closing {
    let mut index = (indexing.index)(store.cache());
    let updated = update(
        &store,
        index.as_mut(),
        indexing.tries,
        kept,
        indexing,
        notice,
    );
    let progress = Progress {
        kept,
        fatal: updated.fatal,
    };
    let mut closing = close(
        store,
        index.as_mut(),
        follows,
        kinds,
        indexing,
        notice,
        progress,
    );
    let mut messages = updated.messages;
    messages.append(&mut closing.messages);
    closing.messages = messages;
    closing.refused |= updated.refused;
    closing
}

/// A pass never retries an entry the invocation tried already, and after an update that failed for the whole index it tries none.
pub fn close(
    mut store: Store,
    index: &mut dyn Index,
    follows: &[Follow],
    kinds: &[Box<dyn Kind>],
    indexing: &Indexing<'_>,
    notice: &mut dyn FnMut(&Message),
    mut progress: Progress,
) -> Closing {
    let mut closing = Closing::default();
    let mut said = Vec::new();
    loop {
        match store.close() {
            Ok(Closed::Released) => break,
            Ok(Closed::Again(again)) => {
                store = *again;
                let mut pass = Pass::plan(follows, kinds);
                closing.messages.append(&mut pass.messages);
                closing.refused |= pass.failed;
                let mut outputs = Vec::new();
                match pass.keep_into(&mut store, &mut outputs) {
                    Ok(()) => {
                        let totals = view::Totals::of(&outputs);
                        closing.refused |= totals.tally.refused > 0;
                        closing.messages.extend(refusals(&outputs));
                        let mut lines = moves(&outputs);
                        lines.extend(withdrawals(&outputs));
                        lines.extend(passed(&outputs));
                        said.push((closing.messages.len(), lines));
                        closing.messages.push(again_line(&totals));
                        progress.kept += totals.kept();
                        closing.kept += totals.kept();
                        if !progress.fatal {
                            let mut updated =
                                update(&store, index, 0, progress.kept, indexing, notice);
                            closing.messages.append(&mut updated.messages);
                            closing.refused |= updated.refused;
                            progress.fatal = updated.fatal;
                        }
                    }
                    Err(error) => again_failed(&error, &outputs, &mut closing),
                }
            }
            Err(error) => {
                closing
                    .messages
                    .push(Message::error(sanitize(&error.to_string())));
                closing.failed = true;
                break;
            }
        }
    }
    if !closing.failed {
        for (at, lines) in said.into_iter().rev() {
            closing.messages.splice(at..at, lines);
        }
    }
    closing
}

fn again_failed(error: &remember::Error, outputs: &[Output], closing: &mut Closing) {
    closing.person.extend(refusals(outputs));
    closing
        .messages
        .push(Message::error(sanitize(&error.to_string())));
    closing.failed = true;
}

fn again_line(totals: &view::Totals) -> Message {
    Message::info(&format!(
        "ran the follows again for another bilbo: {}",
        view::counts(totals)
    ))
}

/// Refusals are not here: each follow's output carries them, so they count in the totals.
fn planned_messages(planned: &[Planned<'_>]) -> Vec<Message> {
    let mut messages = Vec::new();
    for planned in planned {
        match planned {
            Planned::Missing(follow) => {
                messages.push(Message::nothing(&format!(
                    "skipped {}: no such file or folder",
                    follow.path.display()
                )));
            }
            Planned::Failed(follow, error) => {
                messages.push(Message::warning(&format!(
                    "follow {}: {error}",
                    follow.path.display()
                )));
            }
            Planned::Ready(follow, plan) => {
                if plan.claims.is_empty() {
                    messages.push(Message::nothing(&match plan.kind {
                        Some(kind) => format!(
                            "nothing to keep: {} claims no file under {}",
                            kind.name(),
                            follow.path.display()
                        ),
                        None => format!(
                            "nothing to keep: no kind claims a file under {}",
                            follow.path.display()
                        ),
                    }));
                }
            }
        }
    }
    messages
}

pub fn outcome(
    outputs: &[bilbo_entries::remember::Output],
    diagnostics: Vec<Message>,
    failed: bool,
) -> Outcome {
    let totals = view::Totals::of(outputs);
    let refused = totals.tally.refused > 0;
    let human = totals.clone();
    let run = view::Run {
        by_hand: false,
        trouble: view::troubled(&diagnostics, failed),
    };
    Outcome::new(view::plain_totals(&totals))
        .with_human(move |out| view::human_totals(&human, &run, out))
        .with_diagnostics(diagnostics)
        .with_exit(if failed || refused {
            Exit::Refused
        } else {
            Exit::Success
        })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bilbo_entries::files::{Memory, Node};
    use bilbo_entries::follows::{Follow, plan};

    use super::{again_line, planned_messages};
    use crate::console::theme::Mark;

    #[test]
    fn a_pass_at_the_close_that_failed_keeps_what_it_refused_for_a_person() {
        use bilbo_entries::remember::{Item, Outcome, Output};
        use bilbo_store::entries::StoreError;

        use crate::console::closing::Closing;
        use crate::console::view::View;
        let refused = Output {
            target: PathBuf::from("/notes"),
            kind: Some("markdown".to_owned()),
            claimed: 1,
            items: vec![Item {
                path: PathBuf::from("/notes/big.md"),
                outcome: Outcome::Refused("it is too large to keep".to_owned()),
                moved: None,
                carried: None,
                withdrew: None,
                forgotten: None,
                held_by: None,
                tagged: false,
                recorded: false,
            }],
            records: 0,
            raw_bytes: 0,
            stored_bytes: 0,
            tagged: 0,
        };
        let mut closing = Closing::default();
        super::again_failed(
            &bilbo_entries::remember::Error::Store(StoreError::Missing("the store".to_owned())),
            std::slice::from_ref(&refused),
            &mut closing,
        );
        assert!(closing.failed);
        let person: Vec<String> = closing
            .person
            .iter()
            .flat_map(|message| message.lines(&View::HUMAN))
            .collect();
        assert_eq!(person.len(), 1, "{person:?}");
        assert!(person[0].contains("big.md"), "{person:?}");
        let piped: Vec<String> = closing
            .messages
            .iter()
            .flat_map(crate::console::message::Message::plain_lines)
            .collect();
        assert_eq!(piped.len(), 1, "{piped:?}");
        assert!(!piped[0].contains("big.md"));
    }

    #[test]
    fn the_line_of_a_pass_run_again_keeps_the_plain_counts() {
        let mut totals = crate::remember::view::Totals::default();
        totals.tally.unchanged = 1240;
        assert_eq!(
            again_line(&totals).text,
            "ran the follows again for another bilbo: new 0, appended 0, new generation 0, unchanged 1240, refused 0"
        );
    }

    #[test]
    fn a_follow_that_does_not_run_says_why_in_one_line() {
        let files = Memory::new()
            .file("/notes/a.md", "a\n")
            .folder("/empty")
            .unreadable("/locked", Node::Folder);
        let follow = |path: &str, kind: Option<&str>| Follow {
            path: PathBuf::from(path),
            kind: kind.map(str::to_owned),
        };
        let kinds = crate::listed();
        let planned = plan(
            &[
                follow("/gone", Some("session")),
                follow("/notes", Some("pdf")),
                follow("/empty", Some("session")),
                follow("/locked", Some("markdown")),
                follow("/notes", None),
            ],
            &kinds,
            &files,
        );
        let lines: Vec<(Mark, String)> = planned_messages(&planned)
            .into_iter()
            .map(|message| (message.mark, message.text))
            .collect();
        assert_eq!(
            lines,
            [
                (
                    Mark::Nothing,
                    "skipped /gone: no such file or folder".to_owned()
                ),
                (
                    Mark::Warning,
                    "follow /notes: unknown kind 'pdf'; kinds: markdown, session".to_owned()
                ),
                (
                    Mark::Nothing,
                    "nothing to keep: session claims no file under /empty".to_owned()
                ),
                (
                    Mark::Nothing,
                    "nothing to keep: markdown claims no file under /locked".to_owned()
                ),
            ]
        );
    }
}
