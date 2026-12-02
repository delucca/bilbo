use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use bilbo_llm::model::{Limits, Model, Outcome, Prompt};
use bilbo_search::index::{Extent, Index, IndexError, Stats};
use bilbo_search::position::Position;
use bilbo_store::id::Id;

use crate::console::message::{Message, line};
use crate::console::terminal::{Spinning, Terminal};
use crate::console::text;
use crate::console::view::View;

pub trait Clock {
    fn now(&self) -> Instant;
}

pub struct Wall;

impl Clock for Wall {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saying {
    Words(String),
    Indexing,
    Asking,
}

struct Inside {
    terminal: Option<Rc<dyn Terminal>>,
    view: Option<View>,
    sink: Box<dyn FnMut(&Message)>,
    clock: Box<dyn Clock>,
    pace: Duration,
    wait: Duration,
    began: Instant,
    saying: Option<Saying>,
    chunks: u64,
    calls: u64,
    sent: Option<Instant>,
    last_text: Option<String>,
    spinner: Option<Box<dyn Spinning>>,
    gave_up: bool,
}

impl Drop for Inside {
    fn drop(&mut self) {
        if let Some(spinner) = self.spinner.take() {
            let _ = spinner.stop();
        }
    }
}

#[derive(Clone)]
pub struct Progress {
    inside: Rc<RefCell<Inside>>,
}

fn text_of(inside: &Inside) -> Option<String> {
    Some(match inside.saying.as_ref()? {
        Saying::Words(words) => words.clone(),
        Saying::Indexing if inside.chunks == 0 => "indexing".to_owned(),
        Saying::Indexing => format!(
            "indexing: {}",
            text::count(inside.chunks, "chunk", "chunks")
        ),
        Saying::Asking if inside.calls == 0 => "asking the model".to_owned(),
        Saying::Asking => format!(
            "asking the model: {} made",
            text::count(inside.calls, "call", "calls")
        ),
    })
}

fn start_or_say(inside: &mut Inside, text: &str) {
    if inside.gave_up {
        return;
    }
    if let Some(spinner) = &inside.spinner {
        spinner.say(text);
        return;
    }
    let Some(terminal) = inside.terminal.clone() else {
        return;
    };
    let left = inside
        .wait
        .saturating_sub(inside.clock.now().saturating_duration_since(inside.began));
    match terminal.spin(inside.pace, Some(left), text) {
        Ok(spinner) => inside.spinner = Some(spinner),
        Err(_) => inside.gave_up = true,
    }
}

fn show(inside: &mut Inside) {
    if let Some(text) = text_of(inside) {
        inside.sent = Some(inside.clock.now());
        if inside.spinner.is_some() && inside.last_text.as_deref() == Some(text.as_str()) {
            return;
        }
        inside.last_text = Some(text.clone());
        start_or_say(inside, &text);
    }
}

fn show_counted(inside: &mut Inside) {
    let now = inside.clock.now();
    let due = inside
        .sent
        .is_none_or(|sent| now.saturating_duration_since(sent) >= inside.pace);
    if due {
        show(inside);
    }
}

impl Progress {
    pub fn new(
        terminal: Option<Rc<dyn Terminal>>,
        sink: Box<dyn FnMut(&Message)>,
        pace: Duration,
        wait: Duration,
        clock: Box<dyn Clock>,
    ) -> Progress {
        let began = clock.now();
        let view = terminal.as_ref().map(|terminal| terminal.view());
        Progress {
            inside: Rc::new(RefCell::new(Inside {
                terminal,
                view,
                sink,
                clock,
                pace,
                wait,
                began,
                saying: None,
                chunks: 0,
                calls: 0,
                sent: None,
                last_text: None,
                spinner: None,
                gave_up: false,
            })),
        }
    }

    pub fn quiet() -> Progress {
        Progress::new(
            None,
            Box::new(|_| {}),
            Duration::ZERO,
            Duration::ZERO,
            Box::new(Wall),
        )
    }

    pub fn phase(&self, words: &str) {
        let mut inside = self.inside.borrow_mut();
        inside.saying = Some(Saying::Words(words.to_owned()));
        show(&mut inside);
    }

    pub fn phase_at(&self, words: &str, path: &Path) {
        let shown = {
            let inside = self.inside.borrow();
            inside.view.as_ref().map_or_else(
                || path.display().to_string(),
                |view| line(view, &text::home_path(&path.to_string_lossy(), view.home)),
            )
        };
        self.phase(&format!("{words} {shown}"));
    }

