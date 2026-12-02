use std::collections::VecDeque;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::ops::Range;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::termios::{
    InputModes, LocalModes, OptionalActions, OutputModes, QueueSelector, SpecialCodeIndex, Termios,
    tcflush, tcgetattr, tcgetwinsize, tcsetattr,
};

use crate::console::frame;
use crate::console::keys::{Decoder, Key, Wait};
use crate::console::message::sanitize;
use crate::console::outcome::Failure;
use crate::console::theme::{
    ERASE_DOWN, ERASE_LINE, HIDE_CURSOR, LINE_START, SHOW_CURSOR, Style, WRAP_OFF, WRAP_ON, paint,
    spinner_mark, up,
};
use crate::console::view::View;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Key(Key),
    Wake,
    End,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub row: usize,
    pub before: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Frame {
    pub history: Vec<Vec<String>>,
    pub open: Vec<String>,
    pub cursor: Option<Cursor>,
    pub marked: Option<usize>,
    pub focus: Range<usize>,
}

#[derive(Clone)]
pub struct Waker(Arc<dyn Fn() + Send + Sync>);

impl Waker {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Waker {
        Waker(Arc::new(wake))
    }

    pub fn wake(&self) {
        (self.0)();
    }
}

pub trait Session: Send {
    fn next(&mut self) -> io::Result<Input>;
    fn draw(&mut self, frame: &Frame) -> io::Result<()>;
    fn waker(&self) -> Waker;
    fn pending(&mut self, _waiting: bool) {}
    fn hung_up(&self) -> bool {
        false
    }
    fn close(&mut self) -> io::Result<()>;
}

pub type Source = Arc<dyn Fn() -> String + Send + Sync>;

pub trait Spinning {
    fn say(&self, text: &str);
    fn follow(&self, _source: Source) {}
    fn stop(self: Box<Self>) -> io::Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Now,
    After(Duration),
}

pub trait Terminal {
    fn open(&self, escape: Duration) -> io::Result<Box<dyn Session>>;
    fn print(&self, lines: &[String]) -> io::Result<()>;
    fn spin(&self, every: Duration, start: Start, text: &str) -> io::Result<Box<dyn Spinning>>;
    fn view(&self) -> View;
}

pub fn not_back(error: &io::Error) -> String {
    format!(
        "the terminal could not be put back as it was: {}; run stty sane",
        bilbo_settings::fault::words(error)
    )
}

pub fn failure(error: &io::Error) -> Failure {
    Failure::Refused(sanitize(&bilbo_settings::fault::words(error)))
}

pub fn is_persons(
    input: Option<u64>,
    output: Option<u64>,
    agent: bool,
    term: Option<&OsStr>,
) -> bool {
    let draws = term.is_some_and(|term| !term.is_empty() && term != "dumb");
    !agent && draws && input.is_some() && input == output
}

#[derive(Debug, Default)]
pub struct Escape {
    deadline: Option<Instant>,
}

impl Escape {
    pub fn after_read(&mut self, lone: bool, at: Instant, wait: Duration) {
        self.deadline = lone.then_some(at + wait);
    }

    pub fn clear(&mut self) {
        self.deadline = None;
    }

    pub fn read(
        &mut self,
        decoder: &mut Decoder,
        bytes: &[u8],
        at: Instant,
        wait: Duration,
    ) -> Vec<Key> {
        let keys = decoder.feed(bytes);
        self.after_read(decoder.wait() == Wait::Esc, at, wait);
        keys
    }

    pub fn left(&self, at: Instant) -> Option<Duration> {
        self.deadline
            .map(|deadline| deadline.saturating_duration_since(at))
    }
}

pub fn flushes_lone_esc(deadline_passed: bool, readable: bool) -> bool {
    deadline_passed && !readable
}

pub type Opener = Box<dyn Fn() -> io::Result<(OwnedFd, OwnedFd)>>;

