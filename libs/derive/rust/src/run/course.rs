use std::collections::BTreeSet;
use std::time::SystemTime;

use crate::tries::Extent;
use bilbo_llm::model::{Cause, Prompt, Usage, What, Whose};
use bilbo_store::id::Id;
use bilbo_store::labels::Tag;
use bilbo_store::opaque;

use super::machine::Machine;
use super::{Ended, Event};
use crate::answer;
use crate::check::check;
use crate::lanes::Which;
use crate::log::{self, Call, Summarised, SummaryVerdict, TagVerdict, Tagged, Verdict};
use crate::plan::{Due, Error, Planned};
use crate::record::{self, Run, next_same};
use crate::spool::{self, Block, bare};
use crate::summary::{self, block::Form};
use crate::tags;
use crate::view::{self, Paragraph};

pub(super) enum Step {
    Worked(Vec<Paragraph>, Run),
    EndEntry,
    Stop(Ended),
}

pub(super) enum Attempted {
    Answer {
        text: String,
        usage: Usage,
        model: Option<String>,
        taken: (Option<u32>, u64),
    },
    Cut {
        usage: Usage,
        taken: (Option<u32>, u64),
    },
    Failed {
        cause: Cause,
        usage: Usage,
        taken: (Option<u32>, u64),
    },
    Refused {
        category: Option<String>,
        usage: Usage,
        taken: (Option<u32>, u64),
    },
    GaveUp(Cause, Ended),
}

pub(super) struct Made {
    pub(super) answered: Option<String>,
    pub(super) usage: Usage,
    pub(super) kept: u64,
    pub(super) range: u64,
    pub(super) names: u64,
    pub(super) passed: bool,
}

pub(super) struct Line {
    pub(super) verdict: Verdict,
    pub(super) attempt: Option<u32>,
    pub(super) answered: Option<String>,
    pub(super) usage: Usage,
    pub(super) tallies: Option<(u64, u64, u64, u64)>,
    pub(super) cause: Option<Cause>,
    pub(super) reason: Option<String>,
    pub(super) millis: u64,
}

#[derive(Clone, Copy)]
pub(super) enum Slot {
    Window(Extent),
    Asking(Id, u64),
    Summary(Id, u64),
}

pub(super) fn size_of_window(planned: &Planned) -> u64 {
    u64::try_from(planned.window.sent).unwrap_or(u64::MAX)
}

pub(super) fn seconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn reason(cause: &Cause) -> String {
    let mut text = cause.what.word().to_owned();
    if let Some(status) = cause.status {
        text.push_str(&format!(" {status}"));
    }
    for part in [&cause.kind, &cause.code].into_iter().flatten() {
        text.push(' ');
        text.push_str(part);
    }
    text
}

pub(super) fn idle() -> Line {
    Line {
        verdict: Verdict::Passed,
        attempt: None,
        answered: None,
        usage: Usage::default(),
        tallies: None,
        cause: None,
        reason: None,
        millis: 0,
    }
}

#[derive(Clone, Copy)]
pub(super) enum Stage {
    Windows,
    Tags,
    Summary,
}

pub(super) struct Course<'a> {
    pub(super) entry: &'a Due,
    pub(super) at: usize,
    pub(super) previous: Option<Run>,
    pub(super) mine: Vec<Paragraph>,
    pub(super) digest: Option<u64>,
    pub(super) kept: bool,
    pub(super) folding: bool,
    pub(super) stage: Stage,
    pub(super) counted: bool,
    pub(super) number: usize,
    pub(super) plans: usize,
    pub(super) owed: usize,
}

impl<'a> Course<'a> {
    pub(super) fn of(
        entry: &'a Due,
        number: usize,
        (tags_on, summary_on): (bool, bool),
    ) -> Course<'a> {
        let tagging = tags_on && entry.tags.is_some();
        let summarising = summary_on && entry.summary.is_some();
        Course {
            entry,
            at: 0,
            previous: entry.last.clone(),
            mine: Vec::new(),
            digest: entry
                .tags
                .as_ref()
                .and_then(|planned| planned.notes)
                .or_else(|| entry.summary.as_ref().and_then(|planned| planned.notes)),
            kept: false,
            folding: tagging || summarising,
            stage: Stage::Windows,
            counted: false,
            number,
            plans: 0,
            owed: 0,
        }
    }

    pub(super) fn follow(&mut self, step: Step) -> bool {
        match (self.stage, step) {
            (Stage::Windows, Step::Worked(paragraphs, run)) => {
                self.mine.extend(paragraphs);
                self.previous = Some(run);
                self.at += 1;
                true
            }
            (Stage::Windows, _) => false,
            (Stage::Tags, _) => {
                self.stage = Stage::Summary;
                true
            }
            (Stage::Summary, _) => false,
        }
    }
}

