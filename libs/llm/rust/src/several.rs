use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::model::{Cause, Lane, Limits, Outcome, Prompt, Stop, What};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub ticket: u64,
    pub outcome: Outcome,
    pub millis: u64,
    pub why: Option<String>,
}

enum Job {
    Lane(Box<dyn Lane>),
    Call {
        set: usize,
        ticket: u64,
        prompt: Prompt,
        limits: Limits,
    },
}

enum Back {
    Done(usize, Done),
    Died(usize, u64),
}

struct Slot {
    to: Option<Sender<Job>>,
    handle: Option<JoinHandle<()>>,
    busy: Option<(u64, usize)>,
    dead: bool,
    stops: Vec<bool>,
}

pub struct Several {
    slots: Vec<Slot>,
    sets: usize,
    back: Receiver<Back>,
    ready: VecDeque<Done>,
    stop: Stop,
}

struct Mourner<'a> {
    slot: usize,
    ticket: u64,
    back: &'a Sender<Back>,
}

impl Drop for Mourner<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            let _ = self.back.send(Back::Died(self.slot, self.ticket));
        }
    }
}

fn work(slot: usize, jobs: &Receiver<Job>, back: &Sender<Back>) {
    let mut lanes: Vec<Box<dyn Lane>> = Vec::new();
    while let Ok(job) = jobs.recv() {
        match job {
            Job::Lane(lane) => lanes.push(lane),
            Job::Call {
                set,
                ticket,
                prompt,
                limits,
            } => {
                let _mourner = Mourner { slot, ticket, back };
                let started = Instant::now();
                let outcome = lanes[set].call(&prompt, &limits);
                let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                let why = lanes[set].why().map(str::to_owned);
                let _ = back.send(Back::Done(
                    slot,
                    Done {
                        ticket,
                        outcome,
                        millis,
                        why,
                    },
                ));
            }
        }
    }
}

fn not_started(ticket: u64, why: Option<&str>) -> Done {
    Done {
        ticket,
        outcome: Outcome::Stopped(Cause::new(What::NotStarted)),
        millis: 0,
        why: why.map(str::to_owned),
    }
}

impl Several {
    #[must_use]
    pub fn new(slots: usize, stop: Stop) -> Several {
        let (back_to, back) = mpsc::channel();
        let slots = (0..slots)
            .map(|number| {
                let (to, jobs) = mpsc::channel();
                let back_to = back_to.clone();
                let spawned = thread::Builder::new()
                    .name(format!("bilbo-lane-{}", number + 1))
                    .spawn(move || work(number, &jobs, &back_to));
                match spawned {
                    Ok(handle) => Slot {
                        to: Some(to),
                        handle: Some(handle),
                        busy: None,
                        dead: false,
                        stops: Vec::new(),
                    },
                    Err(_) => Slot {
                        to: None,
                        handle: None,
                        busy: None,
                        dead: true,
                        stops: Vec::new(),
                    },
                }
            })
            .collect();
        Several {
            slots,
            sets: 0,
            back,
            ready: VecDeque::new(),
            stop,
        }
    }

    pub fn add(&mut self, lanes: Vec<Box<dyn Lane>>) -> Result<usize, String> {
        if lanes.len() != self.slots.len() {
            return Err(format!(
                "{} callers for {} slots",
                lanes.len(),
                self.slots.len()
            ));
        }
        for (slot, lane) in self.slots.iter_mut().zip(lanes) {
            slot.stops.push(lane.stops());
            let sent = match &slot.to {
                Some(to) => to.send(Job::Lane(lane)).is_ok(),
                None => false,
            };
            if !sent {
                slot.dead = true;
            }
        }
        self.sets += 1;
        Ok(self.sets - 1)
    }

    pub fn start(&mut self, set: usize, ticket: u64, prompt: Prompt, limits: Limits) {
        let free = self
            .slots
            .iter()
            .position(|slot| !slot.dead && slot.busy.is_none());
        let Some(number) = free.filter(|_| set < self.sets) else {
            self.ready.push_back(not_started(ticket, None));
            return;
        };
        let slot = &mut self.slots[number];
        let sent = slot.to.as_ref().is_some_and(|to| {
            to.send(Job::Call {
                set,
                ticket,
                prompt,
                limits,
            })
            .is_ok()
        });
        if sent {
            slot.busy = Some((ticket, set));
        } else {
            slot.dead = true;
            self.ready.push_back(not_started(ticket, None));
        }
    }