pub type ReadBack = Box<dyn Fn(&File) -> io::Result<Termios>>;

pub struct Tty {
    opener: Opener,
    view: View,
    read_back: ReadBack,
}

impl Tty {
    pub fn new(opener: Opener, view: View) -> Tty {
        Tty {
            opener,
            view,
            read_back: Box::new(|file| Ok(tcgetattr(file)?)),
        }
    }

    #[must_use]
    pub fn reading_back(mut self, read_back: ReadBack) -> Tty {
        self.read_back = read_back;
        self
    }

    fn files(&self) -> io::Result<(File, File)> {
        let (input, output) = (self.opener)()?;
        Ok((File::from(input), File::from(output)))
    }
}

impl Terminal for Tty {
    fn open(&self, escape: Duration) -> io::Result<Box<dyn Session>> {
        let (input, output) = self.files()?;
        let (wake_read, wake_write) = UnixStream::pair()?;
        wake_read.set_nonblocking(true)?;
        wake_write.set_nonblocking(true)?;
        let saved = tcgetattr(&input)?;
        let mut session = TtySession {
            input,
            output,
            saved: Some(saved.clone()),
            escape,
            deadline: Escape::default(),
            decoder: Decoder::default(),
            queue: VecDeque::new(),
            wake_read,
            wake_write: Arc::new(wake_write),
            view: self.view,
            printed: 0,
            drawn: false,
            cursor_row: 0,
            open_rows: 0,
            ended: false,
            closed: false,
        };
        tcsetattr(&session.input, OptionalActions::Now, &questions_mode(saved))?;
        tcflush(&session.input, QueueSelector::IFlush)?;
        if !mode_took(&(self.read_back)(&session.input)?) {
            return Err(io::Error::other(
                "the terminal did not take the mode the questions need",
            ));
        }
        session.output.write_all(WRAP_OFF.as_bytes())?;
        Ok(Box::new(session))
    }

    fn print(&self, lines: &[String]) -> io::Result<()> {
        let (_, mut output) = self.files()?;
        let mut text = String::new();
        for line in lines {
            text.push_str(line);
            text.push_str("\r\n");
        }
        output.write_all(text.as_bytes())
    }

