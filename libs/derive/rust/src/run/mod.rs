use std::time::{Duration, SystemTime};

use bilbo_store::id::Id;

use crate::keys::Section;
use crate::lanes::Lanes;
use crate::log::Log;
use crate::plan::{Due, Error};
use crate::spool::Spool;
use crate::summary;
use crate::summary::asked::Asked as SummaryAsked;
use crate::tags::{self, asked::Asked as TagsAsked};
use crate::tries::{Extent, Tries};
use crate::view::{Counter, Format};
use bilbo_llm::model::{Cause, Limits};

mod asks;
mod course;
mod machine;
mod one;
mod replay;

pub use crate::lanes::Which;
pub use asks::{Asks, Paying, paid};
pub use one::One;
pub use replay::{Keeping, Replayed, replay};

use machine::Machine;

pub trait Clock {
    fn now(&self) -> SystemTime;
    fn sleep(&self, wait: Duration);
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub entries: u64,
    pub calls: u64,
    pub notes: u64,
    pub dropped: u64,
    pub refused: u64,
    pub failed: u64,
    pub passed: u64,
    pub tokens_in: u64,
    pub tokens_out: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Done,
    Calls,
    Failures(Which),
    Busy(Cause, u32, Which),
    Wait(Duration, Cause, Which),
    Stopped(Cause, Which),
    Prepare(String, Which),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Refused {
        extent: Extent,
        category: Option<String>,
    },
    Failed {
        extent: Extent,
        cause: Cause,
    },
    NoNote {
        extent: Extent,
    },
    Passed {
        extent: Extent,
    },
    TagsRefused {
        entry: Id,
        category: Option<String>,
    },
    TagsFailed {
        entry: Id,
        cause: Cause,
    },
    NoTag {
        entry: Id,
        why: tags::answer::Why,
    },
    TagsPassed {
        entry: Id,
        charges: u8,
    },
    SummariesNotAsked {
        why: String,
    },
    SummaryRefused {
        entry: Id,
        category: Option<String>,
    },
    SummaryFailed {
        entry: Id,
        cause: Cause,
    },
    NoSummary {
        entry: Id,
        why: summary::answer::Why,
    },
    SummaryPassed {
        entry: Id,
        charges: u8,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub counts: Counts,
    pub ended: Ended,
    pub events: Vec<Event>,
    pub why: [Option<String>; 2],
}

pub struct Sinks<'a> {
    pub lanes: &'a mut dyn Lanes,
    pub asked: &'a mut dyn TagsAsked,
    pub spool: &'a mut dyn Spool,
    pub summary_spool: &'a mut dyn Spool,
    pub summarised: &'a mut dyn SummaryAsked,
    pub tries: &'a mut dyn Tries,
    pub log: &'a mut dyn Log,
    pub clock: &'a dyn Clock,
}

pub struct Context<'a> {
    pub section: &'a Section,
    pub provider: &'a str,
    pub limits: Limits,
    pub format: &'a Format<'a>,
    pub counter: &'a Counter<'a>,
    pub tags: Option<tags::Rules<'a>>,
    pub summary: Option<summary::Rules<'a>>,
    pub redo: bool,
}

impl std::fmt::Debug for Sinks<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sinks").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Context<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("section", &self.section)
            .field("provider", &self.provider)
            .field("limits", &self.limits)
            .field("format", &self.format)
            .field("counter", &self.counter)
            .field("tags", &self.tags.is_some())
            .field("summary", &self.summary.is_some())
            .field("redo", &self.redo)
            .finish()
    }
}

#[derive(Debug)]
pub struct Halted {
    pub error: Error,
    pub events: Vec<Event>,
}

impl std::fmt::Display for Halted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for Halted {}

#[derive(Debug)]
pub struct Interrupted {
    pub error: Error,
    pub replayed: Replayed,
}

impl std::fmt::Display for Interrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for Interrupted {}

pub fn calls(due: &[Due], sinks: Sinks<'_>, context: &Context<'_>) -> Result<Report, Box<Halted>> {
    let Sinks {
        lanes,
        asked,
        spool,
        summary_spool,
        summarised,
        tries,
        log,
        clock,
    } = sinks;
    let writer_ran = due
        .iter()
        .any(|entry| entry.windows.iter().any(|planned| !planned.pass));
    if writer_ran && let Err(text) = lanes.prepare(Which::Writer) {
        return Ok(Report {
            counts: Counts::default(),
            ended: Ended::Prepare(text, Which::Writer),
            events: Vec::new(),
            why: [None, None],
        });
    }
    let mut machine = Machine::new(
        machine::Ports {
            lanes,
            asked,
            spool,
            summary_spool,
            summarised,
            tries,
            log,
            clock,
        },
        context,
        writer_ran,
    );
    let ended = match machine.run(due) {
        Ok(ended) => ended,
        Err(error) => {
            return Err(Box::new(Halted {
                error,
                events: machine.into_events(),
            }));
        }
    };
    Ok(machine.into_report(ended))
}
