use std::time::Duration;

use bilbo_llm::model::{Limits, Model, Prompt};

use super::Clock;
use crate::lanes::{Landed, Lanes, Which};

pub struct One<'a> {
    writer: &'a mut dyn Model,
    tagger: Option<&'a mut dyn Model>,
    clock: &'a dyn Clock,
    kept: Option<Kept>,
}

struct Kept {
    which: Which,
    ticket: u64,
    prompt: Prompt,
    limits: Limits,
}

impl<'a> One<'a> {
    pub fn new(
        writer: &'a mut dyn Model,
        tagger: Option<&'a mut dyn Model>,
        clock: &'a dyn Clock,
    ) -> One<'a> {
        One {
            writer,
            tagger,
            clock,
            kept: None,
        }
    }

    fn model(&mut self, which: Which) -> &mut dyn Model {
        match (which, self.tagger.as_mut()) {
            (Which::Tagger, Some(tagger)) => &mut **tagger,
            _ => &mut *self.writer,
        }
    }

    fn model_ref(&self, which: Which) -> &dyn Model {
        match (which, self.tagger.as_ref()) {
            (Which::Tagger, Some(tagger)) => &**tagger,
            _ => &*self.writer,
        }
    }
}

impl Lanes for One<'_> {
    fn prepare(&mut self, which: Which) -> Result<(), String> {
        self.model(which).prepare()
    }

    fn bound(&self, which: Which) -> Result<(), String> {
        self.model_ref(which).bound()
    }

    fn id(&self, which: Which) -> &str {
        self.model_ref(which).id()
    }

    fn tagger(&self) -> bool {
        self.tagger.is_some()
    }

    fn room(&self) -> usize {
        1
    }

    fn start(&mut self, which: Which, ticket: u64, prompt: Prompt, limits: Limits) {
        self.kept = Some(Kept {
            which,
            ticket,
            prompt,
            limits,
        });
    }

    fn next(&mut self, _wait: Option<Duration>) -> Option<Landed> {
        let Kept {
            which,
            ticket,
            prompt,
            limits,
        } = self.kept.take()?;
        let started = self.clock.now();
        let outcome = self.model(which).call(&prompt, &limits);
        let millis = self.clock.now().duration_since(started).map_or(0, |taken| {
            u64::try_from(taken.as_millis()).unwrap_or(u64::MAX)
        });
        let why = self.model(which).why().map(str::to_owned);
        Some(Landed {
            ticket,
            outcome,
            millis,
            why,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::{Duration, SystemTime};

    use std::path::Path;

    use bilbo_llm::model::{Lane, Limits, Model, Outcome, Prompt, Stop, Usage};

    use super::One;
    use crate::lanes::{Landed, Lanes, Which};
    use crate::run::Clock;

    struct Said {
        id: &'static str,
        outcome: Outcome,
        calls: Rc<Cell<usize>>,
        time: Option<(Rc<Cell<u64>>, u64, u64)>,
        prompts: Vec<Prompt>,
        limits: Vec<Limits>,
        prepared: usize,
        refuse: bool,
    }

    fn said(id: &'static str, outcome: Outcome) -> Said {
        Said {
            id,
            outcome,
            calls: Rc::new(Cell::new(0)),
            time: None,
            prompts: Vec::new(),
            limits: Vec::new(),
            prepared: 0,
            refuse: false,
        }
    }

    impl Model for Said {
        fn prepare(&mut self) -> Result<(), String> {
            self.prepared += 1;
            if self.refuse {
                Err("no".to_owned())
            } else {
                Ok(())
            }
        }

        fn call(&mut self, prompt: &Prompt, limits: &Limits) -> Outcome {
            self.calls.set(self.calls.get() + 1);
            if let Some((at, call, _)) = &self.time {
                at.set(at.get() + call);
            }
            self.prompts.push(prompt.clone());
            self.limits.push(*limits);
            self.outcome.clone()
        }

        fn id(&self) -> &str {
            self.id
        }

        fn describe(&self) -> Vec<String> {
            Vec::new()
        }

        fn why(&self) -> Option<&str> {
            if let Some((at, _, why)) = &self.time {
                at.set(at.get() + why);
            }
            Some("w")
        }

        fn bound(&self) -> Result<(), String> {
            if self.refuse {
                Err("unbound".to_owned())
            } else {
                Ok(())
            }
        }

        fn lane(&self, _: &Path, _: &Stop) -> Result<Box<dyn Lane>, String> {
            Err("no lane".to_owned())
        }
    }

    struct Ticking(Rc<Cell<u64>>, u64);

    impl Clock for Ticking {
        fn now(&self) -> SystemTime {
            let at = self.0.get();
            self.0.set(at + self.1);
            SystemTime::UNIX_EPOCH + Duration::from_millis(at)
        }

        fn sleep(&self, _wait: Duration) {}
    }

    fn limits() -> Limits {
        Limits {
            answer_tokens: 10,
            timeout: Duration::from_secs(1),
            response: 100,
            poll: Duration::from_millis(5),
        }
    }

    fn prompt() -> Prompt {
        Prompt {
            instruction: "i".to_owned(),
            material: "m".to_owned(),
        }
    }

    fn tagged() -> Outcome {
        Outcome::Refused {
            category: Some("tagger".to_owned()),
            usage: Usage::default(),
        }
    }

    fn answered() -> Outcome {
        Outcome::Cut(Usage::default())
    }

    #[test]
    fn one_runs_the_call_it_was_handed_when_asked_for_the_next_landing() {
        let mut writer = said("w", answered());
        let clock = Ticking(Rc::new(Cell::new(0)), 250);
        let count = Rc::clone(&writer.calls);
        let mut one = One::new(&mut writer, None, &clock);
        one.start(Which::Writer, 7, prompt(), limits());
        assert_eq!(count.get(), 0);
        assert_eq!(
            one.next(None),
            Some(Landed {
                ticket: 7,
                outcome: answered(),
                millis: 250,
                why: Some("w".to_owned()),
            })
        );
        assert_eq!(count.get(), 1);
        assert_eq!(one.next(None), None);
        drop(one);
        assert_eq!(writer.calls.get(), 1);
        assert_eq!(writer.prompts, [prompt()]);
        assert_eq!(writer.limits, [limits()]);
    }

    #[test]
    fn one_says_whether_a_tagger_of_its_own_answers() {
        let mut writer = said("w", answered());
        let mut tagger = said("t", tagged());
        let clock = Ticking(Rc::new(Cell::new(0)), 250);
        let none = One::new(&mut writer, None, &clock);
        assert_eq!(none.room(), 1);
        assert!(!none.tagger());
        let mut both = One::new(&mut writer, Some(&mut tagger), &clock);
        assert!(both.tagger());
        assert_eq!(both.id(Which::Tagger), "t");
        assert_eq!(both.id(Which::Writer), "w");
        both.start(Which::Tagger, 1, prompt(), limits());
        let landed = both.next(None).expect("a landing");
        assert_eq!(landed.outcome, tagged());
        drop(both);
        assert_eq!((writer.calls.get(), tagger.calls.get()), (0, 1));
    }

    #[test]
    fn one_hands_prepare_and_bound_to_the_model_named() {
        let mut writer = said("w", answered());
        let mut tagger = said("t", answered());
        tagger.refuse = true;
        let clock = Ticking(Rc::new(Cell::new(0)), 250);
        let mut one = One::new(&mut writer, Some(&mut tagger), &clock);
        assert_eq!(one.prepare(Which::Writer), Ok(()));
        assert_eq!(one.prepare(Which::Tagger), Err("no".to_owned()));
        assert_eq!(one.bound(Which::Tagger), Err("unbound".to_owned()));
        assert_eq!(one.bound(Which::Writer), Ok(()));
        drop(one);
        assert_eq!((writer.prepared, tagger.prepared), (1, 1));
    }

    #[test]
    fn the_time_of_a_call_leaves_out_what_why_costs() {
        let at = Rc::new(Cell::new(0));
        let mut writer = said("w", answered());
        writer.time = Some((Rc::clone(&at), 2000, 5000));
        let clock = Ticking(at, 0);
        let mut one = One::new(&mut writer, None, &clock);
        one.start(Which::Writer, 1, prompt(), limits());
        let landed = one.next(None).expect("a landing");
        assert_eq!(landed.millis, 2000);
    }
}
