use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bilbo_llm::model::{Lane, Limits, Model, Outcome, Prompt, Stop};
use bilbo_search::index::{Extent, Index, IndexError, Stats};
use bilbo_search::position::Position;
use bilbo_store::id::Id;

use crate::console::message::{Message, line};
use crate::console::terminal::{Spinning, Start, Terminal};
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

pub type Sink = Box<dyn FnMut(&Message)>;

struct Shared {
    chunks: AtomicU64,
    calls: AtomicU64,
    out: AtomicU64,
    told: AtomicBool,
    saying: Mutex<Option<Saying>>,
}

impl Shared {
    fn text(&self) -> Option<String> {
        let saying = self.saying.lock().ok()?.clone()?;
        let (chunks, calls) = (
            self.chunks.load(Ordering::Relaxed),
            self.calls.load(Ordering::Relaxed),
        );
        let (told, out) = (
            self.told.load(Ordering::Relaxed),
            self.out.load(Ordering::Relaxed),
        );
        Some(match saying {
            Saying::Words(words) => words,
            Saying::Indexing if chunks == 0 => "indexing".to_owned(),
            Saying::Indexing => format!("indexing: {}", text::count(chunks, "chunk", "chunks")),
            Saying::Asking if told && calls == 0 => format!("asking the model: {out} out"),
            Saying::Asking if told => format!(
                "asking the model: {} made, {out} out",
                text::count(calls, "call", "calls")
            ),
            Saying::Asking if calls == 0 => "asking the model".to_owned(),
            Saying::Asking => format!(
                "asking the model: {} made",
                text::count(calls, "call", "calls")
            ),
        })
    }

    fn say(&self, saying: Option<Saying>) {
        if let Ok(mut held) = self.saying.lock() {
            *held = saying;
        }
    }

    fn saying(&self) -> Option<Saying> {
        self.saying.lock().ok().and_then(|held| held.clone())
    }
}