    pub fn next(&mut self, wait: Option<Duration>) -> Option<Done> {
        if let Some(done) = self.ready.pop_front() {
            return Some(done);
        }
        if self.slots.iter().all(|slot| slot.busy.is_none()) {
            return None;
        }
        let back = match wait {
            None => self.back.recv().ok()?,
            Some(wait) => match self.back.recv_timeout(wait) {
                Ok(back) => back,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return None,
            },
        };
        Some(match back {
            Back::Done(number, done) => {
                self.slots[number].busy = None;
                done
            }
            Back::Died(number, ticket) => {
                let slot = &mut self.slots[number];
                slot.busy = None;
                slot.dead = true;
                not_started(ticket, Some("a call's thread stopped"))
            }
        })
    }

    #[must_use]
    pub fn out(&self) -> usize {
        self.ready.len() + self.slots.iter().filter(|slot| slot.busy.is_some()).count()
    }
}

impl Drop for Several {
    fn drop(&mut self) {
        self.stop.raise();
        for slot in &mut self.slots {
            slot.to = None;
        }
        for slot in &mut self.slots {
            let ends = match slot.busy {
                None => true,
                Some((_, set)) => slot.stops.get(set).copied().unwrap_or(false),
            };
            if ends && let Some(handle) = slot.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use super::Several;
    use crate::model::{Cause, Lane, Limits, Outcome, Prompt, Stop, Usage, What};

    const DEADLINE: Duration = Duration::from_secs(20);

    fn within(body: impl FnOnce() + Send + 'static) {
        let (done, wait) = mpsc::channel();
        thread::spawn(move || {
            body();
            let _ = done.send(());
        });
        wait.recv_timeout(DEADLINE)
            .expect("the body ends before the deadline");
    }

    struct Gate {
        name: u32,
        begun: Sender<u32>,
        end: Receiver<Outcome>,
    }

    impl Lane for Gate {
        fn call(&mut self, _: &Prompt, _: &Limits) -> Outcome {
            self.begun.send(self.name).expect("the test listens");
            self.end.recv().expect("the test ends the call")
        }
    }

    struct Panicking;

    impl Lane for Panicking {
        fn call(&mut self, _: &Prompt, _: &Limits) -> Outcome {
            panic!("a lane that panics");
        }
    }

    struct Gates {
        lanes: Vec<Box<dyn Lane>>,
        ends: Vec<Sender<Outcome>>,
        begun: Receiver<u32>,
    }

    fn gates(count: u32) -> Gates {
        let (begun_to, begun) = mpsc::channel();
        let mut lanes: Vec<Box<dyn Lane>> = Vec::new();
        let mut ends = Vec::new();
        for name in 1..=count {
            let (end_to, end) = mpsc::channel();
            lanes.push(Box::new(Gate {
                name,
                begun: begun_to.clone(),
                end,
            }));
            ends.push(end_to);
        }
        Gates { lanes, ends, begun }
    }

    fn arrives(begun: &Receiver<u32>) -> u32 {
        begun.recv_timeout(DEADLINE).expect("a call begins")
    }

    fn prompt() -> Prompt {
        Prompt {
            instruction: "i".to_owned(),
            material: "m".to_owned(),
        }
    }

    fn limits() -> Limits {
        Limits {
            answer_tokens: 1,
            timeout: Duration::from_secs(1),
            response: 1,
            poll: Duration::from_millis(5),
        }
    }

    fn cut() -> Outcome {
        Outcome::Cut(Usage::default())
    }

    fn not_started() -> Outcome {
        Outcome::Stopped(Cause::new(What::NotStarted))
    }

    struct Held {
        stop: Stop,
        stops: bool,
        list: Arc<Mutex<Vec<&'static str>>>,
        told: Sender<&'static str>,
        gate: Receiver<()>,
    }

    impl Lane for Held {
        fn call(&mut self, _: &Prompt, _: &Limits) -> Outcome {
            self.told.send("begun").expect("the test listens");
            if self.stops {
                while !self.stop.raised() {
                    thread::sleep(Duration::from_millis(5));
                }
                self.list.lock().expect("the list").push("seen");
                self.told.send("seen").expect("the test listens");
            }
            self.gate.recv().expect("the test opens the gate");
            self.list.lock().expect("the list").push("returned");
            self.told.send("returned").expect("the test listens");
            cut()
        }

        fn stops(&self) -> bool {
            self.stops
        }
    }

    struct Dropping {
        stop: Stop,
        list: Arc<Mutex<Vec<&'static str>>>,
        told: Receiver<&'static str>,
        gate: Sender<()>,
        several: Several,
    }

    fn dropping(stops: &[bool], busy: usize) -> Dropping {
        let stop = Stop::new();
        let list = Arc::new(Mutex::new(Vec::new()));
        let (told_to, told) = mpsc::channel();
        let (gate, busy_gate) = mpsc::channel();
        let mut busy_gate = Some(busy_gate);
        let mut several = Several::new(1, stop.clone());
        for (at, stops) in stops.iter().enumerate() {
            let gate_in = if at == busy {
                busy_gate.take().expect("one busy set")
            } else {
                mpsc::channel().1
            };
            let lane = Held {
                stop: stop.clone(),
                stops: *stops,
                list: Arc::clone(&list),
                told: told_to.clone(),
                gate: gate_in,
            };
            several.add(vec![Box::new(lane)]).expect("a set");
        }
        several.start(busy, 1, prompt(), limits());
        Dropping {
            stop,
            list,
            told,
            gate,
            several,
        }
    }

    fn waits_for_a_call_a_raised_flag_ends(stops: &[bool], busy: usize) {
        let Dropping {
            list,
            told,
            gate,
            several,
            ..
        } = dropping(stops, busy);
        told_until(&told, "begun");
        let dropper = {
            let list = Arc::clone(&list);
            thread::spawn(move || {
                drop(several);
                list.lock().expect("the list").push("dropped");
            })
        };
        told_until(&told, "seen");
        thread::sleep(Duration::from_millis(200));
        assert!(!list.lock().expect("the list").contains(&"dropped"));
        list.lock().expect("the list").push("opened");
        gate.send(()).expect("opens");
        dropper.join().expect("the drop ends");
        assert_eq!(
            *list.lock().expect("the list"),
            ["seen", "opened", "returned", "dropped"]
        );
    }

    fn does_not_wait_for_a_call_no_flag_ends(stops: &[bool], busy: usize) {
        let Dropping {
            stop,
            list,
            told,
            gate,
            several,
        } = dropping(stops, busy);
        told_until(&told, "begun");
        let dropper = {
            let list = Arc::clone(&list);
            thread::spawn(move || {
                drop(several);
                list.lock().expect("the list").push("dropped");
            })
        };
        dropper
            .join()
            .expect("the drop ends while the gate is shut");
        assert!(stop.raised());
        gate.send(()).expect("opens");
        told_until(&told, "returned");
        assert_eq!(*list.lock().expect("the list"), ["dropped", "returned"]);
    }

    fn told_until(told: &Receiver<&'static str>, word: &str) {
        loop {
            if told.recv_timeout(DEADLINE).expect("a word") == word {
                return;
            }
        }
    }

    #[test]
    fn the_drop_waits_for_a_call_a_raised_flag_ends() {
        within(|| waits_for_a_call_a_raised_flag_ends(&[true], 0));
    }

    #[test]
    fn the_drop_does_not_wait_for_a_call_no_flag_ends() {
        within(|| does_not_wait_for_a_call_no_flag_ends(&[false], 0));
    }

    #[test]
    fn the_drop_goes_by_the_set_of_the_call_that_is_out() {
        within(|| waits_for_a_call_a_raised_flag_ends(&[false, true], 1));
        within(|| does_not_wait_for_a_call_no_flag_ends(&[true, false], 1));
    }

    #[test]
    fn two_calls_are_out_together() {
        within(|| {
            let Gates { lanes, ends, begun } = gates(2);
            let mut several = Several::new(2, Stop::new());
            assert_eq!(several.add(lanes), Ok(0));
            several.start(0, 1, prompt(), limits());
            several.start(0, 2, prompt(), limits());
            assert_eq!(several.out(), 2);
            let mut names = [arrives(&begun), arrives(&begun)];
            names.sort_unstable();
            assert_eq!(names, [1, 2]);
            let answer = Outcome::Refused {
                category: Some("b".to_owned()),
                usage: Usage::default(),
            };
            ends[1].send(answer.clone()).expect("ends");
            let done = several.next(None).expect("a landing");
            assert_eq!((done.ticket, done.outcome, done.why), (2, answer, None));
            ends[0].send(cut()).expect("ends");
            assert_eq!(several.next(None).expect("a landing").ticket, 1);
            assert_eq!(several.out(), 0);
            assert_eq!(several.next(None), None);
        });
    }

    #[test]
    fn the_lowest_free_slot_takes_the_next_call() {
        within(|| {
            let Gates { lanes, ends, begun } = gates(3);
            let mut several = Several::new(3, Stop::new());
            several.add(lanes).expect("a set");
            for ticket in 1..=3 {
                several.start(0, ticket, prompt(), limits());
            }
            let mut names = [arrives(&begun), arrives(&begun), arrives(&begun)];
            names.sort_unstable();
            assert_eq!(names, [1, 2, 3]);
            ends[2].send(cut()).expect("ends");
            assert_eq!(several.next(None).expect("a landing").ticket, 3);
            ends[1].send(cut()).expect("ends");
            assert_eq!(several.next(None).expect("a landing").ticket, 2);
            several.start(0, 4, prompt(), limits());
            assert_eq!(arrives(&begun), 2);
            several.start(0, 5, prompt(), limits());
            assert_eq!(arrives(&begun), 3);
            for end in &ends {
                let _ = end.send(cut());
            }
        });
    }

    #[test]
    fn a_wait_that_passes_gives_nothing_and_the_call_still_lands() {
        within(|| {
            let Gates { lanes, ends, begun } = gates(1);
            let mut several = Several::new(1, Stop::new());
            several.add(lanes).expect("a set");
            several.start(0, 1, prompt(), limits());
            arrives(&begun);
            assert_eq!(several.next(Some(Duration::from_millis(1))), None);
            assert_eq!(several.out(), 1);
            ends[0].send(cut()).expect("ends");
            assert_eq!(several.next(None).expect("a landing").ticket, 1);
        });
    }

    #[test]
    fn a_start_nobody_can_take_lands_as_stopped() {
        within(|| {
            let Gates { lanes, ends, begun } = gates(1);
            let mut several = Several::new(1, Stop::new());
            several.add(lanes).expect("a set");
            several.start(0, 1, prompt(), limits());
            arrives(&begun);
            several.start(0, 2, prompt(), limits());
            let done = several.next(None).expect("a landing");
            assert_eq!((done.ticket, done.outcome), (2, not_started()));
            ends[0].send(cut()).expect("ends");
            assert_eq!(several.next(None).expect("a landing").ticket, 1);
            several.start(5, 3, prompt(), limits());
            let done = several.next(None).expect("a landing");
            assert_eq!(
                (done.ticket, done.outcome, done.why),
                (3, not_started(), None)
            );
            several.start(0, 4, prompt(), limits());
            assert_eq!(arrives(&begun), 1);
            ends[0].send(cut()).expect("ends");
            let done = several.next(None).expect("a landing");
            assert_eq!((done.ticket, done.outcome), (4, cut()));
            assert!(Several::new(2, Stop::new()).add(gates(1).lanes).is_err());
        });
    }

    #[test]
    fn a_call_whose_thread_stops_lands_as_stopped_with_its_sentence() {
        within(|| {
            let mut several = Several::new(1, Stop::new());
            several.add(vec![Box::new(Panicking)]).expect("a set");
            several.start(0, 1, prompt(), limits());
            let done = several.next(None).expect("a landing");
            assert_eq!(
                (done.ticket, done.outcome, done.why.as_deref()),
                (1, not_started(), Some("a call's thread stopped"))
            );
        });
    }

    #[test]
    fn a_dead_slot_is_not_picked_again() {
        within(|| {
            let (begun_to, begun) = mpsc::channel();
            let (end_to, end) = mpsc::channel();
            let mut several = Several::new(2, Stop::new());
            let gate: Box<dyn Lane> = Box::new(Gate {
                name: 2,
                begun: begun_to,
                end,
            });
            several.add(vec![Box::new(Panicking), gate]).expect("a set");
            several.start(0, 1, prompt(), limits());
            let done = several.next(None).expect("a landing");
            assert_eq!((done.ticket, done.outcome), (1, not_started()));
            several.start(0, 2, prompt(), limits());
            assert_eq!(arrives(&begun), 2);
            end_to.send(cut()).expect("ends");
            let done = several.next(None).expect("a landing");
            assert_eq!((done.ticket, done.outcome), (2, cut()));
        });
    }

    #[test]
    fn dropping_idle_lanes_returns_and_raises_the_stop() {
        within(|| {
            let stop = Stop::new();
            let mut several = Several::new(2, stop.clone());
            several.add(gates(2).lanes).expect("a set");
            drop(several);
            assert!(stop.raised());
        });
    }
}