    pub fn indexing(&self) {
        let mut inside = self.inside.borrow_mut();
        inside.chunks = 0;
        inside.saying = Some(Saying::Indexing);
        show(&mut inside);
    }

    pub fn asking(&self) {
        let mut inside = self.inside.borrow_mut();
        inside.saying = Some(Saying::Asking);
        show(&mut inside);
    }

    pub fn chunk(&self) {
        let mut inside = self.inside.borrow_mut();
        inside.chunks += 1;
        if inside.saying == Some(Saying::Indexing) {
            show_counted(&mut inside);
        }
    }

    pub fn call(&self) {
        let mut inside = self.inside.borrow_mut();
        inside.calls += 1;
        if inside.saying == Some(Saying::Asking) {
            show_counted(&mut inside);
        }
    }

    pub fn saying(&self) -> Option<Saying> {
        self.inside.borrow().saying.clone()
    }

    pub fn say_again(&self, before: Option<Saying>) {
        let mut inside = self.inside.borrow_mut();
        inside.saying = before;
        show(&mut inside);
    }

    pub fn said(&self, message: &Message) {
        let mut inside = self.inside.borrow_mut();
        if let Some(spinner) = inside.spinner.take() {
            let _ = spinner.stop();
        }
        (inside.sink)(message);
        if let Some(text) = text_of(&inside) {
            start_or_say(&mut inside, &text);
        }
    }

    pub fn finish(&self) {
        let mut inside = self.inside.borrow_mut();
        if let Some(spinner) = inside.spinner.take() {
            let _ = spinner.stop();
        }
        inside.gave_up = true;
    }
}

pub struct CountedIndex {
    pub inner: Box<dyn Index>,
    pub progress: Progress,
}

impl Index for CountedIndex {
    fn position(&mut self) -> Result<Option<Position>, IndexError> {
        self.inner.position()
    }

    fn clear(&mut self) -> Result<(), IndexError> {
        self.inner.clear()
    }

    fn add(&mut self, doc: &bilbo_search::index::Doc<'_>) -> Result<(), IndexError> {
        let added = self.inner.add(doc);
        if added.is_ok() {
            self.progress.chunk();
        }
        added
    }

    fn commit(&mut self, position: &Position) -> Result<Stats, IndexError> {
        self.inner.commit(position)
    }

    fn extents(&mut self, entry: Id) -> Result<Vec<Extent>, IndexError> {
        self.inner.extents(entry)
    }

    fn delete(&mut self, entry: Id, from: u64) -> Result<(), IndexError> {
        self.inner.delete(entry, from)
    }

    fn rollback(&mut self) {
        self.inner.rollback();
    }
}

pub struct CountedModel {
    pub inner: Box<dyn Model>,
    pub progress: Progress,
}

impl Model for CountedModel {
    fn prepare(&mut self) -> Result<(), String> {
        self.inner.prepare()
    }

    fn call(&mut self, prompt: &Prompt, limits: &Limits) -> Outcome {
        let answer = self.inner.call(prompt, limits);
        self.progress.call();
        answer
    }

    fn id(&self) -> &str {
        self.inner.id()
    }

    fn describe(&self) -> Vec<String> {
        self.inner.describe()
    }

    fn why(&self) -> Option<&str> {
        self.inner.why()
    }

