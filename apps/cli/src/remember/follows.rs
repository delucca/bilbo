use bilbo_entries::exclude::Rules;
use bilbo_entries::files::Files;
use bilbo_entries::follows::{self, Follow, Planned};
use bilbo_entries::forget::Labelled;
use bilbo_entries::kind::Kind;
use bilbo_entries::remember::{self, Output};
use bilbo_entries::sweep::{Swept, sweep};
use bilbo_search::index::Index;
use bilbo_store::entries::{Entries, StoreError};
use bilbo_store::labels::Labels;
use bilbo_store::segments::{Closed, Held, Options, Store};

use super::disk::Disk;
use super::excluded;
use super::index::update;
use super::messages::{for_person, left, moves, passed, refusals, stopped, withdrawals};
use super::view;
use crate::console::closing::Closing;
use crate::console::env::Env;
use crate::console::indexing::Indexing;
use crate::console::message::{Message, notice_message, sanitize};
use crate::console::outcome::{Exit, Failure, Outcome};
use crate::console::progress::Progress as Showing;
use crate::console::settings::Settings;
use crate::console::text::count;

/// Said instead of the store's Busy text, which says less.
const BUSY: &str = "another bilbo is writing the store; requested another pass over the follows";

#[derive(Default)]
pub struct Progress {
    /// Entries this invocation kept: a build of no more says nothing.
    pub kept: u64,
    /// An update failed for the whole index: none is tried again.
    pub fatal: bool,
}

/// What a pass over the follows takes, and what a file is judged by when it is kept.
#[derive(Clone, Copy)]
pub struct Round<'a> {
    pub follows: &'a [Follow],
    pub kinds: &'a [Box<dyn Kind>],
    pub rules: &'a Rules,
    pub labelled: &'a Labelled<'a>,
    /// What the rules look at a kept entry's file through.
    pub files: &'a dyn Files,
    /// The config file lists no follow, so `follows` are the default ones.
    pub defaults: bool,
}

#[derive(Default)]
pub struct Kept {
    pub outputs: Vec<Output>,
    pub swept: Swept,
}

impl Kept {
    fn totals(&self) -> view::Totals {
        let mut totals = view::Totals::of(&self.outputs);
        totals.forgot(&self.swept.left);
        totals
    }
}

pub struct Pass<'k> {
    planned: Vec<Planned<'k>>,
    pub messages: Vec<Message>,
    /// A follow could not run: the run exits 1.
    pub failed: bool,
    round: Round<'k>,
}

