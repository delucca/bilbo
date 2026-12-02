use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use bilbo_cli::console::keys::{Decoder, Key};
use bilbo_cli::console::terminal::{
    Cursor, Escape, Frame, Input, Session, Start, Terminal, Tty, mode_took,
};
use bilbo_cli::console::view::View;
use bilbo_screen::Screen;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{
    InputModes, LocalModes, OptionalActions, OutputModes, SpecialCodeIndex, Termios, Winsize,
    tcgetattr, tcsetattr, tcsetwinsize,
};

const ESCAPE: Duration = Duration::from_millis(50);

struct Pty {
    master: OwnedFd,
    slave: OwnedFd,
}

impl Pty {
    fn new() -> Pty {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a pty master");
        grantpt(&master).expect("grantpt");
        unlockpt(&master).expect("unlockpt");
        let name = ptsname(&master, Vec::new()).expect("a pty name");
        let slave: File = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(i32::try_from(OFlags::NOCTTY.bits()).expect("a flag"))
            .open(OsStr::from_bytes(name.to_bytes()))
            .expect("the pty slave");
        let flags = fcntl_getfl(&master).expect("flags");
        fcntl_setfl(&master, flags | OFlags::NONBLOCK).expect("nonblocking");
        Pty {
            master,
            slave: OwnedFd::from(slave),
        }
    }

    fn tty(&self) -> Tty {
        let slave = self.dup();
        Tty::new(
            Box::new(move || Ok((slave.try_clone()?, slave.try_clone()?))),
            View::PLAIN,
        )
    }

    fn dup(&self) -> OwnedFd {
        self.slave.try_clone().expect("a duplicate")
    }

    fn type_bytes(&self, bytes: &[u8]) {
        rustix::io::write(&self.master, bytes).expect("typed");
    }

    fn got(&self) -> Vec<u8> {
        let wait = Timespec {
            tv_sec: 0,
            tv_nsec: 50_000_000,
        };
        let mut got = Vec::new();
        loop {
            poll(&mut [PollFd::new(&self.master, PollFlags::IN)], Some(&wait)).expect("poll");
            let mut buffer = [0u8; 4096];
            let mut any = false;
            while let Ok(count) = rustix::io::read(&self.master, &mut buffer) {
                if count == 0 {
                    break;
                }
                got.extend_from_slice(&buffer[..count]);
                any = true;
            }
            if !any {
                return got;
            }
        }
    }

    fn some(&self) -> Vec<u8> {
        let mut buffer = [0u8; 4096];
        let count = rustix::io::read(&self.master, &mut buffer).unwrap_or(0);
        buffer[..count].to_vec()
    }

    fn mode(&self) -> Termios {
        tcgetattr(&self.slave).expect("attributes")
    }

    fn size(&self, rows: u16) {
        self.window(rows, 80);
    }

    fn window(&self, rows: u16, columns: u16) {
        let size = Winsize {
            ws_row: rows,
            ws_col: columns,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        tcsetwinsize(&self.master, size).expect("a window size");
    }
}

fn piped(pty: &Pty, writer: io::PipeWriter) -> Tty {
    let input = pty.dup();
    let output = OwnedFd::from(writer);
    Tty::new(
        Box::new(move || Ok((input.try_clone()?, output.try_clone()?))),
        View::PLAIN,
    )
}

// The kernel sets PENDIN on its own when ICANON changes, and a program cannot set it back.
fn shown(mode: &Termios) -> String {
    format!("{mode:?}").replace("PENDIN | ", "")
}

fn odd_mode(pty: &Pty) -> Termios {
    let mut mode = pty.mode();
    mode.local_modes.remove(LocalModes::ECHO);
    mode.input_modes
        .insert(InputModes::ISTRIP | InputModes::IGNCR | InputModes::IXON);
    mode.output_modes
        .insert(OutputModes::OPOST | OutputModes::OCRNL);
    mode.special_codes[SpecialCodeIndex::VMIN] = 4;
    tcsetattr(&pty.slave, OptionalActions::Now, &mode).expect("a mode");
    pty.mode()
}

fn lines(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|row| (*row).to_owned()).collect()
}

fn frame(history: &[&[&str]], open: &[&str]) -> Frame {
    Frame {
        history: history.iter().map(|block| lines(block)).collect(),
        open: lines(open),
        cursor: None,
        marked: None,
        focus: 0..0,
    }
}

