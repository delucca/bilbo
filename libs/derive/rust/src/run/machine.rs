use std::time::{Duration, SystemTime};

use bilbo_llm::model::{Cause, Outcome, Usage, Whose};
use bilbo_store::id::Id;

use super::asks::{Asks, Paying};
use super::course::{Asked, Attempted, Course, Line, Next, Of, Slot, Step};
use super::{Clock, Context, Counts, Ended, Event, Report};
use crate::lanes::{Landed, Lanes, Which};
use crate::log::{Log, Verdict};
use crate::plan::{Due, Error};
use crate::spool::Spool;
use crate::summary::asked::Asked as SummaryAsked;
use crate::tags::asked::Asked as TagsAsked;
use crate::tries::Tries;

pub(super) enum Ready {
    Yes,
    Unprepared(String),
    Unbound(String),
}

pub(super) struct Ports<'a> {
    pub(super) lanes: &'a mut dyn Lanes,
    pub(super) asked: &'a mut dyn TagsAsked,
    pub(super) spool: &'a mut dyn Spool,
    pub(super) summary_spool: &'a mut dyn Spool,
    pub(super) summarised: &'a mut dyn SummaryAsked,
    pub(super) tries: &'a mut dyn Tries,
    pub(super) log: &'a mut dyn Log,
    pub(super) clock: &'a dyn Clock,
}

pub(super) struct Live<'d> {
    course: Course<'d>,
    asked: Asked,
    retries: u32,
}

pub(super) struct Machine<'a> {
    pub(super) lanes: &'a mut dyn Lanes,
    pub(super) asked: &'a mut dyn TagsAsked,
    pub(super) spool: &'a mut dyn Spool,
    pub(super) summary_spool: &'a mut dyn Spool,
    pub(super) summarised: &'a mut dyn SummaryAsked,
    pub(super) tries: &'a mut dyn Tries,
    pub(super) log: &'a mut dyn Log,
    pub(super) clock: &'a dyn Clock,
    pub(super) context: &'a Context<'a>,
    pub(super) counts: Counts,
    pub(super) attempts: usize,
    pub(super) streak: [usize; 2],
    pub(super) waiting: [Vec<Slot>; 2],
    pub(super) answered: [bool; 2],
    pub(super) prepared: [bool; 2],
    pub(super) bound: [bool; 2],
    pub(super) unasked: bool,
    pub(super) events: Vec<Event>,
    pub(super) first_call: Option<Id>,
    pub(super) tickets: u64,
    pub(super) width: usize,
    pub(super) limit: usize,
    pub(super) narrowed: u64,
    pub(super) landed: u64,
    pub(super) hold: Option<SystemTime>,
    pub(super) ending: Option<Ended>,
    pub(super) unpaid: bool,
    pub(super) why: [Option<String>; 2],
}

impl<'a> Machine<'a> {
    pub(super) fn new(ports: Ports<'a>, context: &'a Context<'a>, writer_ran: bool) -> Machine<'a> {
        let Ports {
            lanes,
            asked,
            spool,
            summary_spool,
            summarised,
            tries,
            log,
            clock,
        } = ports;
        let width = context.section.at_once.value.min(lanes.room()).max(1);
        Machine {
            lanes,
            asked,
            spool,
            summary_spool,
            summarised,
            tries,
            log,
            clock,
            context,
            counts: Counts::default(),
            attempts: 0,
            streak: [0; 2],
            waiting: [Vec::new(), Vec::new()],
            answered: [false; 2],
            prepared: [writer_ran, false],
            bound: [false; 2],
            unasked: false,
            events: Vec::new(),
            first_call: None,
            tickets: 0,
            width,
            limit: context.section.at_once_start.value.min(width),
            narrowed: 0,
            landed: 0,
            hold: None,
            ending: None,
            unpaid: false,
            why: [None, None],
        }
    }

    pub(super) fn into_events(self) -> Vec<Event> {
        self.events
    }

    pub(super) fn into_report(self, ended: Ended) -> Report {
        Report {
            counts: self.counts,
            ended,
            events: self.events,
            why: self.why,
        }
    }

    pub(super) fn run(&mut self, due: &[Due]) -> Result<Ended, Error> {
        let ended = self.work(due)?;
        if matches!(ended, Ended::Done | Ended::Calls) {
            for which in [Which::Writer, Which::Tagger] {
                if self.answered[which.at()] {
                    self.charge_waiting(which)?;
                }
            }
        }
        self.mark()?;
        Ok(ended)
    }

    fn calls(&self) -> usize {
        self.context.section.calls.value
    }

    fn spare(&self, ready: &[Live<'_>], out: &[(u64, Live<'_>)]) -> usize {
        let owed: usize = ready
            .iter()
            .map(|live| live.course.owed)
            .chain(out.iter().map(|(_, live)| live.course.owed))
            .sum();
        self.calls().saturating_sub(self.attempts + owed)
    }