    fn bound(&self) -> Result<(), String> {
        self.inner.bound()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::io;
    use std::path::Path;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use super::{Clock, Progress, Saying};
    use crate::console::message::Message;
    use crate::console::terminal::{Frame, Session, Spinning, Terminal};
    use crate::console::view::View;

    type Log = Rc<RefCell<Vec<String>>>;

    struct Hand(Rc<Cell<Instant>>);

    impl Clock for Hand {
        fn now(&self) -> Instant {
            self.0.get()
        }
    }

    struct Turning(Log);

    impl Spinning for Turning {
        fn say(&self, text: &str) {
            self.0.borrow_mut().push(format!("say {text}"));
        }
        fn stop(self: Box<Self>) -> io::Result<()> {
            self.0.borrow_mut().push("stop".to_owned());
            Ok(())
        }
    }

    struct Floor {
        log: Log,
        fails: Cell<bool>,
    }

    impl Terminal for Floor {
        fn open(&self, _: Duration) -> io::Result<Box<dyn Session>> {
            Err(io::Error::other("no session"))
        }
        fn print(&self, _: &[String]) -> io::Result<()> {
            Ok(())
        }
        fn spin(
            &self,
            every: Duration,
            wait: Option<Duration>,
            text: &str,
        ) -> io::Result<Box<dyn Spinning>> {
            if self.fails.get() {
                self.log.borrow_mut().push("spin fails".to_owned());
                return Err(io::Error::other("no spinner"));
            }
            self.log.borrow_mut().push(format!(
                "spin {}ms after {}ms: {text}",
                every.as_millis(),
                wait.map_or(0, |wait| wait.as_millis())
            ));
            Ok(Box::new(Turning(Rc::clone(&self.log))))
        }
        fn view(&self) -> View {
            View {
                paint: false,
                home: Some("/home/me"),
                ..View::HUMAN
            }
        }
    }

    fn made(fails: bool) -> (Progress, Log, Rc<Cell<Instant>>) {
        let log: Log = Rc::default();
        let now = Rc::new(Cell::new(Instant::now()));
        let said = Rc::clone(&log);
        let progress = Progress::new(
            Some(Rc::new(Floor {
                log: Rc::clone(&log),
                fails: Cell::new(fails),
            })),
            Box::new(move |message: &Message| {
                said.borrow_mut().push(format!("said {}", message.text));
            }),
            Duration::from_millis(100),
            Duration::from_millis(500),
            Box::new(Hand(Rc::clone(&now))),
        );
        (progress, log, now)
    }

    fn later(now: &Rc<Cell<Instant>>, millis: u64) {
        now.set(now.get() + Duration::from_millis(millis));
    }

    #[test]
    fn nothing_is_drawn_without_a_terminal_and_a_notice_still_reaches_its_sink() {
        let log: Log = Rc::default();
        let said = Rc::clone(&log);
        let progress = Progress::new(
            None,
            Box::new(move |message: &Message| said.borrow_mut().push(message.text.clone())),
            Duration::from_millis(100),
            Duration::ZERO,
            Box::new(super::Wall),
        );
        progress.phase("planning");
        progress.indexing();
        progress.chunk();
        progress.asking();
        progress.call();
        progress.said(&Message::warning("a notice"));
        progress.finish();
        assert_eq!(*log.borrow(), ["a notice"]);
    }

    #[test]
    fn a_notice_said_while_it_spins_stops_the_spinner_first_and_starts_it_again() {
        let (progress, log, now) = made(false);
        progress.phase("keeping 2 files");
        later(&now, 700);
        progress.said(&Message::warning("refused a.md"));
        assert_eq!(
            *log.borrow(),
            [
                "spin 100ms after 500ms: keeping 2 files",
                "stop",
                "said refused a.md",
                "spin 100ms after 0ms: keeping 2 files",
            ]
        );
        let (early, early_log, _) = made(false);
        early.said(&Message::warning("before any phase"));
        assert_eq!(*early_log.borrow(), ["said before any phase"]);
    }

    #[test]
    fn a_count_is_sent_at_most_once_a_pace() {
        let (progress, log, now) = made(false);
        progress.indexing();
        for _ in 0..1000 {
            progress.chunk();
            later(&now, 0);
        }
        assert_eq!(
            *log.borrow(),
            ["spin 100ms after 500ms: indexing"],
            "no count within the first pace"
        );
        later(&now, 100);
        progress.chunk();
        assert_eq!(
            log.borrow().last().map(String::as_str),
            Some("say indexing: 1,001 chunks"),
            "one more after the pace: the latest count"
        );
        assert_eq!(log.borrow().len(), 2);
    }

    #[test]
    fn the_wait_is_handed_to_the_terminal_and_what_is_left_of_it_after_a_notice() {
        let (progress, log, now) = made(false);
        progress.phase("planning");
        assert_eq!(log.borrow()[0], "spin 100ms after 500ms: planning");
        let (again, again_log, again_now) = made(false);
        again.said(&Message::warning("a notice before the spinner"));
        later(&again_now, 200);
        again.phase("planning");
        assert_eq!(again_log.borrow()[1], "spin 100ms after 300ms: planning");
        let _ = now;
    }

    #[test]
    fn a_notice_is_said_also_when_the_spinner_cannot_start_again() {
        let log: Log = Rc::default();
        let now = Rc::new(Cell::new(Instant::now()));
        let said = Rc::clone(&log);
        let floor = Rc::new(Floor {
            log: Rc::clone(&log),
            fails: Cell::new(false),
        });
        let progress = Progress::new(
            Some(floor.clone()),
            Box::new(move |message: &Message| {
                said.borrow_mut().push(format!("said {}", message.text));
            }),
            Duration::from_millis(100),
            Duration::from_millis(500),
            Box::new(Hand(Rc::clone(&now))),
        );
        progress.phase("planning");
        floor.fails.set(true);
        progress.said(&Message::warning("still said"));
        progress.phase("asking the model");
        progress.said(&Message::warning("said again"));
        assert_eq!(
            *log.borrow(),
            [
                "spin 100ms after 500ms: planning",
                "stop",
                "said still said",
                "spin fails",
                "said said again",
            ],
            "the sink got each message once and progress went on with no spinner"
        );
    }

    #[test]
    fn progress_that_ends_or_is_dropped_stops_its_spinner() {
        let (progress, log, _) = made(false);
        progress.phase("planning");
        progress.finish();
        drop(progress);
        assert_eq!(
            log.borrow().iter().filter(|call| *call == "stop").count(),
            1
        );
        let (dropped, log, _) = made(false);
        dropped.phase("planning");
        drop(dropped);
        assert_eq!(
            log.borrow().iter().filter(|call| *call == "stop").count(),
            1
        );
    }

    struct Answering(Vec<bilbo_llm::model::Outcome>);

    impl bilbo_llm::model::Model for Answering {
        fn prepare(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn call(
            &mut self,
            _: &bilbo_llm::model::Prompt,
            _: &bilbo_llm::model::Limits,
        ) -> bilbo_llm::model::Outcome {
            self.0.remove(0)
        }
        fn id(&self) -> &str {
            "a-model"
        }
        fn describe(&self) -> Vec<String> {
            Vec::new()
        }
    }

    #[test]
    fn only_a_model_call_that_returned_is_counted() {
        use bilbo_llm::model::{Cause, Limits, Model, Outcome, Prompt, Usage, What};
        let (progress, log, now) = made(false);
        progress.asking();
        let prompt = Prompt {
            instruction: String::new(),
            material: String::new(),
        };
        let limits = Limits {
            answer_tokens: 1,
            timeout: Duration::from_secs(1),
            response: 1,
            poll: Duration::from_millis(1),
        };
        let answer = || Outcome::Answer {
            text: "notes".to_owned(),
            usage: Usage::default(),
            model: None,
        };
        let failed = Outcome::Failed {
            cause: Cause::new(What::ServerError),
            usage: Usage::default(),
        };
        let mut writer = super::CountedModel {
            inner: Box::new(Answering(vec![answer(), failed, answer()])),
            progress: progress.clone(),
        };
        let mut tagger = super::CountedModel {
            inner: Box::new(Answering(vec![answer()])),
            progress: progress.clone(),
        };
        assert_eq!(
            log.borrow().last().map(String::as_str),
            Some("spin 100ms after 500ms: asking the model")
        );
        for _ in 0..3 {
            let _ = writer.call(&prompt, &limits);
            later(&now, 100);
        }
        let _ = tagger.call(&prompt, &limits);
        assert_eq!(
            log.borrow().last().map(String::as_str),
            Some("say asking the model: 4 calls made"),
            "a failed call that was tried again is a call, and so is the tagger's"
        );
        assert_eq!((writer.id(), writer.bound()), ("a-model", Ok(())));
    }

    #[test]
    fn the_count_of_chunks_starts_again_and_the_count_of_calls_does_not() {
        let (progress, log, now) = made(false);
        progress.indexing();
        later(&now, 100);
        progress.chunk();
        progress.indexing();
        later(&now, 100);
        progress.chunk();
        assert_eq!(
            log.borrow().last().map(String::as_str),
            Some("say indexing: 1 chunk")
        );
        progress.asking();
        progress.call();
        later(&now, 100);
        progress.call();
        progress.phase("writing what came back");
        progress.asking();
        later(&now, 100);
        progress.call();
        assert_eq!(
            log.borrow().last().map(String::as_str),
            Some("say asking the model: 3 calls made"),
            "one rising count across the phases"
        );
    }

    #[test]
    fn a_path_in_a_phase_is_shortened_at_the_home_and_a_phase_comes_back() {
        let (progress, log, _) = made(false);
        progress.phase_at("looking for files under", Path::new("/home/me/notes/a b"));
        progress.indexing();
        let before = progress.saying();
        progress.phase("keeping 1 file");
        progress.say_again(before);
        assert_eq!(
            *log.borrow(),
            [
                "spin 100ms after 500ms: looking for files under ~/notes/a b",
                "say indexing",
                "say keeping 1 file",
                "say indexing",
            ]
        );
        assert_eq!(progress.saying(), Some(Saying::Indexing));
        let _ = Frame::default();
    }
}