fn within(mut session: Box<dyn Session>, count: usize) -> (Box<dyn Session>, Vec<Input>) {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut got = Vec::new();
        for _ in 0..count {
            match session.next() {
                Ok(input) => got.push(input),
                Err(error) => panic!("{error}"),
            }
        }
        let _ = send.send((session, got));
    });
    receive
        .recv_timeout(Duration::from_secs(5))
        .expect("the inputs came within five seconds")
}

#[test]
fn the_mode_is_each_flag_of_its_table_and_what_was_found_comes_back() {
    let pty = Pty::new();
    let found = odd_mode(&pty);
    let mut session = pty.tty().open(ESCAPE).expect("a session");
    let inside = pty.mode();
    assert!(!inside.local_modes.contains(LocalModes::ICANON));
    assert!(!inside.local_modes.contains(LocalModes::ECHO));
    assert!(!inside.local_modes.contains(LocalModes::ISIG));
    assert!(!inside.local_modes.contains(LocalModes::IEXTEN));
    for flag in [
        InputModes::IXON,
        InputModes::ICRNL,
        InputModes::INLCR,
        InputModes::IGNCR,
        InputModes::ISTRIP,
    ] {
        assert!(!inside.input_modes.contains(flag), "{flag:?}");
    }
    assert!(!inside.output_modes.contains(OutputModes::OPOST));
    assert_eq!(inside.special_codes[SpecialCodeIndex::VMIN], 1);
    assert_eq!(inside.special_codes[SpecialCodeIndex::VTIME], 0);
    session.close().expect("closed");
    assert_eq!(shown(&pty.mode()), shown(&found));
}

#[test]
fn a_mode_that_did_not_take_is_refused() {
    let pty = Pty::new();
    assert!(!mode_took(&pty.mode()));
    let mut session = pty.tty().open(ESCAPE).expect("a session");
    assert!(mode_took(&pty.mode()));
    session.close().expect("closed");
    assert!(!mode_took(&pty.mode()));

    let found = shown(&pty.mode());
    let lax = pty.tty().reading_back(Box::new(|file| {
        let mut mode = tcgetattr(file)?;
        mode.local_modes.insert(LocalModes::ECHO);
        Ok(mode)
    }));
    let Err(refused) = lax.open(ESCAPE) else {
        panic!("a mode that did not take is refused");
    };
    assert!(refused.to_string().contains("did not take"), "{refused}");
    assert_eq!(shown(&pty.mode()), found);
}

#[test]
fn what_the_mode_must_let_through_arrives_and_a_frame_arrives_as_written() {
    let pty = Pty::new();
    odd_mode(&pty);
    let mut session = pty.tty().open(ESCAPE).expect("a session");
    pty.type_bytes(b"\r\xc3\xa9\x16\x13\x1a\x03");
    let mut typed = Vec::new();
    for _ in 0..6 {
        typed.push(session.next().expect("an input"));
    }
    let key = Input::Key;
    assert_eq!(
        typed,
        [
            key(Key::Enter),
            key(Key::Char('é')),
            key(Key::Other),
            key(Key::Other),
            key(Key::Other),
            key(Key::CtrlC),
        ]
    );
    pty.got();
    session.draw(&frame(&[], &["one", "two"])).expect("a frame");
    let bytes = String::from_utf8(pty.got()).expect("UTF-8");
    assert!(bytes.contains("\x1b[?25l\r\x1b[Jone\r\ntwo"), "{bytes:?}");
    assert!(!bytes.contains("\r\r"), "{bytes:?}");
    session.close().expect("closed");
}

#[test]
fn the_guard_stands_from_the_first_change() {
    let pty = Pty::new();
    let found = shown(&pty.mode());
    let (reader, writer) = io::pipe().expect("a pipe");
    drop(reader);
    let refusing = piped(&pty, writer);
    assert!(refusing.open(ESCAPE).is_err());
    assert_eq!(shown(&pty.mode()), found);

    let (reader, writer) = io::pipe().expect("a pipe");
    let late = piped(&pty, writer);
    let mut session = late.open(ESCAPE).expect("a session");
    assert_ne!(shown(&pty.mode()), found);
    drop(reader);
    assert!(session.draw(&frame(&[], &["x"])).is_err());
    assert!(session.close().is_err());
    assert_eq!(shown(&pty.mode()), found);
    assert!(session.close().is_ok());

    let session = pty.tty().open(ESCAPE).expect("a session");
    assert_ne!(shown(&pty.mode()), found);
    drop(session);
    assert_eq!(shown(&pty.mode()), found);

    let panicked = catch_unwind(AssertUnwindSafe(|| {
        let _session = pty.tty().open(ESCAPE).expect("a session");
        panic!("a panic with a session open");
    }));
    assert!(panicked.is_err());
    assert_eq!(shown(&pty.mode()), found);
}