    fn spin(&self, every: Duration, start: Start, text: &str) -> io::Result<Box<dyn Spinning>> {
        let (_, mut output) = self.files()?;
        let wait_end = Instant::now()
            + match start {
                Start::Now => Duration::ZERO,
                Start::After(wait) => wait,
            };
        let view = self.view;
        let (send, receive) = mpsc::channel::<Turn>();
        let handshake = start == Start::Now;
        let (ready, started) = mpsc::channel::<Option<io::Error>>();
        let latest = Arc::new(Mutex::new(text.to_owned()));
        let shared = Arc::clone(&latest);
        let source: Arc<Mutex<Option<Source>>> = Arc::default();
        let followed = Arc::clone(&source);
        let thread = thread::Builder::new()
            .name("spinner".to_owned())
            .spawn(move || {
                let mut failed: Option<io::Error> = None;
                let mut drawn = false;
                let mut turn = 0usize;
                let mut draw = |text: &str, turn: &mut usize, failed: &mut Option<io::Error>| {
                    let width = tcgetwinsize(&output)
                        .ok()
                        .map(|size| usize::from(size.ws_col))
                        .filter(|columns| *columns > 0)
                        .unwrap_or(view.columns);
                    let mark = paint(&view, Style::Spinner, spinner_mark(*turn, view.unicode));
                    *turn += 1;
                    let line = if width < 4 {
                        format!("{LINE_START}{ERASE_LINE}{mark}")
                    } else {
                        format!(
                            "{LINE_START}{ERASE_LINE}{mark}  {}",
                            frame::cut(&view, text, width - 3)
                        )
                    };
                    *failed = output.write_all(line.as_bytes()).err();
                };
                let mut stopped = pending_stop(&receive);
                let mut first = true;
                while !stopped {
                    let next = spinner_turn(Instant::now(), wait_end, every);
                    if failed.is_none() {
                        let frame = frame_due(
                            next,
                            || pending_stop(&receive),
                            || {
                                let source = followed.lock().ok().and_then(|held| held.clone());
                                match source {
                                    Some(source) => source(),
                                    None => {
                                        shared.lock().map(|text| text.clone()).unwrap_or_default()
                                    }
                                }
                            },
                        );
                        match frame {
                            Spin::Stopped => {
                                stopped = true;
                                continue;
                            }
                            Spin::Due(text) if !text.is_empty() => {
                                draw(&text, &mut turn, &mut failed);
                                drawn = failed.is_none();
                            }
                            Spin::Due(_) | Spin::Waiting => {}
                        }
                    }
                    if first && handshake {
                        let _ = ready.send(failed.as_ref().map(copied));
                    }
                    first = false;
                    if failed.is_some() && !handshake {
                        break;
                    }
                    stopped = match receive.recv_timeout(next.sleep) {
                        Ok(Turn::Stop) | Err(RecvTimeoutError::Disconnected) => true,
                        Ok(Turn::Wake) | Err(RecvTimeoutError::Timeout) => pending_stop(&receive),
                    };
                }
                if first && handshake {
                    let _ = ready.send(None);
                }
                (output, failed, drawn)
            })?;
        if handshake {
            match started.recv() {
                Ok(None) => {}
                Ok(Some(error)) => {
                    let _ = send.send(Turn::Stop);
                    let _ = thread.join();
                    return Err(error);
                }
                Err(_) => return Err(io::Error::other("the spinner stopped by itself")),
            }
        }
        Ok(Box::new(Spinner {
            send,
            latest,
            source,
            thread: Some(thread),
        }))
    }