pub(super) struct Asked {
    pub(super) which: Which,
    pub(super) prompt: Prompt,
    pub(super) of: Of,
}

pub(super) enum Of {
    Window {
        grounds: String,
        sent: u64,
    },
    Tags {
        block: tags::block::Block,
        names: BTreeSet<Tag>,
        list: BTreeSet<Tag>,
        most: usize,
        asking: u64,
        sent: u64,
        asked: String,
    },
    Summary {
        block: summary::block::Block,
        body: String,
        asking: u64,
        sent: u64,
        model: String,
    },
}

pub(super) enum Next {
    Ask(Box<Asked>),
    Over,
}

impl Machine<'_> {
    pub(super) fn advance(&mut self, course: &mut Course<'_>) -> Result<Next, Error> {
        loop {
            match course.stage {
                Stage::Windows => match self.windows(course)? {
                    Some(asked) => return Ok(Next::Ask(Box::new(asked))),
                    None => course.stage = Stage::Tags,
                },
                Stage::Tags => match self.tagging(course)? {
                    Some(asked) => return Ok(Next::Ask(Box::new(asked))),
                    None => course.stage = Stage::Summary,
                },
                Stage::Summary => {
                    return Ok(match self.summarising(course)? {
                        Some(asked) => Next::Ask(Box::new(asked)),
                        None => Next::Over,
                    });
                }
            }
        }
    }

    fn windows(&mut self, course: &mut Course<'_>) -> Result<Option<Asked>, Error> {
        let entry = course.entry;
        while let Some(planned) = entry.windows.get(course.at) {
            if !planned.pass {
                let section = self.context.section;
                let shown: Vec<Paragraph> =
                    entry.stored.iter().chain(&course.mine).cloned().collect();
                let earlier = view::earlier(&shown, section.earlier.value, self.context.counter);
                let prompt = Prompt {
                    instruction: entry.writing().text.clone(),
                    material: view::material(
                        earlier,
                        entry.preface.as_deref(),
                        &planned.window.text,
                    ),
                };
                let grounds =
                    view::grounds(earlier, entry.preface.as_deref(), &planned.window.text);
                let sent = size_of_window(planned);
                return Ok(Some(Asked {
                    which: Which::Writer,
                    prompt,
                    of: Of::Window { grounds, sent },
                }));
            }
            let run = self.record(
                entry,
                planned,
                course.previous.as_ref(),
                Made {
                    answered: None,
                    usage: Usage::default(),
                    kept: 0,
                    range: 0,
                    names: 0,
                    passed: true,
                },
                0,
            );
            self.spool_records(course, &[], &run)?;
            self.tries.forget(&planned.extent)?;
            self.counts.passed += 1;
            self.events.push(Event::Passed {
                extent: planned.extent,
            });
            self.log(entry, planned, idle(), 0);
            course.previous = Some(run);
            course.at += 1;
        }
        Ok(None)
    }

    fn tagging(&mut self, course: &mut Course<'_>) -> Result<Option<Asked>, Error> {
        let context = self.context;
        let entry = course.entry;
        let (Some(rules), Some(planned)) = (&context.tags, &entry.tags) else {
            return Ok(None);
        };
        if entry.stored.is_empty() && course.mine.is_empty() {
            return Ok(None);
        }
        let notes: Vec<Paragraph> = entry.stored.iter().chain(&course.mine).cloned().collect();
        let Some(digest) = course.digest else {
            return Ok(None);
        };
        let list = &rules.section.pick.value;
        let id = entry.parent.id;
        let known = tags::Known {
            id,
            generation: entry.parent.generation,
            records: entry.parent.records,
            notes: &notes,
            digest,
            answered: planned.answered.as_ref(),
            passed: planned.passed,
            added: planned.added || course.kept,
        };
        let made = tags::asking_of(
            &known,
            rules,
            context.provider,
            context.redo,
            context.counter,
        );
        let asking = made.seen.asking;
        let about = made.about;
        let charges = self.asked.charges(id, asking)?;
        if made.state != tags::plan::State::Due {
            return Ok(None);
        }
        let sent = u64::try_from(context.counter.count(&made.material)).unwrap_or(u64::MAX);
        let block = tags::block::Block {
            entry: id,
            about,
            picks: Vec::new(),
            takes_back: false,
            names: BTreeSet::new(),
            instruction: rules.id.to_owned(),
            provider: context.provider.to_owned(),
            model: rules.model.to_owned(),
            asking,
            passed: false,
        };
        if usize::from(charges) >= context.section.tries.value {
            self.spool.keep(&tags::block::write(&tags::block::Block {
                passed: true,
                ..block
            }))?;
            self.events.push(Event::TagsPassed { entry: id, charges });
            self.tags_log(entry, "", sent, TagVerdict::Passed, idle(), None);
            return Ok(None);
        }
        let which = if self.lanes.tagger() {
            Which::Tagger
        } else {
            Which::Writer
        };
        let names = tags::plan::names(&made.seen, list);
        let prompt = Prompt {
            instruction: rules.instruction.to_owned(),
            material: made.material,
        };
        Ok(Some(Asked {
            which,
            prompt,
            of: Of::Tags {
                block,
                names,
                list: list.clone(),
                most: rules.section.most.value,
                asking,
                sent,
                asked: String::new(),
            },
        }))
    }

    fn summarising(&mut self, course: &mut Course<'_>) -> Result<Option<Asked>, Error> {
        let context = self.context;
        let entry = course.entry;
        let (Some(rules), Some(planned)) = (&context.summary, &entry.summary) else {
            return Ok(None);
        };
        let about = summary::asked::About {
            generation: entry.parent.generation,
            records: entry.parent.records,
            content: planned.head.mark.hash,
            notes: planned.notes,
        };
        if planned.retire {
            self.retire(entry, rules, &about)?;
            return Ok(None);
        }
        if let (Some((number, charges)), Some(made)) = (planned.asking, &planned.made) {
            if self.unasked {
                return Ok(None);
            }
            let sent = u64::try_from(planned.sent).unwrap_or(u64::MAX);
            let aim = (number, charges, sent);
            return self.summary_call(entry, rules, about, made, aim);
        }
        let notes: Vec<Paragraph> = entry.stored.iter().chain(&course.mine).cloned().collect();
        let about = summary::asked::About {
            notes: course.digest.filter(|_| !notes.is_empty()),
            ..about
        };
        let known = summary::plan::Known {
            id: entry.parent.id,
            about,
            of: summary::view::Of::Notes(&notes),
            record: planned.record.as_ref(),
            covered: true,
        };
        let force = summary::plan::Force {
            provider: context.provider,
            model: self.lanes.id(Which::Writer),
            redo: context.redo,
            head: context.section.passage_head.value,
            counter: context.counter,
        };
        match summary::plan::decide(&known, rules, &force, &*self.summarised)? {
            summary::plan::Decided::Written | summary::plan::Decided::PassedOver => Ok(None),
            summary::plan::Decided::NoNote { retire }
            | summary::plan::Decided::Short { retire } => {
                if retire {
                    self.retire(entry, rules, &about)?;
                }
                Ok(None)
            }
            summary::plan::Decided::Due(_) if self.unasked => Ok(None),
            summary::plan::Decided::Due(asking) => {
                let sent = u64::try_from(asking.sent).unwrap_or(u64::MAX);
                let aim = (asking.number, asking.charges, sent);
                self.summary_call(entry, rules, about, &asking.made, aim)
            }
        }
    }

    fn summary_call(
        &mut self,
        entry: &Due,
        rules: &summary::Rules<'_>,
        about: summary::asked::About,
        made: &summary::view::Sent,
        (asking, charges, sent): (u64, u8, u64),
    ) -> Result<Option<Asked>, Error> {
        let context = self.context;
        let id = entry.parent.id;
        let model = self.lanes.id(Which::Writer).to_owned();
        let block = summary::block::Block {
            entry: id,
            about,
            asking,
            form: Form::Answer,
            instruction: rules.id.to_owned(),
            provider: context.provider.to_owned(),
            model: model.clone(),
            answered: None,
            made: 0,
            sent,
            tokens_in: None,
            tokens_out: None,
            text: String::new(),
        };
        if usize::from(charges) >= context.section.tries.value {
            let pass = summary::block::Block {
                form: Form::Pass,
                made: seconds(self.clock.now()),
                ..block
            };
            self.summary_spool.keep(&summary::block::write(&pass))?;
            self.events
                .push(Event::SummaryPassed { entry: id, charges });
            self.summary_log(entry, "", None, SummaryVerdict::Passed, idle(), None);
            return Ok(None);
        }
        let prompt = Prompt {
            instruction: rules.instruction.to_owned(),
            material: made.material.clone(),
        };
        Ok(Some(Asked {
            which: Which::Writer,
            prompt,
            of: Of::Summary {
                block,
                body: made.body().to_owned(),
                asking,
                sent,
                model,
            },
        }))
    }

    pub(super) fn line_of(&mut self, course: &Course<'_>, asked: &Asked, line: Line) {
        let entry = course.entry;
        match &asked.of {
            Of::Window { sent, .. } => {
                let planned = &entry.windows[course.at];
                self.log(entry, planned, line, *sent);
            }
            Of::Tags {
                sent, asked: model, ..
            } => {
                let verdict = if line.verdict == Verdict::Busy {
                    TagVerdict::Busy
                } else {
                    TagVerdict::Stopped
                };
                self.tags_log(entry, model, *sent, verdict, line, None);
            }
            Of::Summary { sent, model, .. } => {
                let verdict = if line.verdict == Verdict::Busy {
                    SummaryVerdict::Busy
                } else {
                    SummaryVerdict::Stopped
                };
                self.summary_log(entry, model, Some(*sent), verdict, line, None);
            }
        }
    }

    pub(super) fn take(
        &mut self,
        course: &mut Course<'_>,
        asked: Asked,
        attempted: Attempted,
    ) -> Result<Step, Error> {
        let which = asked.which;
        match asked.of {
            Of::Window { grounds, sent } => self.taken_window(course, &grounds, sent, attempted),
            Of::Tags {
                block,
                names,
                list,
                most,
                asking,
                sent,
                asked,
            } => self.taken_tags(
                course,
                (
                    which,
                    &asked,
                    sent,
                    Slot::Asking(course.entry.parent.id, asking),
                ),
                (block, names, &list, most),
                attempted,
            ),
            Of::Summary {
                block,
                body,
                asking,
                sent,
                model,
            } => self.taken_summary(
                course,
                (&model, sent, Slot::Summary(course.entry.parent.id, asking)),
                (block, &body),
                attempted,
            ),
        }
    }

    fn taken_window(
        &mut self,
        course: &mut Course<'_>,
        grounds: &str,
        sent: u64,
        attempted: Attempted,
    ) -> Result<Step, Error> {
        let entry = course.entry;
        let planned = &entry.windows[course.at];
        match attempted {
            Attempted::GaveUp(cause, ended) => self.not_asked_again(planned, &cause, ended),
            Attempted::Answer {
                text,
                usage,
                model,
                taken,
            } => {
                self.add(usage);
                self.answer(course, grounds, (text, usage, model), taken)
            }
            Attempted::Cut { usage, taken } => {
                self.failure(entry, planned, Cause::new(What::Cut), usage, taken)
            }
            Attempted::Failed {
                cause,
                usage,
                taken,
            } => self.failure(entry, planned, cause, usage, taken),
            Attempted::Refused {
                category,
                usage,
                taken: (attempt, millis),
            } => {
                self.add(usage);
                self.counts.refused += 1;
                self.tries.charge(&planned.extent)?;
                self.answered(Which::Writer)?;
                self.events.push(Event::Refused {
                    extent: planned.extent,
                    category: category.clone(),
                });
                self.log(
                    entry,
                    planned,
                    Line {
                        verdict: Verdict::Refused,
                        attempt,
                        answered: None,
                        usage,
                        tallies: None,
                        cause: None,
                        reason: Some(category.unwrap_or_else(|| "unknown".to_owned())),
                        millis,
                    },
                    sent,
                );
                Ok(Step::EndEntry)
            }
        }
    }

    fn taken_tags(
        &mut self,
        course: &Course<'_>,
        (which, asked, sent, slot): (Which, &str, u64, Slot),
        (block, names, list, most): (tags::block::Block, BTreeSet<Tag>, &BTreeSet<Tag>, usize),
        attempted: Attempted,
    ) -> Result<Step, Error> {
        let entry = course.entry;
        let id = entry.parent.id;
        let redo = self.context.redo;
        let step = match attempted {
            Attempted::GaveUp(cause, ended) => {
                if cause.what.whose() == Whose::Provider {
                    Step::Stop(ended)
                } else {
                    self.counts.failed += 1;
                    self.events.push(Event::TagsFailed {
                        entry: id,
                        cause: cause.clone(),
                    });
                    self.fails(slot, which, &cause)?
                }
            }
            Attempted::Cut { usage, taken } => self.tags_failure(
                entry,
                (which, asked, sent, slot),
                &Cause::new(What::Cut),
                usage,
                taken,
            )?,
            Attempted::Failed {
                cause,
                usage,
                taken,
            } => self.tags_failure(entry, (which, asked, sent, slot), &cause, usage, taken)?,
            Attempted::Refused {
                category,
                usage,
                taken: (attempt, millis),
            } => {
                self.add(usage);
                self.counts.refused += 1;
                self.charge(slot)?;
                self.answered(which)?;
                self.events.push(Event::TagsRefused {
                    entry: id,
                    category: category.clone(),
                });
                let line = Line {
                    reason: Some(category.unwrap_or_else(|| "unknown".to_owned())),
                    attempt,
                    usage,
                    millis,
                    ..idle()
                };
                self.tags_log(entry, asked, sent, TagVerdict::Refused, line, None);
                Step::EndEntry
            }
            Attempted::Answer {
                text,
                usage,
                model,
                taken: (attempt, millis),
            } => {
                self.add(usage);
                let line = Line {
                    attempt,
                    answered: model,
                    usage,
                    millis,
                    ..idle()
                };
                let (picks, dropped, verdict) = match tags::answer::read(&text, list, most) {
                    tags::answer::Read::NoTag(why) => {
                        self.counts.failed += 1;
                        self.events.push(Event::NoTag { entry: id, why });
                        self.charge(slot)?;
                        self.answered(which)?;
                        let line = Line {
                            reason: Some(format!("no-tag {}", why.word())),
                            ..line
                        };
                        self.tags_log(entry, asked, sent, TagVerdict::Failed, line, None);
                        return Ok(Step::EndEntry);
                    }
                    tags::answer::Read::Picks { picks, dropped } => {
                        (picks, dropped, TagVerdict::Tagged)
                    }
                    tags::answer::Read::NoneFits { dropped } => {
                        (Vec::new(), dropped, TagVerdict::None)
                    }
                };
                let counts = (u64::try_from(picks.len()).unwrap_or(u64::MAX), dropped);
                self.spool.keep(&tags::block::write(&tags::block::Block {
                    picks,
                    takes_back: redo,
                    names,
                    ..block
                }))?;
                self.answered(which)?;
                self.tags_log(entry, asked, sent, verdict, line, Some(counts));
                Step::EndEntry
            }
        };
        Ok(step)
    }

    fn taken_summary(
        &mut self,
        course: &Course<'_>,
        (model, sent, slot): (&str, u64, Slot),
        (block, body): (summary::block::Block, &str),
        attempted: Attempted,
    ) -> Result<Step, Error> {
        let entry = course.entry;
        let id = entry.parent.id;
        let which = Which::Writer;
        let step = match attempted {
            Attempted::GaveUp(cause, ended) => {
                if cause.what.whose() == Whose::Provider {
                    Step::Stop(ended)
                } else {
                    self.counts.failed += 1;
                    self.events.push(Event::SummaryFailed {
                        entry: id,
                        cause: cause.clone(),
                    });
                    self.fails(slot, which, &cause)?
                }
            }
            Attempted::Cut { usage, taken } => self.summary_failure(
                entry,
                (model, sent, slot),
                &Cause::new(What::Cut),
                usage,
                taken,
            )?,
            Attempted::Failed {
                cause,
                usage,
                taken,
            } => self.summary_failure(entry, (model, sent, slot), &cause, usage, taken)?,
            Attempted::Refused {
                category,
                usage,
                taken: (attempt, millis),
            } => {
                self.add(usage);
                self.counts.refused += 1;
                self.charge(slot)?;
                self.answered(which)?;
                self.events.push(Event::SummaryRefused {
                    entry: id,
                    category: category.clone(),
                });
                let line = Line {
                    reason: Some(category.unwrap_or_else(|| "unknown".to_owned())),
                    attempt,
                    usage,
                    millis,
                    ..idle()
                };
                self.summary_log(
                    entry,
                    model,
                    Some(sent),
                    SummaryVerdict::Refused,
                    line,
                    None,
                );
                Step::EndEntry
            }
            Attempted::Answer {
                text,
                usage,
                model: answered,
                taken: (attempt, millis),
            } => {
                self.add(usage);
                let line = Line {
                    attempt,
                    answered: answered.clone(),
                    usage,
                    millis,
                    ..idle()
                };
                match summary::answer::read(&text, body, self.context.section.names.value) {
                    summary::answer::Read::None(why) => {
                        self.counts.failed += 1;
                        self.events.push(Event::NoSummary { entry: id, why });
                        self.charge(slot)?;
                        self.answered(which)?;
                        let line = Line {
                            reason: Some(format!("no-summary {}", why.word())),
                            ..line
                        };
                        self.summary_log(
                            entry,
                            model,
                            Some(sent),
                            SummaryVerdict::Failed,
                            line,
                            None,
                        );
                        return Ok(Step::EndEntry);
                    }
                    summary::answer::Read::Kept(kept) => {
                        let characters = u64::try_from(kept.chars().count()).unwrap_or(u64::MAX);
                        let kept_block = summary::block::Block {
                            answered,
                            made: seconds(self.clock.now()),
                            tokens_in: usage.read,
                            tokens_out: usage.written,
                            text: kept,
                            ..block
                        };
                        self.summary_spool
                            .keep(&summary::block::write(&kept_block))?;
                        self.answered(which)?;
                        self.summary_log(
                            entry,
                            model,
                            Some(sent),
                            SummaryVerdict::Written,
                            line,
                            Some(characters),
                        );
                        Step::EndEntry
                    }
                }
            }
        };
        Ok(step)
    }

    fn answer(
        &mut self,
        course: &mut Course<'_>,
        grounds: &str,
        (text, usage, model): (String, Usage, Option<String>),
        (attempt, millis): (Option<u32>, u64),
    ) -> Result<Step, Error> {
        let entry = course.entry;
        let planned = &entry.windows[course.at];
        let section = self.context.section;
        let parsed = answer::blocks(&text);
        let sent = size_of_window(planned);
        let (verdict, checked) = if text.trim().is_empty() {
            (Verdict::Empty, None)
        } else {
            let checked = check(
                &parsed.blocks,
                &planned.window,
                &entry.passages,
                grounds,
                section.names.value,
                entry.parent.id,
                entry.parent.generation,
            );
            self.counts.dropped += checked.range + checked.names;
            if checked.kept.is_empty() {
                self.counts.failed += 1;
                self.events.push(Event::NoNote {
                    extent: planned.extent,
                });
                self.log(
                    entry,
                    planned,
                    Line {
                        verdict: Verdict::Failed,
                        attempt,
                        answered: model,
                        usage,
                        tallies: Some((
                            checked.range + checked.names,
                            0,
                            checked.range,
                            checked.names,
                        )),
                        cause: None,
                        reason: Some("no-note".to_owned()),
                        millis,
                    },
                    sent,
                );
                return self.ends_charged(Slot::Window(planned.extent), Which::Writer);
            }
            (Verdict::Run, Some(checked))
        };
        let (paragraphs, kept, range, names) = checked.map_or((Vec::new(), 0, 0, 0), |checked| {
            let kept = u64::try_from(checked.kept.len()).unwrap_or(u64::MAX);
            (checked.kept, kept, checked.range, checked.names)
        });
        self.counts.notes += kept;
        let run = self.record(
            entry,
            planned,
            course.previous.as_ref(),
            Made {
                answered: model.clone(),
                usage,
                kept,
                range,
                names,
                passed: false,
            },
            sent,
        );
        let paragraphs = self.spool_records(course, &paragraphs, &run)?;
        self.tries.forget(&planned.extent)?;
        self.answered(Which::Writer)?;
        self.log(
            entry,
            planned,
            Line {
                verdict,
                attempt,
                answered: model,
                usage,
                tallies: Some((run.written, kept, range, names)),
                cause: None,
                reason: None,
                millis,
            },
            sent,
        );
        Ok(Step::Worked(paragraphs, run))
    }

    pub(super) fn record(
        &self,
        entry: &Due,
        planned: &Planned,
        previous: Option<&Run>,
        made: Made,
        sent: u64,
    ) -> Run {
        let model = if made.passed {
            String::new()
        } else {
            self.lanes.id(Which::Writer).to_owned()
        };
        let provider = self.context.provider.to_owned();
        let instruction = entry.writing();
        Run {
            kind: entry.parent.kind.clone(),
            instruction: instruction.id.clone(),
            same: next_same(previous, &instruction.id, &provider, &model),
            provider,
            model,
            answered: made.answered,
            made: seconds(self.clock.now()),
            entry: entry.parent.id,
            generation: entry.parent.generation,
            first: planned.window.first,
            last: planned.window.last,
            total: entry.parent.records,
            sent,
            tokens_in: made.usage.read,
            tokens_out: made.usage.written,
            written: made.kept + made.range + made.names,
            kept: made.kept,
            range: made.range,
            names: made.names,
            passes: previous.map_or(0, |run| run.passes) + u64::from(made.passed),
            passed: made.passed,
        }
    }

    fn spool_records(
        &mut self,
        course: &mut Course<'_>,
        paragraphs: &[Paragraph],
        run: &Run,
    ) -> Result<Vec<Paragraph>, Error> {
        let entry = course.entry;
        let mut records: Vec<Vec<u8>> = paragraphs
            .iter()
            .map(|paragraph| (self.context.format.write)(paragraph))
            .collect();
        records.push(record::write(run).into_bytes());
        let records: Vec<Vec<u8>> = records
            .iter()
            .map(|record| opaque::filter(record).into_owned())
            .collect();
        let mut stored = Vec::new();
        for record in &records {
            if let Some(paragraph) = (self.context.format.read)(bare(record)) {
                if course.folding {
                    course.digest = Some(tags::asked::digest(course.digest, bare(record)));
                    course.kept = true;
                }
                stored.push(paragraph);
            }
        }
        let block = Block {
            parent: entry.parent.id,
            generation: entry.parent.generation,
            generation_before: entry.held.map(|(generation, _)| generation),
            records_before: entry.held.map_or(0, |(_, records)| records),
            opens: entry.opens,
            records,
        };
        self.spool.keep(&spool::write(&block))?;
        Ok(stored)
    }

    pub(super) fn log(&mut self, entry: &Due, planned: &Planned, line: Line, sent: u64) {
        let (written, kept, range, names) = match line.tallies {
            Some((written, kept, range, names)) => {
                (Some(written), Some(kept), Some(range), Some(names))
            }
            None => (None, None, None, None),
        };
        let text = log::line(&Call {
            at: seconds(self.clock.now()),
            verdict: line.verdict,
            kind: entry.parent.kind.clone(),
            parent: entry.parent.id,
            first: planned.window.first,
            last: planned.window.last,
            provider: self.context.provider.to_owned(),
            asked: if line.verdict == Verdict::Passed {
                String::new()
            } else {
                self.lanes.id(Which::Writer).to_owned()
            },
            answered: line.answered,
            attempt: line.attempt,
            sent,
            tokens_in: line.usage.read,
            tokens_out: line.usage.written,
            written,
            kept,
            range,
            names,
            millis: line.millis,
            reason: line.reason.or_else(|| line.cause.as_ref().map(reason)),
            request: line.cause.and_then(|cause| cause.request),
        });
        self.log.append(&text);
    }

    pub(super) fn tags_log(
        &mut self,
        entry: &Due,
        asked: &str,
        sent: u64,
        verdict: TagVerdict,
        line: Line,
        counts: Option<(u64, u64)>,
    ) {
        let text = log::tags_line(&Tagged {
            at: seconds(self.clock.now()),
            verdict,
            kind: entry.parent.kind.clone(),
            entry: entry.parent.id,
            provider: self.context.provider.to_owned(),
            asked: asked.to_owned(),
            answered: line.answered,
            attempt: line.attempt,
            sent: (verdict != TagVerdict::Passed).then_some(sent),
            tokens_in: line.usage.read,
            tokens_out: line.usage.written,
            picks: counts.map(|(picks, _)| picks),
            dropped: counts.map(|(_, dropped)| dropped),
            millis: line.millis,
            reason: line.reason.or_else(|| line.cause.as_ref().map(reason)),
            request: line.cause.and_then(|cause| cause.request),
        });
        self.log.append(&text);
    }

    pub(super) fn summary_log(
        &mut self,
        entry: &Due,
        asked: &str,
        sent: Option<u64>,
        verdict: SummaryVerdict,
        line: Line,
        characters: Option<u64>,
    ) {
        let text = log::summary_line(&Summarised {
            at: seconds(self.clock.now()),
            verdict,
            kind: entry.parent.kind.clone(),
            entry: entry.parent.id,
            provider: self.context.provider.to_owned(),
            asked: asked.to_owned(),
            answered: line.answered,
            attempt: line.attempt,
            sent,
            tokens_in: line.usage.read,
            tokens_out: line.usage.written,
            characters,
            millis: line.millis,
            reason: line.reason.or_else(|| line.cause.as_ref().map(reason)),
            request: line.cause.and_then(|cause| cause.request),
        });
        self.log.append(&text);
    }

    fn retire(
        &mut self,
        entry: &Due,
        rules: &summary::Rules<'_>,
        about: &summary::asked::About,
    ) -> Result<(), Error> {
        let block = summary::block::Block {
            entry: entry.parent.id,
            about: summary::asked::About {
                notes: None,
                ..*about
            },
            asking: 0,
            form: Form::Retirement,
            instruction: rules.id.to_owned(),
            provider: self.context.provider.to_owned(),
            model: self.lanes.id(Which::Writer).to_owned(),
            answered: None,
            made: seconds(self.clock.now()),
            sent: 0,
            tokens_in: None,
            tokens_out: None,
            text: String::new(),
        };
        self.summary_spool.keep(&summary::block::write(&block))?;
        let idle = Line {
            verdict: Verdict::Passed,
            attempt: None,
            answered: None,
            usage: Usage::default(),
            tallies: None,
            cause: None,
            reason: None,
            millis: 0,
        };
        self.summary_log(entry, "", None, SummaryVerdict::Retired, idle, None);
        Ok(())
    }

    fn not_asked_again(
        &mut self,
        planned: &Planned,
        cause: &Cause,
        ended: Ended,
    ) -> Result<Step, Error> {
        if cause.what.whose() == Whose::Provider {
            return Ok(Step::Stop(ended));
        }
        self.counts.failed += 1;
        self.events.push(Event::Failed {
            extent: planned.extent,
            cause: cause.clone(),
        });
        self.fails(Slot::Window(planned.extent), Which::Writer, cause)
    }

    fn failure(
        &mut self,
        entry: &Due,
        planned: &Planned,
        cause: Cause,
        usage: Usage,
        (attempt, millis): (Option<u32>, u64),
    ) -> Result<Step, Error> {
        self.add(usage);
        self.counts.failed += 1;
        let failed_cause = cause.clone();
        self.events.push(Event::Failed {
            extent: planned.extent,
            cause: cause.clone(),
        });
        self.log(
            entry,
            planned,
            Line {
                verdict: Verdict::Failed,
                attempt,
                answered: None,
                usage,
                tallies: None,
                cause: Some(cause),
                reason: None,
                millis,
            },
            size_of_window(planned),
        );
        self.fails(Slot::Window(planned.extent), Which::Writer, &failed_cause)
    }

    fn summary_failure(
        &mut self,
        entry: &Due,
        aim: (&str, u64, Slot),
        cause: &Cause,
        usage: Usage,
        (attempt, millis): (Option<u32>, u64),
    ) -> Result<Step, Error> {
        let (asked, sent, slot) = aim;
        self.add(usage);
        self.counts.failed += 1;
        self.events.push(Event::SummaryFailed {
            entry: entry.parent.id,
            cause: cause.clone(),
        });
        let line = Line {
            verdict: Verdict::Failed,
            attempt,
            answered: None,
            usage,
            tallies: None,
            cause: Some(cause.clone()),
            reason: None,
            millis,
        };
        self.summary_log(entry, asked, Some(sent), SummaryVerdict::Failed, line, None);
        self.fails(slot, Which::Writer, cause)
    }

    fn tags_failure(
        &mut self,
        entry: &Due,
        aim: (Which, &str, u64, Slot),
        cause: &Cause,
        usage: Usage,
        (attempt, millis): (Option<u32>, u64),
    ) -> Result<Step, Error> {
        let (which, asked, sent, slot) = aim;
        self.add(usage);
        self.counts.failed += 1;
        self.events.push(Event::TagsFailed {
            entry: entry.parent.id,
            cause: cause.clone(),
        });
        let line = Line {
            verdict: Verdict::Failed,
            attempt,
            answered: None,
            usage,
            tallies: None,
            cause: Some(cause.clone()),
            reason: None,
            millis,
        };
        self.tags_log(entry, asked, sent, TagVerdict::Failed, line, None);
        self.fails(slot, which, cause)
    }
}
