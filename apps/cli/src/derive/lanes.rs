use std::path::PathBuf;
use std::time::Duration;

use bilbo_derive::lanes::{Landed, Lanes, Which};
use bilbo_llm::model::{Limits, Model, Prompt, Stop};
use bilbo_llm::several::Several;

use crate::console::progress::Progress;

pub struct AtOnce<'a> {
    writer: &'a mut dyn Model,
    tagger: Option<&'a mut dyn Model>,
    several: Several,
    sets: [Option<usize>; 2],
    folders: Vec<PathBuf>,
    stop: Stop,
    progress: Progress,
}

impl<'a> AtOnce<'a> {
    pub fn new(
        writer: &'a mut dyn Model,
        tagger: Option<&'a mut dyn Model>,
        folders: Vec<PathBuf>,
        progress: Progress,
    ) -> AtOnce<'a> {
        let stop = Stop::new();
        AtOnce {
            writer,
            tagger,
            several: Several::new(folders.len(), stop.clone()),
            sets: [None, None],
            folders,
            stop,
            progress,
        }
    }

    fn at(&self, which: Which) -> usize {
        match (which, &self.tagger) {
            (Which::Tagger, Some(_)) => 1,
            _ => 0,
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

impl Lanes for AtOnce<'_> {
    fn prepare(&mut self, which: Which) -> Result<(), String> {
        let at = self.at(which);
        let folders = self.folders.clone();
        let stop = self.stop.clone();
        let model = self.model(which);
        model.prepare()?;
        let lanes = folders
            .iter()
            .map(|folder| model.lane(folder, &stop))
            .collect::<Result<Vec<_>, _>>()?;
        self.sets[at] = Some(self.several.add(lanes)?);
        Ok(())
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
        self.folders.len()
    }

    fn start(&mut self, which: Which, ticket: u64, prompt: Prompt, limits: Limits) {
        let set = self.sets[self.at(which)].unwrap_or(usize::MAX);
        self.several.start(set, ticket, prompt, limits);
        self.progress.out(self.several.out());
    }

    fn next(&mut self, wait: Option<Duration>) -> Option<Landed> {
        let done = self.several.next(wait)?;
        self.progress.call();
        self.progress.out(self.several.out());
        Some(Landed {
            ticket: done.ticket,
            outcome: done.outcome,
            millis: done.millis,
            why: done.why,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use bilbo_derive::lanes::{Landed, Lanes, Which};
    use bilbo_llm::model::{Cause, Lane, Limits, Model, Outcome, Prompt, Stop, Usage, What};

    use super::AtOnce;
    use crate::console::progress::Progress;

    struct Named(&'static str);

    struct Answering(&'static str);

    impl Lane for Answering {
        fn call(&mut self, _: &Prompt, _: &Limits) -> Outcome {
            Outcome::Answer {
                text: self.0.to_owned(),
                usage: Usage::default(),
                model: None,
            }
        }
    }

    impl Model for Named {
        fn prepare(&mut self) -> Result<(), String> {
            Ok(())
        }

        fn call(&mut self, _: &Prompt, _: &Limits) -> Outcome {
            Outcome::Stopped(Cause::new(What::NotStarted))
        }

        fn id(&self) -> &str {
            self.0
        }

        fn describe(&self) -> Vec<String> {
            Vec::new()
        }

        fn lane(&self, _: &Path, _: &Stop) -> Result<Box<dyn Lane>, String> {
            Ok(Box::new(Answering(self.0)))
        }
    }

    fn prompt() -> Prompt {
        Prompt {
            instruction: String::new(),
            material: String::new(),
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

    fn text_of(landed: &Landed) -> &str {
        match &landed.outcome {
            Outcome::Answer { text, .. } => text,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_call_for_the_tagger_runs_on_the_taggers_lane() {
        let (mut writer, mut tagger) = (Named("the-writer"), Named("the-tagger"));
        let folders: Vec<PathBuf> = vec!["/s/work-1".into(), "/s/work-2".into()];
        let mut lanes = AtOnce::new(&mut writer, Some(&mut tagger), folders, Progress::quiet());
        assert_eq!(lanes.prepare(Which::Writer), Ok(()));
        assert_eq!(lanes.prepare(Which::Tagger), Ok(()));
        assert!(lanes.tagger());
        assert_eq!(lanes.room(), 2);
        assert_eq!(lanes.id(Which::Writer), "the-writer");
        assert_eq!(lanes.id(Which::Tagger), "the-tagger");
        lanes.start(Which::Tagger, 1, prompt(), limits());
        lanes.start(Which::Writer, 2, prompt(), limits());
        let mut landed = [
            lanes.next(None).expect("a landing"),
            lanes.next(None).expect("a landing"),
        ];
        landed.sort_by_key(|landed| landed.ticket);
        assert_eq!(text_of(&landed[0]), "the-tagger");
        assert_eq!(text_of(&landed[1]), "the-writer");
    }
}