    fn view(&self) -> View {
        self.view
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Beat {
    pub draws: bool,
    pub sleep: Duration,
}

pub fn spinner_turn(now: Instant, wait_end: Instant, pace: Duration) -> Beat {
    if now < wait_end {
        return Beat {
            draws: false,
            sleep: wait_end - now,
        };
    }
    Beat {
        draws: true,
        sleep: pace,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Spin {
    Waiting,
    Stopped,
    Due(String),
}

pub fn frame_due(
    beat: Beat,
    stop_pending: impl FnOnce() -> bool,
    text: impl FnOnce() -> String,
) -> Spin {
    if !beat.draws {
        Spin::Waiting
    } else if stop_pending() {
        Spin::Stopped
    } else {
        Spin::Due(text())
    }
}

enum Turn {
    Wake,
    Stop,
}

fn pending_stop(receive: &mpsc::Receiver<Turn>) -> bool {
    loop {
        match receive.try_recv() {
            Ok(Turn::Wake) => {}
            Ok(Turn::Stop) | Err(mpsc::TryRecvError::Disconnected) => return true,
            Err(mpsc::TryRecvError::Empty) => return false,
        }
    }
}

pub fn copied(error: &io::Error) -> io::Error {
    match error.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::new(error.kind(), error.to_string()),
    }
}

struct Spinner {
    send: mpsc::Sender<Turn>,
    latest: Arc<Mutex<String>>,
    source: Arc<Mutex<Option<Source>>>,
    thread: Option<JoinHandle<(File, Option<io::Error>, bool)>>,
}

impl Spinning for Spinner {
    fn say(&self, text: &str) {
        if let Ok(mut latest) = self.latest.lock() {
            text.clone_into(&mut latest);
        }
        let _ = self.send.send(Turn::Wake);
    }

    fn follow(&self, source: Source) {
        if let Ok(mut held) = self.source.lock() {
            *held = Some(source);
        }
    }

    fn stop(mut self: Box<Self>) -> io::Result<()> {
        self.finish()
    }
}

impl Spinner {
    fn finish(&mut self) -> io::Result<()> {
        let _ = self.send.send(Turn::Stop);
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        let (mut output, failed, drawn) = thread
            .join()
            .map_err(|_| io::Error::other("the spinner stopped by itself"))?;
        let erased = if drawn {
            output.write_all(format!("{LINE_START}{ERASE_LINE}").as_bytes())
        } else {
            Ok(())
        };
        match failed {
            Some(error) => Err(error),
            None => erased,
        }
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn questions_mode(mut mode: Termios) -> Termios {
    mode.input_modes.remove(
        InputModes::ICRNL
            | InputModes::INLCR
            | InputModes::IGNCR
            | InputModes::ISTRIP
            | InputModes::IXON,
    );
    mode.output_modes.remove(OutputModes::OPOST);
    mode.local_modes
        .remove(LocalModes::ICANON | LocalModes::ECHO | LocalModes::ISIG | LocalModes::IEXTEN);
    mode.special_codes[SpecialCodeIndex::VMIN] = 1;
    mode.special_codes[SpecialCodeIndex::VTIME] = 0;
    mode
}

pub fn mode_took(mode: &Termios) -> bool {
    !mode
        .local_modes
        .intersects(LocalModes::ICANON | LocalModes::ECHO | LocalModes::ISIG | LocalModes::IEXTEN)
        && !mode.input_modes.intersects(
            InputModes::ICRNL
                | InputModes::INLCR
                | InputModes::IGNCR
                | InputModes::ISTRIP
                | InputModes::IXON,
        )
        && !mode.output_modes.contains(OutputModes::OPOST)
        && mode.special_codes[SpecialCodeIndex::VMIN] == 1
        && mode.special_codes[SpecialCodeIndex::VTIME] == 0
}

struct TtySession {
    input: File,
    output: File,
    saved: Option<Termios>,
    escape: Duration,
    deadline: Escape,
    decoder: Decoder,
    queue: VecDeque<Input>,
    wake_read: UnixStream,
    wake_write: Arc<UnixStream>,
    view: View,
    printed: usize,
    drawn: bool,
    cursor_row: usize,
    open_rows: usize,
    ended: bool,
    closed: bool,
}

impl TtySession {
    fn keys(&mut self, keys: Vec<Key>) {
        self.queue.extend(keys.into_iter().map(Input::Key));
    }

    fn rows(&self) -> Option<usize> {
        tcgetwinsize(&self.output)
            .ok()
            .map(|size| usize::from(size.ws_row))
            .filter(|rows| *rows > 0)
    }
}

impl Session for TtySession {
    fn hung_up(&self) -> bool {
        self.ended
    }

    fn next(&mut self) -> io::Result<Input> {
        loop {
            if let Some(input) = self.queue.pop_front() {
                return Ok(input);
            }
            if self.ended {
                return Ok(Input::End);
            }
            let wait = if self.decoder.wait() == Wait::Esc {
                let now = Instant::now();
                if self.deadline.left(now).is_none() {
                    self.deadline.after_read(true, now, self.escape);
                }
                let left = self.deadline.left(now).unwrap_or_default();
                Some(Timespec {
                    tv_sec: i64::try_from(left.as_secs()).unwrap_or(i64::MAX),
                    tv_nsec: i64::from(left.subsec_nanos()),
                })
            } else {
                self.deadline.clear();
                None
            };
            let mut fds = [
                PollFd::new(&self.input, PollFlags::IN),
                PollFd::new(&self.wake_read, PollFlags::IN),
            ];
            match poll(&mut fds, wait.as_ref()) {
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            }
            let typed = !fds[0].revents().is_empty();
            let woken = !fds[1].revents().is_empty();
            if !typed && !woken {
                let readable = loop {
                    let mut again = [PollFd::new(&self.input, PollFlags::IN)];
                    let nothing = Timespec {
                        tv_sec: 0,
                        tv_nsec: 0,
                    };
                    match poll(&mut again, Some(&nothing)) {
                        Ok(ready) => break ready > 0,
                        Err(rustix::io::Errno::INTR) => {}
                        Err(error) => return Err(error.into()),
                    }
                };
                let passed = self
                    .deadline
                    .left(Instant::now())
                    .is_some_and(|left| left.is_zero());
                if !flushes_lone_esc(passed, readable) {
                    continue;
                }
                self.deadline.clear();
                let keys = self.decoder.flush();
                self.keys(keys);
                continue;
            }
            if woken {
                let mut sink = [0u8; 64];
                while matches!((&self.wake_read).read(&mut sink), Ok(count) if count > 0) {}
                self.queue.push_back(Input::Wake);
            }
            if typed {
                let mut buffer = [0u8; 256];
                match self.input.read(&mut buffer) {
                    Ok(count) if count > 0 => {
                        let keys = self.deadline.read(
                            &mut self.decoder,
                            &buffer[..count],
                            Instant::now(),
                            self.escape,
                        );
                        self.keys(keys);
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    _ => {
                        let keys = self.decoder.flush();
                        self.keys(keys);
                        self.ended = true;
                    }
                }
            }
        }
    }

    fn draw(&mut self, frame: &Frame) -> io::Result<()> {
        let mut out = String::from(HIDE_CURSOR);
        if self.drawn {
            out.push_str(&up(self.cursor_row));
        }
        out.push_str(LINE_START);
        out.push_str(ERASE_DOWN);
        for block in frame.history.iter().skip(self.printed) {
            for line in block {
                out.push_str(line);
                out.push_str("\r\n");
            }
        }
        self.printed = self.printed.max(frame.history.len());
        let (start, lines) = match self.rows() {
            Some(rows) => (
                frame::window_start(frame.open.len(), &frame.focus, rows),
                frame::window(&self.view, &frame.open, frame.focus.clone(), rows),
            ),
            None => (0, frame.open.clone()),
        };
        out.push_str(&lines.join("\r\n"));
        let last = lines.len().saturating_sub(1);
        self.cursor_row = last;
        if let Some(cursor) = &frame.cursor
            && cursor.row >= start
            && cursor.row - start < lines.len()
        {
            let row = cursor.row - start;
            out.push_str(&up(last - row));
            out.push_str(LINE_START);
            out.push_str(&cursor.before);
            out.push_str(SHOW_CURSOR);
            self.cursor_row = row;
        }
        self.open_rows = lines.len();
        self.drawn = true;
        self.output.write_all(out.as_bytes())
    }

    fn waker(&self) -> Waker {
        let write = Arc::clone(&self.wake_write);
        Waker::new(move || {
            let _ = (&*write).write(b"w");
        })
    }

    fn close(&mut self) -> io::Result<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let mut first = None;
        let mut keep = |result: io::Result<()>| {
            if let Err(error) = result
                && first.is_none()
            {
                first = Some(error);
            }
        };
        if self.drawn && self.open_rows > 0 {
            let below = self.open_rows - 1 - self.cursor_row;
            keep(self.output.write_all("\r\n".repeat(below + 1).as_bytes()));
        }
        keep(self.output.write_all(SHOW_CURSOR.as_bytes()));
        keep(self.output.write_all(WRAP_ON.as_bytes()));
        if let Some(saved) = self.saved.take() {
            keep(tcsetattr(&self.input, OptionalActions::Now, &saved).map_err(io::Error::from));
        }
        first.map_or(Ok(()), Err)
    }
}

impl Drop for TtySession {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::{Turn, is_persons, not_back, pending_stop};

    #[test]
    fn a_pending_stop_wins_over_the_updates_queued_before_it() {
        let (send, receive) = std::sync::mpsc::channel();
        assert!(!pending_stop(&receive));
        send.send(Turn::Wake).expect("sent");
        send.send(Turn::Wake).expect("sent");
        assert!(!pending_stop(&receive), "updates alone stop nothing");
        send.send(Turn::Wake).expect("sent");
        send.send(Turn::Stop).expect("sent");
        send.send(Turn::Wake).expect("sent");
        assert!(pending_stop(&receive));
        drop(send);
        assert!(pending_stop(&receive), "a dropped handle is a stop");
    }

    #[test]
    fn a_reason_inside_a_sentence_takes_its_words_and_the_sentence_keeps_its_own() {
        assert_eq!(
            not_back(&std::io::Error::from_raw_os_error(5)),
            "the terminal could not be put back as it was: input/output error; run stty sane"
        );
    }

    #[test]
    fn nothing_is_drawn_before_the_waits_end_and_a_frame_is_due_from_then_on() {
        use std::time::{Duration, Instant};

        use super::{Beat, spinner_turn};
        let start = Instant::now();
        let after = |millis: u64| start + Duration::from_millis(millis);
        let pace = Duration::from_millis(100);
        let end = after(500);
        for (at, left) in [(0, 500), (100, 400), (300, 200), (499, 1)] {
            assert_eq!(
                spinner_turn(after(at), end, pace),
                Beat {
                    draws: false,
                    sleep: Duration::from_millis(left)
                },
                "{at}"
            );
        }
        for at in [500, 530, 600] {
            assert_eq!(
                spinner_turn(after(at), end, pace),
                Beat {
                    draws: true,
                    sleep: pace
                },
                "{at}"
            );
        }
    }

    #[test]
    fn the_first_frame_is_the_latest_text_at_the_waits_end() {
        use std::sync::Mutex;
        use std::time::{Duration, Instant};

        use super::{Spin, frame_due, spinner_turn};
        let start = Instant::now();
        let after = |millis: u64| start + Duration::from_millis(millis);
        let pace = Duration::from_millis(100);
        let end = after(500);
        let latest = Mutex::new("A".to_owned());
        let said = |text: &str| text.clone_into(&mut latest.lock().expect("held"));
        let taken = || latest.lock().expect("held").clone();
        said("A");
        said("B");
        for at in [0, 100, 300, 499] {
            assert_eq!(
                frame_due(
                    spinner_turn(after(at), end, pace),
                    || panic!("a stop is not asked before the wait ends"),
                    || panic!("no text is taken before the wait ends")
                ),
                Spin::Waiting,
                "{at}"
            );
        }
        assert_eq!(
            frame_due(spinner_turn(after(500), end, pace), || false, taken),
            Spin::Due("B".to_owned())
        );
        said("C");
        assert_eq!(
            frame_due(spinner_turn(after(530), end, pace), || false, taken),
            Spin::Due("C".to_owned())
        );
        assert_eq!(
            frame_due(
                spinner_turn(after(600), end, pace),
                || true,
                || panic!("a pending stop is decided before a text is taken")
            ),
            Spin::Stopped
        );
    }

    #[test]
    fn a_terminal_failure_of_the_system_is_said_in_words() {
        assert_eq!(
            super::failure(&std::io::Error::from_raw_os_error(5)),
            super::Failure::Refused("input/output error".to_owned())
        );
    }

    #[test]
    fn only_one_terminal_that_can_draw_is_a_persons() {
        let term = Some(OsStr::new("xterm-256color"));
        for (input, output, agent, term, expected) in [
            (Some(7), Some(7), false, term, true),
            (Some(7), Some(8), false, term, false),
            (None, Some(7), false, term, false),
            (Some(7), None, false, term, false),
            (None, None, false, term, false),
            (Some(7), Some(7), true, term, false),
            (Some(7), Some(7), false, None, false),
            (Some(7), Some(7), false, Some(OsStr::new("")), false),
            (Some(7), Some(7), false, Some(OsStr::new("dumb")), false),
        ] {
            assert_eq!(
                is_persons(input, output, agent, term),
                expected,
                "{input:?} {output:?} {agent} {term:?}"
            );
        }
    }
}