#[test]
fn close_gives_its_error_once() {
    let pty = Pty::new();
    let mut session = pty.tty().open(ESCAPE).expect("a session");
    let Pty { master, slave } = pty;
    drop(master);
    assert!(session.close().is_err());
    assert!(session.close().is_ok());
    drop(session);
    drop(slave);
}

#[test]
fn a_frame_is_drawn_over_the_last_one() {
    let pty = Pty::new();
    let mut session = pty.tty().open(ESCAPE).expect("a session");
    session
        .draw(&frame(&[&["history one"]], &["a", "b", "c", "d"]))
        .expect("a frame");
    session
        .draw(&frame(&[&["history one"], &["history two"]], &["x", "y"]))
        .expect("a frame");
    let mut screen = Screen::new(12, 80);
    screen.feed(&pty.got()).expect("known sequences");
    assert_eq!(screen.rows()[..4], ["history one", "history two", "x", "y"]);
    assert!(screen.rows()[4..].iter().all(String::is_empty));
    pty.got();
    pty.tty()
        .print(&lines(&["one finished", "two finished"]))
        .expect("printed");
    assert_eq!(pty.got(), b"one finished\r\ntwo finished\r\n");
    session.close().expect("closed");
}

#[test]
fn the_cursor_is_placed_by_printing_the_row_again() {
    let pty = Pty::new();
    let mut session = pty.tty().open(ESCAPE).expect("a session");
    let before = "a path: x漢e\u{301}";
    let mut drawn = frame(&[], &["a path: x漢e\u{301} and more", "second"]);
    drawn.cursor = Some(Cursor {
        row: 0,
        before: before.to_owned(),
    });
    session.draw(&drawn).expect("a frame");
    let bytes = String::from_utf8(pty.got()).expect("UTF-8");
    assert!(
        bytes.ends_with("\x1b[1A\ra path: x漢e\u{301}\x1b[?25h"),
        "{bytes:?}"
    );
    session.close().expect("closed");
}

#[test]
fn the_end_of_input_a_wake_and_a_stopped_spinner() {
    let pty = Pty::new();
    let session = pty.tty().open(ESCAPE).expect("a session");
    let waker = session.waker();
    thread::spawn(move || waker.wake());
    let (session, got) = within(session, 1);
    assert_eq!(got, [Input::Wake]);
    pty.type_bytes(b"\x1b");
    let (mut session, got) = within(session, 1);
    assert_eq!(
        got,
        [Input::Key(Key::Esc)],
        "a lone Esc is Esc after the wait"
    );
    session.close().expect("closed");

    pty.got();
    let spinning = pty
        .tty()
        .spin(Duration::from_millis(5), Start::Now, "Working")
        .expect("a spinner");
    let first = String::from_utf8(pty.some()).expect("UTF-8");
    assert!(first.starts_with("\r\x1b[2K|  Working"), "{first:?}");
    thread::sleep(Duration::from_millis(40));
    spinning.stop().expect("stopped");
    let bytes = String::from_utf8(pty.got()).expect("UTF-8");
    assert!(bytes.contains("\r\x1b[2K/  Working"), "{bytes:?}");
    assert!(bytes.ends_with("\r\x1b[2K"), "{bytes:?}");
    assert!(pty.got().is_empty());

    pty.window(24, 8);
    let spinning = pty
        .tty()
        .spin(Duration::from_secs(5), Start::Now, "abcdefghij")
        .expect("a spinner");
    assert_eq!(pty.got(), b"\r\x1b[2K|  ab...");
    pty.window(24, 3);
    spinning.say("abcdefghij");
    thread::sleep(Duration::from_millis(100));
    assert_eq!(pty.got(), b"\r\x1b[2K/");
    spinning.stop().expect("stopped");
    pty.got();

    pty.window(24, 4);
    let spinning = pty
        .tty()
        .spin(Duration::from_secs(5), Start::Now, "abcdefghij")
        .expect("a spinner");
    assert_eq!(pty.got(), b"\r\x1b[2K|  .");
    spinning.stop().expect("stopped");
    pty.got();

    let ending = Pty::new();
    let session = ending.tty().open(ESCAPE).expect("a session");
    let Pty { master, slave } = ending;
    drop(master);
    let (session, got) = within(session, 2);
    assert_eq!(got, [Input::End, Input::End]);
    drop(session);
    drop(slave);
}