impl<'k> Pass<'k> {
    #[must_use]
    pub fn plan(round: Round<'k>) -> Pass<'k> {
        Pass::plan_in(round, &Disk)
    }

    #[must_use]
    pub fn plan_in(round: Round<'k>, files: &dyn Files) -> Pass<'k> {
        let planned = follows::plan(round.follows, round.kinds, round.rules, files);
        let mut messages = excluded::unfound(round.rules);
        messages.extend(planned_messages(&planned));
        Pass {
            messages,
            failed: planned
                .iter()
                .any(|planned| matches!(planned, Planned::Failed(..))),
            planned,
            round,
        }
    }

    pub fn claimed(&self) -> u64 {
        self.planned
            .iter()
            .map(|planned| match planned {
                Planned::Ready(_, plan) => plan.claims.len() as u64,
                _ => 0,
            })
            .sum()
    }

    /// Forgets what the rules now name before it keeps anything.
    pub fn keep_into<S: Entries + Labels>(
        &self,
        store: &mut S,
        kept: &mut Kept,
    ) -> Result<(), remember::Error> {
        let round = &self.round;
        kept.swept = sweep(
            round.rules,
            round.kinds,
            &self.planned,
            round.files,
            round.labelled,
            store,
        )?;
        follows::keep_into(&self.planned, round.kinds, &Disk, store, &mut kept.outputs)
    }
}

/// The store is opened even when nothing is claimed, so the timer's pass seals and rebuilds; a
/// bilbo that holds it is asked to rerun instead.
pub fn run(
    env: &mut Env,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
    store: Options,
) -> Result<Outcome, Failure> {
    looking(&indexing.progress, round.follows);
    let pass = Pass::plan(*round);
    keeping(&indexing.progress, &pass);
    let mut diagnostics = pass.messages.clone();
    let layout = settings.layout();
    if let Err(error) = Store::check(&layout) {
        return Ok(Outcome::stopped(diagnostics, &Failure::from(error), ""));
    }
    let options = Options {
        held: Held::Flag,
        ..store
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
    let mut kept = Kept::default();
    if let Err(error) = pass.keep_into(&mut store, &mut kept) {
        return Ok(stopped(
            &kept.outputs,
            diagnostics,
            &Failure::Refused(sanitize(&excluded::stopped_by(&error, round.defaults))),
            false,
        ));
    }
    let closing = finish(
        store,
        round,
        indexing,
        view::Totals::of(&kept.outputs).kept(),
    );
    diagnostics.extend(refusals(&kept.outputs));
    diagnostics.extend(excluded::unread(&kept.swept.unread));
    diagnostics.extend(excluded::excluded(&kept.outputs));
    if !closing.failed {
        diagnostics.extend(excluded::forgot(&kept.swept.left));
        diagnostics.extend(moves(&kept.outputs));
        diagnostics.extend(withdrawals(&kept.outputs));
        diagnostics.extend(passed(&kept.outputs));
        diagnostics.extend(left(&kept.outputs));
    }
    diagnostics.extend(closing.messages);
    Ok(outcome(
        &kept,
        diagnostics,
        pass.failed || closing.failed || closing.refused,
    ))
}

pub fn finish(store: Store, round: &Round<'_>, indexing: &Indexing<'_>, kept: u64) -> Closing {
    let before = indexing.progress.saying();
    let mut index = (indexing.index)(store.cache());
    let updated = update(&store, index.as_mut(), indexing.tries, kept, indexing);
    let progress = Progress {
        kept,
        fatal: updated.fatal,
    };
    let mut closing = close(store, index.as_mut(), round, indexing, progress);
    let mut messages = updated.messages;
    messages.append(&mut closing.messages);
    closing.messages = messages;
    indexing.progress.say_again(before);
    closing.refused |= updated.refused;
    closing
}

/// A pass never retries an entry the invocation tried already, and after an update that failed for the whole index it tries none.
pub fn close(
    mut store: Store,
    index: &mut dyn Index,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
    mut progress: Progress,
) -> Closing {
    let before = indexing.progress.saying();
    let mut closing = Closing::default();
    let mut said = Vec::new();
    loop {
        match store.close() {
            Ok(Closed::Released) => break,
            Ok(Closed::Again(again)) => {
                store = *again;
                looking(&indexing.progress, round.follows);
                let mut pass = Pass::plan(*round);
                keeping(&indexing.progress, &pass);
                closing.messages.append(&mut pass.messages);
                closing.refused |= pass.failed;
                let mut kept = Kept::default();
                match pass.keep_into(&mut store, &mut kept) {
                    Ok(()) => {
                        let totals = kept.totals();
                        let unread = &kept.swept.unread;
                        closing.refused |= totals.tally.refused > 0 || !unread.is_empty();
                        closing.messages.extend(refusals(&kept.outputs));
                        closing.messages.extend(excluded::unread(unread));
                        closing.messages.extend(excluded::excluded(&kept.outputs));
                        let mut lines = excluded::forgot(&kept.swept.left);
                        lines.extend(moves(&kept.outputs));
                        lines.extend(withdrawals(&kept.outputs));
                        lines.extend(passed(&kept.outputs));
                        lines.extend(left(&kept.outputs));
                        said.push((closing.messages.len(), lines));
                        closing.messages.push(again_line(&totals));
                        progress.kept += totals.kept();
                        closing.kept += totals.kept();
                        if !progress.fatal {
                            let mut updated = update(&store, index, 0, progress.kept, indexing);
                            closing.messages.append(&mut updated.messages);
                            closing.refused |= updated.refused;
                            progress.fatal = updated.fatal;
                        }
                    }
                    Err(error) => {
                        again_failed(&error, round.defaults, &kept.outputs, &mut closing);
                    }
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
    indexing.progress.say_again(before);
    closing
}

fn looking_words(follows: usize) -> String {
    format!(
        "looking for files in {}",
        count(follows as u64, "follow", "follows")
    )
}

fn looking(progress: &Showing, follows: &[Follow]) {
    progress.phase(|| looking_words(follows.len()));
}

fn keeping(progress: &Showing, pass: &Pass<'_>) {
    progress.phase(|| format!("keeping {}", count(pass.claimed(), "file", "files")));
}

fn again_failed(
    error: &remember::Error,
    defaults: bool,
    outputs: &[Output],
    closing: &mut Closing,
) {
    closing.messages.extend(for_person(refusals(outputs)));
    closing
        .messages
        .push(Message::error(sanitize(&excluded::stopped_by(
            error, defaults,
        ))));
    // A contradiction stops that pass before it writes: the store is sound, and what the verb itself
    // did stands.
    match error {
        remember::Error::Contradiction { .. } => closing.refused = true,
        _ => closing.failed = true,
    }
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

pub fn outcome(kept: &Kept, diagnostics: Vec<Message>, failed: bool) -> Outcome {
    let totals = kept.totals();
    let refused = totals.tally.refused > 0 || !kept.swept.unread.is_empty();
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
    use bilbo_entries::exclude::Rules;
    use bilbo_entries::sweep::Swept;
    use bilbo_store::entries::StoreError;
    use bilbo_store::id::Id;
    use std::path::PathBuf;

    use bilbo_entries::files::{Memory, Node};
    use bilbo_entries::follows::{Follow, plan};

    use super::{Kept, again_line, outcome, planned_messages};
    use crate::console::theme::Mark;

    #[test]
    fn an_entry_the_sweep_could_not_ask_of_makes_the_pass_exit_1() {
        let unread = vec![(
            Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DE").expect("an id"),
            StoreError::Missing("a segment".to_owned()),
        )];
        let kept = Kept {
            outputs: Vec::new(),
            swept: Swept {
                unread,
                ..Swept::default()
            },
        };
        assert_eq!(outcome(&kept, Vec::new(), false).exit_code(), 1);
        assert_eq!(outcome(&Kept::default(), Vec::new(), false).exit_code(), 0);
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
        let rules = Rules::default();
        let planned = plan(
            &[
                follow("/gone", Some("session")),
                follow("/notes", Some("pdf")),
                follow("/empty", Some("session")),
                follow("/locked", Some("markdown")),
                follow("/notes", None),
            ],
            &kinds,
            &rules,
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
                    "follow /notes: unknown kind 'pdf'; kinds: markdown, session, conversation"
                        .to_owned()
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

    #[test]
    fn a_pass_says_its_follows_by_number() {
        use std::path::PathBuf;

        use bilbo_entries::follows::Follow;

        use crate::console::progress::tests::made;
        for (count, said) in [
            (0, "looking for files in 0 follows"),
            (1, "looking for files in 1 follow"),
            (3, "looking for files in 3 follows"),
        ] {
            let (progress, log, _) = made(false);
            let follows: Vec<Follow> = (0..count)
                .map(|at| Follow {
                    path: PathBuf::from(format!("/home/me/followed-{at}")),
                    kind: None,
                })
                .collect();
            super::looking(&progress, &follows);
            assert_eq!(
                *log.borrow(),
                [format!("spin 100ms after 500ms: {said}")],
                "{count}"
            );
        }
    }
}