struct Inside {
    terminal: Option<Rc<dyn Terminal>>,
    view: Option<View>,
    sink: Option<Sink>,
    clock: Box<dyn Clock>,
    pace: Duration,
    wait: Duration,
    began: Instant,
    armed: bool,
    shared: Arc<Shared>,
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

fn drawing(inside: &Inside) -> bool {
    inside.terminal.is_some() && inside.armed && !inside.gave_up
}

fn start_or_say(inside: &mut Inside, text: &str) {
    if inside.gave_up || !inside.armed {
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
    match terminal.spin(inside.pace, Start::After(left), text) {
        Ok(spinner) => {
            let shared = Arc::clone(&inside.shared);
            spinner.follow(Arc::new(move || shared.text().unwrap_or_default()));
            inside.spinner = Some(spinner);
        }
        Err(_) => inside.gave_up = true,
    }
}

fn show(inside: &mut Inside) {
    if !drawing(inside) {
        return;
    }
    if let Some(text) = inside.shared.text() {
        if inside.spinner.is_some() && inside.last_text.as_deref() == Some(text.as_str()) {
            return;
        }
        inside.last_text = Some(text.clone());
        start_or_say(inside, &text);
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
        let progress = Progress::waiting(terminal, sink, pace, wait, clock);
        progress.begin();
        progress
    }

    pub fn waiting(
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
                sink: Some(sink),
                clock,
                pace,
                wait,
                began,
                armed: false,
                shared: Arc::new(Shared {
                    chunks: AtomicU64::new(0),
                    calls: AtomicU64::new(0),
                    out: AtomicU64::new(0),
                    told: AtomicBool::new(false),
                    saying: Mutex::new(None),
                }),
                last_text: None,
                spinner: None,
                gave_up: false,
            })),
        }
    }

    pub fn quiet_into(sink: Box<dyn FnMut(&Message)>) -> Progress {
        Progress::waiting(None, sink, Duration::ZERO, Duration::ZERO, Box::new(Wall))
    }

    pub fn quiet() -> Progress {
        Progress::quiet_into(Box::new(|_| {}))
    }

    pub fn begin(&self) {
        let mut inside = self.inside.borrow_mut();
        if inside.armed {
            return;
        }
        inside.began = inside.clock.now();
        inside.armed = true;
        show(&mut inside);
    }

    pub fn phase(&self, words: impl FnOnce() -> String) {
        let mut inside = self.inside.borrow_mut();
        if !drawing(&inside) {
            return;
        }
        inside.shared.say(Some(Saying::Words(words())));
        show(&mut inside);
    }

    pub fn phase_at(&self, words: &str, path: &Path) {
        let shown = {
            let inside = self.inside.borrow();
            if !drawing(&inside) {
                return;
            }
            inside.view.as_ref().map_or_else(
                || path.display().to_string(),
                |view| line(view, &text::home_path(&path.to_string_lossy(), view.home)),
            )
        };
        self.phase(|| format!("{words} {shown}"));
    }

    pub fn indexing(&self) {
        let mut inside = self.inside.borrow_mut();
        if !drawing(&inside) {
            return;
        }
        inside.shared.chunks.store(0, Ordering::Relaxed);
        inside.shared.say(Some(Saying::Indexing));
        show(&mut inside);
    }

    pub fn asking(&self) {
        let mut inside = self.inside.borrow_mut();
        if !drawing(&inside) {
            return;
        }
        inside.shared.say(Some(Saying::Asking));
        show(&mut inside);
    }

    pub fn chunk(&self) {
        let inside = self.inside.borrow();
        if drawing(&inside) {
            inside.shared.chunks.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn call(&self) {
        let inside = self.inside.borrow();
        if drawing(&inside) {
            inside.shared.calls.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn out(&self, calls: usize) {
        let inside = self.inside.borrow();
        if drawing(&inside) {
            inside
                .shared
                .out
                .store(u64::try_from(calls).unwrap_or(u64::MAX), Ordering::Relaxed);
            inside.shared.told.store(true, Ordering::Relaxed);
        }
    }

    pub fn saying(&self) -> Option<Saying> {
        let inside = self.inside.borrow();
        if !drawing(&inside) {
            return None;
        }
        inside.shared.saying()
    }

    pub fn say_again(&self, before: Option<Saying>) {
        let mut inside = self.inside.borrow_mut();
        if !drawing(&inside) {
            return;
        }
        inside.shared.say(before);
        show(&mut inside);
    }

    pub fn said(&self, message: &Message) {
        let mut inside = self.inside.borrow_mut();
        stopped(&mut inside);
        if let Some(sink) = inside.sink.as_mut() {
            sink(message);
        }
        if drawing(&inside)
            && let Some(text) = inside.shared.text()
        {
            start_or_say(&mut inside, &text);
        }
    }

    pub fn finish(&self) -> Sink {
        let mut inside = self.inside.borrow_mut();
        stopped(&mut inside);
        inside.gave_up = true;
        inside.sink.take().unwrap_or_else(|| Box::new(|_| {}))
    }
}

fn stopped(inside: &mut Inside) {
    if let Some(spinner) = inside.spinner.take()
        && spinner.stop().is_err()
    {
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

    fn lane(&self, work: &Path, stop: &Stop) -> Result<Box<dyn Lane>, String> {
        self.inner.lane(work, stop)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::{Cell, RefCell};
    use std::io;
    use std::path::Path;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use super::{Clock, Progress, Saying};
    use crate::console::message::Message;
    use crate::console::terminal::{Frame, Session, Spinning, Start, Terminal};
    use crate::console::view::View;

    pub(crate) type Log = Rc<RefCell<Vec<String>>>;

    thread_local! {
        static SOURCE: RefCell<Option<crate::console::terminal::Source>> = const { RefCell::new(None) };
    }

    fn shown() -> String {
        SOURCE.with(|held| {
            held.borrow()
                .as_ref()
                .map(|source| source())
                .unwrap_or_default()
        })
    }

    struct Hand(Rc<Cell<Instant>>);

    impl Clock for Hand {
        fn now(&self) -> Instant {
            self.0.get()
        }
    }

    struct Turning(Log, bool);

    impl Spinning for Turning {
        fn say(&self, text: &str) {
            self.0.borrow_mut().push(format!("say {text}"));
        }
        fn follow(&self, source: crate::console::terminal::Source) {
            SOURCE.with(|held| *held.borrow_mut() = Some(source));
        }
        fn stop(self: Box<Self>) -> io::Result<()> {
            self.0.borrow_mut().push("stop".to_owned());
            if self.1 {
                return Err(io::Error::from_raw_os_error(5));
            }
            Ok(())
        }
    }

    struct Floor {
        log: Log,
        fails: Cell<bool>,
        breaks_on_stop: Cell<bool>,
    }

    impl Terminal for Floor {
        fn open(&self, _: Duration) -> io::Result<Box<dyn Session>> {
            Err(io::Error::other("no session"))
        }
        fn print(&self, _: &[String]) -> io::Result<()> {
            Ok(())
        }
        fn spin(&self, every: Duration, start: Start, text: &str) -> io::Result<Box<dyn Spinning>> {
            if self.fails.get() {
                self.log.borrow_mut().push("spin fails".to_owned());
                return Err(io::Error::other("no spinner"));
            }
            self.log.borrow_mut().push(format!(
                "spin {}ms after {}ms: {text}",
                every.as_millis(),
                match start {
                    Start::Now => 0,
                    Start::After(wait) => wait.as_millis(),
                }
            ));
            Ok(Box::new(Turning(
                Rc::clone(&self.log),
                self.breaks_on_stop.get(),
            )))
        }
        fn view(&self) -> View {
            View {
                paint: false,
                home: Some("/home/me"),
                ..View::HUMAN
            }
        }
    }

    pub(crate) fn made(fails: bool) -> (Progress, Log, Rc<Cell<Instant>>) {
        let log: Log = Rc::default();
        let now = Rc::new(Cell::new(Instant::now()));
        let said = Rc::clone(&log);
        let progress = Progress::new(
            Some(Rc::new(Floor {
                log: Rc::clone(&log),
                fails: Cell::new(fails),
                breaks_on_stop: Cell::new(false),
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
        progress.phase(|| "planning".to_owned());
        progress.indexing();
        progress.chunk();
        progress.asking();
        progress.call();
        progress.said(&Message::warning("a notice"));
        let _ = progress.finish();
        assert_eq!(*log.borrow(), ["a notice"]);
    }

    #[test]
    fn a_notice_said_while_it_spins_stops_the_spinner_first_and_starts_it_again() {
        let (progress, log, now) = made(false);
        progress.phase(|| "keeping 2 files".to_owned());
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
        use std::time::Duration;

        use crate::console::terminal::{Spin, frame_due, spinner_turn};
        let (progress, log, now) = made(false);
        progress.indexing();
        assert_eq!(*log.borrow(), ["spin 100ms after 500ms: indexing"]);
        let start = now.get();
        let pace = Duration::from_millis(100);
        let wait_end = start + Duration::from_millis(500);
        let samples = Cell::new(0);
        let tick = |at: u64| {
            let source = SOURCE.with(|held| held.borrow().clone()).expect("a source");
            frame_due(
                spinner_turn(start + Duration::from_millis(at), wait_end, pace),
                || false,
                || {
                    samples.set(samples.get() + 1);
                    source()
                },
            )
        };
        for _ in 0..1000 {
            progress.chunk();
        }
        assert_eq!(tick(499), Spin::Waiting);
        assert_eq!(samples.get(), 0, "no sample before the wait ends");
        assert_eq!(tick(500), Spin::Due("indexing: 1,000 chunks".to_owned()));
        for _ in 0..500 {
            progress.chunk();
        }
        assert_eq!(tick(600), Spin::Due("indexing: 1,500 chunks".to_owned()));
        assert_eq!(
            tick(700),
            Spin::Due("indexing: 1,500 chunks".to_owned()),
            "the last count is drawn again when no later event comes"
        );
        assert_eq!(samples.get(), 3, "one sample a tick, never one a chunk");
        assert_eq!(
            *log.borrow(),
            ["spin 100ms after 500ms: indexing"],
            "no text goes to the terminal for a count"
        );
    }

    #[test]
    fn the_wait_is_handed_to_the_terminal_and_what_is_left_of_it_after_a_notice() {
        let (progress, log, now) = made(false);
        progress.phase(|| "planning".to_owned());
        assert_eq!(*log.borrow(), ["spin 100ms after 500ms: planning"]);
        later(&now, 200);
        progress.said(&Message::warning("a notice in the wait"));
        assert_eq!(
            *log.borrow(),
            [
                "spin 100ms after 500ms: planning",
                "stop",
                "said a notice in the wait",
                "spin 100ms after 300ms: planning",
            ]
        );
    }

    #[test]
    fn a_notice_is_said_also_when_the_spinner_cannot_start_again() {
        let log: Log = Rc::default();
        let now = Rc::new(Cell::new(Instant::now()));
        let said = Rc::clone(&log);
        let floor = Rc::new(Floor {
            log: Rc::clone(&log),
            fails: Cell::new(false),
            breaks_on_stop: Cell::new(false),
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
        progress.phase(|| "planning".to_owned());
        floor.fails.set(true);
        progress.said(&Message::warning("still said"));
        progress.phase(|| "asking the model".to_owned());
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
        progress.phase(|| "planning".to_owned());
        let _ = progress.finish();
        drop(progress);
        assert_eq!(
            log.borrow().iter().filter(|call| *call == "stop").count(),
            1
        );
        let (dropped, log, _) = made(false);
        dropped.phase(|| "planning".to_owned());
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
        fn lane(
            &self,
            _: &Path,
            _: &bilbo_llm::model::Stop,
        ) -> Result<Box<dyn bilbo_llm::model::Lane>, String> {
            Err("no lane".to_owned())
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
            shown(),
            "asking the model: 4 calls made",
            "a failed call that was tried again is a call, and so is the tagger's"
        );
        assert_eq!((writer.id(), writer.bound()), ("a-model", Ok(())));
    }

    #[test]
    fn a_model_that_is_prepared_or_checked_is_no_call() {
        use bilbo_llm::model::Model;
        let (progress, log, _) = made(false);
        progress.asking();
        let before = log.borrow().len();
        let mut model = super::CountedModel {
            inner: Box::new(Answering(Vec::new())),
            progress: progress.clone(),
        };
        assert_eq!(model.prepare(), Ok(()));
        assert_eq!(model.bound(), Ok(()));
        assert_eq!(log.borrow().len(), before);
    }

    #[test]
    fn a_progress_waits_until_it_begins_and_the_wait_counts_from_there() {
        let log: Log = Rc::default();
        let now = Rc::new(Cell::new(Instant::now()));
        let progress = Progress::waiting(
            Some(Rc::new(Floor {
                log: Rc::clone(&log),
                fails: Cell::new(false),
                breaks_on_stop: Cell::new(false),
            })),
            Box::new(|_| {}),
            Duration::from_millis(100),
            Duration::from_millis(500),
            Box::new(Hand(Rc::clone(&now))),
        );
        progress.indexing();
        progress.chunk();
        later(&now, 4000);
        assert!(log.borrow().is_empty(), "nothing is drawn before it begins");
        progress.begin();
        later(&now, 100);
        progress.phase(|| "looking for files under ~/vault".to_owned());
        assert_eq!(
            *log.borrow(),
            ["spin 100ms after 400ms: looking for files under ~/vault"],
            "nothing said before it began is kept, and the wait counts from there"
        );
    }

    #[test]
    fn a_run_gives_its_sink_back_and_a_spinner_that_failed_is_not_started_again() {
        let log: Log = Rc::default();
        let now = Rc::new(Cell::new(Instant::now()));
        let said = Rc::clone(&log);
        let progress = Progress::new(
            Some(Rc::new(Floor {
                log: Rc::clone(&log),
                fails: Cell::new(false),
                breaks_on_stop: Cell::new(true),
            })),
            Box::new(move |message: &Message| {
                said.borrow_mut().push(format!("said {}", message.text));
            }),
            Duration::from_millis(100),
            Duration::ZERO,
            Box::new(Hand(Rc::clone(&now))),
        );
        progress.phase(|| "planning".to_owned());
        progress.said(&Message::warning("one"));
        progress.phase(|| "planning again".to_owned());
        progress.said(&Message::warning("two"));
        assert_eq!(
            *log.borrow(),
            [
                "spin 100ms after 0ms: planning",
                "stop",
                "said one",
                "said two",
            ],
            "one display failure ends the drawing: no erase and no second attempt"
        );
        let mut sink = progress.finish();
        sink(&Message::warning("after"));
        assert_eq!(log.borrow().last().map(String::as_str), Some("said after"));
        progress.said(&Message::warning("lost"));
        assert_eq!(log.borrow().len(), 5, "the run no longer holds the sink");
    }

    #[test]
    fn a_progress_that_has_not_begun_formats_nothing_though_it_holds_a_terminal() {
        let log: Log = Rc::default();
        let progress = Progress::waiting(
            Some(Rc::new(Floor {
                log: Rc::clone(&log),
                fails: Cell::new(false),
                breaks_on_stop: Cell::new(false),
            })),
            Box::new(|_| {}),
            Duration::from_millis(100),
            Duration::from_millis(500),
            Box::new(super::Wall),
        );
        progress.phase(|| panic!("a phase text was built before the progress began"));
        progress.phase_at("looking for files under", Path::new("/a"));
        progress.indexing();
        progress.chunk();
        progress.asking();
        progress.call();
        assert_eq!(progress.saying(), None);
        assert!(log.borrow().is_empty(), "{:?}", log.borrow());
    }

    #[test]
    fn a_progress_with_no_terminal_formats_nothing_it_would_draw() {
        for progress in [Progress::quiet(), Progress::quiet_into(Box::new(|_| {}))] {
            progress.phase(|| panic!("a phase's words were built for no terminal"));
            progress.indexing();
            progress.asking();
            for _ in 0..1000 {
                progress.chunk();
                progress.call();
            }
            progress.phase_at("looking", Path::new("/a"));
            assert_eq!(progress.saying(), None);
            progress.say_again(Some(Saying::Indexing));
            assert_eq!(progress.saying(), None);
        }
    }

    #[test]
    fn a_finish_says_its_own_phases_and_gives_the_phase_back() {
        let (progress, log, _) = made(false);
        progress.phase(|| "writing what an earlier run left".to_owned());
        let finish_before = progress.saying();
        progress.indexing();
        let close_before = progress.saying();
        progress.phase(|| "looking for files in 1 follow".to_owned());
        progress.phase(|| "keeping 2 files".to_owned());
        progress.indexing();
        progress.say_again(close_before);
        progress.say_again(finish_before);
        assert_eq!(
            *log.borrow(),
            [
                "spin 100ms after 500ms: writing what an earlier run left",
                "say indexing",
                "say looking for files in 1 follow",
                "say keeping 2 files",
                "say indexing",
                "say writing what an earlier run left",
            ],
            "the inner level gives back what the index update said, the outer the phase before the finish"
        );
    }

    #[test]
    fn the_count_of_chunks_starts_again_and_the_count_of_calls_does_not() {
        let (progress, _, now) = made(false);
        progress.indexing();
        later(&now, 100);
        progress.chunk();
        progress.indexing();
        later(&now, 100);
        progress.chunk();
        assert_eq!(shown(), "indexing: 1 chunk");
        progress.asking();
        progress.call();
        later(&now, 100);
        progress.call();
        progress.phase(|| "writing what came back".to_owned());
        progress.asking();
        later(&now, 100);
        progress.call();
        assert_eq!(
            shown(),
            "asking the model: 3 calls made",
            "one rising count across the phases"
        );
    }

    #[test]
    fn the_asking_line_says_how_many_calls_are_out_once_it_was_told() {
        let (progress, _, now) = made(false);
        progress.asking();
        later(&now, 100);
        progress.out(2);
        assert_eq!(shown(), "asking the model: 2 out");
        progress.call();
        assert_eq!(shown(), "asking the model: 1 call made, 2 out");
        progress.out(0);
        assert_eq!(shown(), "asking the model: 1 call made, 0 out");
    }

    #[test]
    fn a_path_in_a_phase_is_shortened_at_the_home_and_a_phase_comes_back() {
        let (progress, log, _) = made(false);
        progress.phase_at("looking for files under", Path::new("/home/me/notes/a b"));
        progress.indexing();
        let before = progress.saying();
        progress.phase(|| "keeping 1 file".to_owned());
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