#[test]
fn a_system_error_with_words_around_it_keeps_its_fault() {
    let pty = Pty::new();
    let (reader, writer) = io::pipe().expect("a pipe");
    drop(reader);
    let broken = piped(&pty, writer);
    let Err(error) = broken.spin(Duration::from_millis(5), Start::Now, "Working") else {
        panic!("a spinner over an output that cannot be written");
    };
    assert_eq!(error.kind(), io::ErrorKind::BrokenPipe, "{error}");
    assert_eq!(
        error.raw_os_error(),
        Some(32),
        "the code survives the thread's handoff"
    );
    assert_eq!(
        bilbo_cli::console::terminal::failure(&error),
        bilbo_cli::console::outcome::Failure::Refused("the reader went away".to_owned()),
        "the verb's own rendering of the spinner's failure, after the thread's handoff"
    );
}

#[test]
fn a_spinner_waits_before_its_first_frame() {
    let pty = Pty::new();
    pty.got();
    let early = pty
        .tty()
        .spin(
            Duration::from_millis(5),
            Start::After(Duration::from_secs(30)),
            "Working",
        )
        .expect("a spinner");
    early.say("Still working");
    thread::sleep(Duration::from_millis(60));
    early.stop().expect("stopped");
    assert!(
        pty.got().is_empty(),
        "nothing is written before the wait ends, not even an erase"
    );
}

#[test]
fn a_spinner_shows_what_it_was_last_told_once_it_is_seen() {
    let pty = Pty::new();
    pty.got();
    let spinning = pty
        .tty()
        .spin(Duration::from_millis(5), Start::Now, "first text")
        .expect("a spinner");
    spinning.say("second text");
    let mut raw = Vec::new();
    let started = Instant::now();
    while !String::from_utf8_lossy(&raw).contains("second text") {
        assert!(started.elapsed() < Duration::from_secs(10), "{raw:?}");
        raw.extend(pty.some());
        thread::sleep(Duration::from_millis(5));
    }
    let mut up = Screen::new(6, 80);
    up.feed(&raw).expect("known sequences");
    let rows = up.rows();
    assert!(
        rows.iter().any(|row| row.contains("second text")),
        "the replacement stands while the spinner is up: {rows:?}"
    );
    assert!(
        rows.iter().all(|row| !row.contains("first text")),
        "the first text is gone, not left beside it: {rows:?}"
    );
    spinning.stop().expect("stopped");
    raw.extend(pty.got());
    let mut ended = Screen::new(6, 80);
    ended.feed(&raw).expect("known sequences");
    assert!(
        ended.rows().iter().all(String::is_empty),
        "after the stop no spinner line is left: {:?}",
        ended.rows()
    );
}