    fn grant<'d>(&self, ready: &mut [Live<'d>], out: &mut [(u64, Live<'d>)]) {
        let mut spare = self.spare(ready, out);
        let mut courses: Vec<&mut Course<'_>> = ready
            .iter_mut()
            .map(|live| &mut live.course)
            .chain(out.iter_mut().map(|(_, live)| &mut live.course))
            .collect();
        courses.sort_by_key(|course| course.number);
        for course in courses {
            let give = course.plans.saturating_sub(course.owed).min(spare);
            course.owed += give;
            spare -= give;
        }
    }

    fn streak_stands(&self) -> bool {
        self.streak
            .iter()
            .any(|streak| *streak >= self.context.section.failures.value)
    }

    fn judge(&mut self, out: &[(u64, Live<'_>)]) {
        for which in [Which::Writer, Which::Tagger] {
            let stands = self.streak[which.at()] >= self.context.section.failures.value;
            let busy = out.iter().any(|(_, live)| live.asked.which == which);
            if stands && !busy && self.ending.is_none() {
                self.ending = Some(Ended::Failures(which));
            }
        }
    }

    fn work<'d>(&mut self, due: &'d [Due]) -> Result<Ended, Error> {
        let paying = Paying {
            tries: self.context.section.tries.value,
            summaries: self.context.summary.is_some(),
            bound: true,
        };
        let mut next = 0usize;
        let mut ready: Vec<Live<'d>> = Vec::new();
        let mut out: Vec<(u64, Live<'d>)> = Vec::new();
        loop {
            if let Some(hold) = self.hold
                && self.clock.now() >= hold
            {
                self.hold = None;
            }
            loop {
                if self.ending.is_some()
                    || self.hold.is_some()
                    || self.streak_stands()
                    || out.len() >= self.limit
                {
                    break;
                }
                self.grant(&mut ready, &mut out);
                let spare = self.spare(&ready, &out);
                if let Some(at) = ready
                    .iter()
                    .position(|live| live.course.owed > 0 || spare > 0)
                {
                    let live = ready.remove(at);
                    self.start(live, &mut out);
                    if self.unasked {
                        ready.retain(|live| !matches!(live.asked.of, Of::Summary { .. }));
                    }
                    continue;
                }
                let short = ready
                    .iter()
                    .map(|live| &live.course)
                    .chain(out.iter().map(|(_, live)| &live.course))
                    .any(|course| course.owed < course.plans);
                if !ready.is_empty() || self.unpaid || short {
                    break;
                }
                let Some(entry) = due.get(next) else { break };
                let number = next;
                next += 1;
                let mut course = Course::of(
                    entry,
                    number,
                    (self.context.tags.is_some(), self.context.summary.is_some()),
                );
                if let Next::Ask(asked) = self.advance(&mut course)? {
                    course.plans = Asks::of(entry, &paying).count();
                    ready.push(Live {
                        course,
                        asked: *asked,
                        retries: 0,
                    });
                }
            }
            if out.is_empty() {
                if self.ending.is_none()
                    && let Some(hold) = self.hold
                {
                    if !ready.is_empty() {
                        let left = hold.duration_since(self.clock.now()).unwrap_or_default();
                        self.clock.sleep(left);
                    }
                    self.hold = None;
                    continue;
                }
                return Ok(match self.ending.take() {
                    Some(ended) => ended,
                    None if !ready.is_empty() || self.unpaid => Ended::Calls,
                    None => Ended::Done,
                });
            }
            let wait = self
                .hold
                .map(|hold| hold.duration_since(self.clock.now()).unwrap_or_default());
            let landed = match wait {
                None => Some(self.lanes.next(None).expect("a call that is out lands")),
                Some(wait) => self.lanes.next(Some(wait)),
            };
            match landed {
                Some(landed) => self.landing(landed, &mut ready, &mut out)?,
                None => self.hold = None,
            }
        }
    }

    fn start<'d>(&mut self, live: Live<'d>, out: &mut Vec<(u64, Live<'d>)>) {
        let Live {
            mut course,
            mut asked,
            retries,
        } = live;
        let which = asked.which;
        if retries == 0 && !matches!(asked.of, Of::Window { .. }) {
            match self.ready(which) {
                Ready::Yes => {}
                Ready::Unprepared(text) => {
                    self.end_with(Ended::Prepare(text, which));
                    return;
                }
                Ready::Unbound(text) => {
                    if matches!(asked.of, Of::Summary { .. }) {
                        self.unasked = true;
                        self.events.push(Event::SummariesNotAsked { why: text });
                    } else {
                        self.end_with(Ended::Prepare(text, which));
                    }
                    return;
                }
            }
            if let Of::Tags { asked: model, .. } = &mut asked.of {
                *model = self.lanes.id(which).to_owned();
            }
        }
        self.attempts += 1;
        self.counts.calls += 1;
        self.first_call.get_or_insert(course.entry.parent.id);
        if !course.counted {
            course.counted = true;
            self.counts.entries += 1;
        }
        course.owed = course.owed.saturating_sub(1);
        if retries == 0 {
            course.plans = course.plans.saturating_sub(1);
        }
        self.tickets += 1;
        self.lanes.start(
            which,
            self.tickets,
            asked.prompt.clone(),
            self.context.limits,
        );
        out.push((
            self.tickets,
            Live {
                course,
                asked,
                retries,
            },
        ));
    }

    fn end_with(&mut self, ended: Ended) {
        if self.ending.is_none() {
            self.ending = Some(ended);
        }
    }

    fn narrow(&mut self) {
        self.limit = self.context.section.at_once_start.value.min(self.width);
        self.narrowed = self.tickets;
    }

    fn landing<'d>(
        &mut self,
        landed: Landed,
        ready: &mut Vec<Live<'d>>,
        out: &mut Vec<(u64, Live<'d>)>,
    ) -> Result<(), Error> {
        let at = out
            .iter()
            .position(|(ticket, _)| *ticket == landed.ticket)
            .expect("a landing is of a call that is out");
        let (_, live) = out.remove(at);
        let which = live.asked.which;
        if self.ending.is_none() {
            self.why[which.at()] = landed.why;
        }
        self.landed = landed.ticket;
        let taken = (Some(live.retries + 1), landed.millis);
        let Live {
            mut course,
            asked,
            retries,
        } = live;
        let step = match landed.outcome {
            Outcome::Answer { text, usage, model } => self.take(
                &mut course,
                asked,
                Attempted::Answer {
                    text,
                    usage,
                    model,
                    taken,
                },
            )?,
            Outcome::Cut(usage) => {
                self.take(&mut course, asked, Attempted::Cut { usage, taken })?
            }
            Outcome::Failed { cause, usage } => self.take(
                &mut course,
                asked,
                Attempted::Failed {
                    cause,
                    usage,
                    taken,
                },
            )?,
            Outcome::Refused { category, usage } => self.take(
                &mut course,
                asked,
                Attempted::Refused {
                    category,
                    usage,
                    taken,
                },
            )?,
            Outcome::Stopped(cause) => {
                self.line_of(
                    &course,
                    &asked,
                    Line {
                        verdict: Verdict::Stopped,
                        attempt: taken.0,
                        answered: None,
                        usage: Usage::default(),
                        tallies: None,
                        cause: Some(cause.clone()),
                        reason: None,
                        millis: taken.1,
                    },
                );
                let ended = Ended::Stopped(cause.clone(), which);
                self.take(&mut course, asked, Attempted::GaveUp(cause, ended))?
            }
            Outcome::Busy { wait, cause } => {
                return self.busy((course, asked, retries), (wait, cause), taken, ready, out);
            }
        };
        self.settle(Some(step), Some(course), ready, out)
    }

    fn busy<'d>(
        &mut self,
        (mut course, asked, retries): (Course<'d>, Asked, u32),
        (wait, cause): (Option<Duration>, Cause),
        taken: (Option<u32>, u64),
        ready: &mut Vec<Live<'d>>,
        out: &mut Vec<(u64, Live<'d>)>,
    ) -> Result<(), Error> {
        let which = asked.which;
        let section = self.context.section;
        self.line_of(
            &course,
            &asked,
            Line {
                verdict: Verdict::Busy,
                attempt: taken.0,
                answered: None,
                usage: Usage::default(),
                tallies: None,
                cause: Some(cause.clone()),
                reason: None,
                millis: taken.1,
            },
        );
        if self.ending.is_some() {
            return self.settle(None, None, ready, out);
        }
        self.narrow();
        let times = u32::try_from(section.retry_factor.value)
            .unwrap_or(u32::MAX)
            .saturating_pow(retries);
        let delay = wait.unwrap_or_else(|| section.retry_wait.value.saturating_mul(times));
        let given_up = if retries >= u32::try_from(section.retries.value).unwrap_or(u32::MAX) {
            Some(Ended::Busy(cause.clone(), retries + 1, which))
        } else if self.attempts >= self.calls() {
            self.unpaid = true;
            return self.settle(None, None, ready, out);
        } else if delay > section.retry_limit.value {
            Some(Ended::Wait(delay, cause.clone(), which))
        } else {
            None
        };
        if let Some(ended) = given_up {
            let step = self.take(&mut course, asked, Attempted::GaveUp(cause, ended))?;
            return self.settle(Some(step), Some(course), ready, out);
        }
        let number = course.number;
        let at = ready.partition_point(|live| live.course.number < number);
        ready.insert(
            at,
            Live {
                course,
                asked,
                retries: retries + 1,
            },
        );
        self.grant(ready, out);
        let spare = self.spare(ready, out);
        if ready[at].course.owed == 0 && spare == 0 {
            ready.remove(at);
            self.unpaid = true;
        }
        self.settle(None, None, ready, out)?;
        if self.ending.is_none() {
            if out.is_empty() {
                if !ready.is_empty() {
                    self.clock.sleep(delay);
                }
            } else {
                let until = self.clock.now() + delay;
                self.hold = Some(self.hold.map_or(until, |held| held.max(until)));
            }
        }
        Ok(())
    }

    fn settle<'d>(
        &mut self,
        step: Option<Step>,
        course: Option<Course<'d>>,
        ready: &mut Vec<Live<'d>>,
        out: &mut [(u64, Live<'d>)],
    ) -> Result<(), Error> {
        if let Some(Step::Stop(ended)) = &step {
            self.end_with(ended.clone());
        }
        self.judge(out);
        if let (Some(step), Some(mut course)) = (step, course)
            && self.ending.is_none()
            && course.follow(step)
            && let Next::Ask(asked) = self.advance(&mut course)?
        {
            let number = course.number;
            let at = ready.partition_point(|live| live.course.number < number);
            ready.insert(
                at,
                Live {
                    course,
                    asked: *asked,
                    retries: 0,
                },
            );
        }
        Ok(())
    }

    pub(super) fn mark(&mut self) -> Result<(), Error> {
        if self.answered.iter().any(|answered| *answered) {
            self.tries.set_mark(None)?;
        } else if self.counts.calls > 0 {
            self.tries.set_mark(self.first_call)?;
        }
        Ok(())
    }

    pub(super) fn charge_waiting(&mut self, which: Which) -> Result<(), Error> {
        for slot in std::mem::take(&mut self.waiting[which.at()]) {
            self.charge(slot)?;
        }
        Ok(())
    }

    pub(super) fn charge(&mut self, slot: Slot) -> Result<(), Error> {
        match slot {
            Slot::Window(extent) => self.tries.charge(&extent)?,
            Slot::Asking(entry, asking) => self.asked.charge(entry, asking)?,
            Slot::Summary(entry, asking) => self.summarised.charge(entry, asking)?,
        }
        Ok(())
    }

    pub(super) fn answered(&mut self, which: Which) -> Result<(), Error> {
        self.answered[which.at()] = true;
        self.streak[which.at()] = 0;
        if self.landed > self.narrowed {
            self.limit = (self.limit + self.context.section.at_once_step.value).min(self.width);
        }
        if self.ending.is_none() {
            self.charge_waiting(which)?;
        }
        Ok(())
    }

    pub(super) fn add(&mut self, usage: Usage) {
        self.counts.tokens_in = self
            .counts
            .tokens_in
            .saturating_add(usage.read.unwrap_or(0));
        self.counts.tokens_out = self
            .counts
            .tokens_out
            .saturating_add(usage.written.unwrap_or(0));
    }

    pub(super) fn fails(&mut self, slot: Slot, which: Which, cause: &Cause) -> Result<Step, Error> {
        match cause.what.whose() {
            Whose::Call => self.ends_charged(slot, which),
            Whose::Provider => Ok(Step::Stop(Ended::Stopped(cause.clone(), which))),
            Whose::Either => {
                let at = which.at();
                self.waiting[at].push(slot);
                self.streak[at] += 1;
                Ok(Step::EndEntry)
            }
        }
    }

    pub(super) fn ends_charged(&mut self, slot: Slot, which: Which) -> Result<Step, Error> {
        self.charge(slot)?;
        self.answered(which)?;
        Ok(Step::EndEntry)
    }

    pub(super) fn ready(&mut self, which: Which) -> Ready {
        let at = which.at();
        if !self.prepared[at] {
            if let Err(text) = self.lanes.prepare(which) {
                return Ready::Unprepared(text);
            }
            self.prepared[at] = true;
        }
        if !self.bound[at] {
            if let Err(text) = self.lanes.bound(which) {
                return Ready::Unbound(text);
            }
            self.bound[at] = true;
        }
        Ready::Yes
    }
}