#[test]
fn a_notice_at_a_pty_stands_above_a_spinner_that_goes_on() {
    use std::rc::Rc;

    use bilbo_cli::console::message::Message;
    use bilbo_cli::console::progress::{Progress, Wall};
    let pty = Pty::new();
    pty.got();
    let tty = Rc::new(pty.tty());
    let printing = Rc::clone(&tty);
    let progress = Progress::new(
        Some(tty),
        Box::new(move |message: &Message| {
            printing
                .print(std::slice::from_ref(&message.text))
                .expect("printed");
        }),
        Duration::from_millis(5),
        Duration::ZERO,
        Box::new(Wall),
    );
    progress.phase(|| "keeping 2 files".to_owned());
    let mut raw = Vec::new();
    let seen = |raw: &mut Vec<u8>, text: &str| {
        let started = Instant::now();
        while !String::from_utf8_lossy(raw).contains(text) {
            assert!(started.elapsed() < Duration::from_secs(10), "{raw:?}");
            raw.extend(pty.some());
            thread::sleep(Duration::from_millis(5));
        }
    };
    seen(&mut raw, "keeping 2 files");
    progress.said(&Message::warning("refused a.md"));
    seen(&mut raw, "refused a.md");
    let cut = raw.len();
    let started = Instant::now();
    while !String::from_utf8_lossy(&raw[cut..]).contains("keeping 2 files") {
        assert!(started.elapsed() < Duration::from_secs(10), "{raw:?}");
        raw.extend(pty.some());
        thread::sleep(Duration::from_millis(5));
    }
    let mut screen = Screen::new(6, 80);
    screen.feed(&raw).expect("known sequences");
    let rows = screen.rows();
    let at = rows
        .iter()
        .position(|row| row.contains("refused a.md"))
        .expect("the message on its own line");
    assert!(!rows[at].contains("keeping"), "{rows:?}");
    assert!(
        rows[at + 1].contains("keeping 2 files"),
        "the spinner's line stands under it: {rows:?}"
    );
    let _ = progress.finish();
    raw.extend(pty.got());
    let mut ended = Screen::new(6, 80);
    ended.feed(&raw).expect("known sequences");
    let rows = ended.rows();
    assert!(
        rows.iter().any(|row| row.contains("refused a.md")),
        "{rows:?}"
    );
    assert!(
        rows.iter().all(|row| !row.contains("keeping")),
        "no spinner line after the end: {rows:?}"
    );
}

#[test]
fn a_session_knows_the_terminal_hung_up_once_it_has_read_the_end() {
    let ending = Pty::new();
    let mut session = ending.tty().open(ESCAPE).expect("a session");
    assert!(!session.hung_up());
    let Pty { master, slave } = ending;
    drop(master);
    assert_eq!(session.next().expect("the end"), Input::End);
    assert!(session.hung_up());
    drop(session);
    drop(slave);
}

#[test]
fn a_wake_does_not_restart_the_escape_wait() {
    let base = Instant::now();
    let wait = Duration::from_millis(400);
    let after = |millis: u64| base + Duration::from_millis(millis);
    let mut escape = Escape::default();
    assert_eq!(escape.left(base), None);
    escape.after_read(true, base, wait);
    assert_eq!(escape.left(after(150)), Some(Duration::from_millis(250)));
    assert_eq!(escape.left(after(399)), Some(Duration::from_millis(1)));
    assert_eq!(escape.left(after(400)), Some(Duration::ZERO));
    escape.after_read(true, after(300), wait);
    assert_eq!(escape.left(after(300)), Some(wait));
    assert_eq!(escape.left(after(400)), Some(Duration::from_millis(300)));
    escape.after_read(false, after(350), wait);
    assert_eq!(escape.left(after(350)), None);

    let pty = Pty::new();
    let session = pty
        .tty()
        .open(Duration::from_millis(100))
        .expect("a session");
    let waker = session.waker();
    pty.type_bytes(b"\x1b");
    let (session, got) = {
        waker.wake();
        within(session, 1)
    };
    assert_eq!(got, [Input::Wake]);
    waker.wake();
    let (session, got) = within(session, 1);
    assert_eq!(got, [Input::Wake]);
    let (mut session, got) = within(session, 1);
    assert_eq!(got, [Input::Key(Key::Esc)]);
    session.close().expect("closed");

    let mut decoder = Decoder::default();
    let mut escape = Escape::default();
    let wait = Duration::from_millis(30);
    assert_eq!(
        escape.read(&mut decoder, b"x\x1b", base, wait),
        [Key::Char('x')]
    );
    assert_eq!(escape.left(base), Some(wait));
    assert_eq!(
        escape.read(&mut decoder, b"[A\x1b", after(40), wait),
        [Key::Up],
        "bytes that were already there complete a due Esc's sequence"
    );
    assert_eq!(
        escape.left(after(40)),
        Some(wait),
        "the second Esc has its own deadline"
    );
    assert_eq!(escape.left(after(69)), Some(Duration::from_millis(1)));
    assert_eq!(
        escape.read(&mut decoder, b"[A", after(50), wait),
        [Key::Up],
        "an Esc not yet due begins its sequence"
    );
    assert_eq!(escape.left(after(50)), None);
    assert_eq!(
        escape.read(&mut decoder, b"\x1b[A\x1b", after(60), wait),
        [Key::Up]
    );
    assert_eq!(escape.left(after(60)), Some(wait));
}

#[test]
fn typed_bytes_are_not_echoed_while_a_session_is_open() {
    let pty = Pty::new();
    assert!(pty.mode().local_modes.contains(LocalModes::ECHO));
    let session = pty.tty().open(ESCAPE).expect("a session");
    pty.got();
    pty.type_bytes(b"abc");
    let (mut session, got) = within(session, 3);
    assert_eq!(
        got,
        [
            Input::Key(Key::Char('a')),
            Input::Key(Key::Char('b')),
            Input::Key(Key::Char('c'))
        ]
    );
    assert!(pty.got().is_empty());
    session.close().expect("closed");
    assert!(pty.mode().local_modes.contains(LocalModes::ECHO));
}

#[test]
fn a_block_as_tall_as_the_window_scrolls_nothing_and_a_taller_one_is_its_window() {
    let pty = Pty::new();
    pty.size(10);
    let mut session = pty.tty().open(ESCAPE).expect("a session");
    let mut screen = Screen::new(10, 80);
    let ten: Vec<String> = (0..10).map(|at| format!("line {at}")).collect();
    for _ in 0..3 {
        session
            .draw(&Frame {
                open: ten.clone(),
                ..Frame::default()
            })
            .expect("a frame");
        screen.feed(&pty.got()).expect("known sequences");
        assert_eq!(screen.rows(), ten);
        assert!(screen.scrolled().is_empty());
    }

    let twenty: Vec<String> = (0..20).map(|at| format!("row {at}")).collect();
    let rows = |from: usize, to: usize| -> Vec<String> { twenty[from..to].to_vec() };
    let notice =
        |count: &str, side: &str| format!("|  {count} {side} | make the window taller to see them");
    let top = [rows(0, 9), vec![notice("11 lines", "below")]].concat();
    let middle = [
        vec![notice("9 lines", "above")],
        rows(9, 17),
        vec![notice("3 lines", "below")],
    ]
    .concat();
    let end = [vec![notice("11 lines", "above")], rows(11, 20)].concat();
    for (focus, expected) in [(0..1, top), (9..10, middle), (19..20, end)] {
        for _ in 0..3 {
            session
                .draw(&Frame {
                    open: twenty.clone(),
                    focus: focus.clone(),
                    ..Frame::default()
                })
                .expect("a frame");
            screen.feed(&pty.got()).expect("known sequences");
            assert_eq!(screen.rows(), expected, "{focus:?}");
            assert!(screen.scrolled().is_empty(), "{focus:?}");
        }
    }
    session.close().expect("closed");
}

#[test]
fn bytes_already_waiting_when_an_escapes_time_ran_out_are_read_with_it() {
    let pty = Pty::new();
    let session = pty.tty().open(ESCAPE).expect("a session");
    let waker = session.waker();
    pty.type_bytes(b"\x1b");
    waker.wake();
    let (session, got) = within(session, 1);
    assert_eq!(got, [Input::Wake]);
    thread::sleep(ESCAPE * 3);
    pty.type_bytes(b"[A");
    let (mut session, got) = within(session, 1);
    assert_eq!(got, [Input::Key(Key::Up)]);
    session.close().expect("closed");
}

#[test]
fn a_spinner_dropped_without_a_stop_erases_its_line() {
    let pty = Pty::new();
    pty.got();
    let spinning = pty
        .tty()
        .spin(Duration::from_millis(5), Start::Now, "Working")
        .expect("a spinner");
    pty.some();
    drop(spinning);
    let bytes = String::from_utf8(pty.got()).expect("UTF-8");
    assert!(bytes.ends_with("\r\x1b[2K"), "{bytes:?}");
}

#[test]
fn bytes_typed_before_the_questions_mode_is_set_answer_nothing() {
    let pty = Pty::new();
    pty.type_bytes(b"yy\r");
    let session = pty.tty().open(ESCAPE).expect("a session");
    pty.type_bytes(b"n");
    let (mut session, got) = within(session, 1);
    assert_eq!(got, [Input::Key(Key::Char('n'))]);
    session.close().expect("closed");
}

#[test]
fn a_lone_esc_is_flushed_only_when_its_time_ran_out_and_nothing_is_readable() {
    use bilbo_cli::console::terminal::flushes_lone_esc;
    assert!(flushes_lone_esc(true, false));
    assert!(!flushes_lone_esc(true, true));
    assert!(!flushes_lone_esc(false, false));
    assert!(!flushes_lone_esc(false, true));
}
