use std::ffi::OsString;
use std::io::{self, BufRead};
use std::path::PathBuf;
use std::time::Duration;

use bilbo_settings::folder::typed;

use crate::console::env::Env;
use crate::console::frame::{self, Asking, Block};
use crate::console::keys::Key;
use crate::console::message::{line, sanitize};
use crate::console::outcome::{Failure, Outcome};
use crate::console::terminal::{self, Cursor, Frame, Input, Session, Terminal};
use crate::console::theme::{Glyph, Mark, Style, paint};
use crate::console::view::View;

pub trait Ways {
    fn typed(&mut self, env: &mut Env, input: &mut dyn BufRead) -> Result<Outcome, Failure>;
    fn editor(&mut self, env: &mut Env) -> Result<Outcome, Failure>;
    fn file(&mut self, env: &mut Env, target: PathBuf) -> Result<Outcome, Failure>;
}

const TITLE: &str = "bilbo remember";
const WHAT: &str = "What should bilbo keep?";
const WHICH: &str = "Which file or folder?";
const CHOICES: [&str; 3] = [
    "A note typed here",
    "A note written in the editor",
    "A file or folder",
];
const REFUSED: &str = "bilbo can't use that path.";
const UNKNOWN_KEY: &str = "it holds a key or a byte that is no text; Esc clears it";
const NOTHING_KEPT: &str = "Nothing kept.";
const TYPE_THE_NOTE: &str = "Type the note, then Ctrl-D on a line of its own.";
const OPENING: &str = "Opening the editor.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Q {
    Choice,
    Path,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Nothing,
    Typed,
    Editor,
    File(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub q: Q,
    pub at: usize,
    pub text: String,
    pub unknown: bool,
    pub refused: Option<String>,
    pub folded: Vec<(&'static str, String)>,
    pub end: Option<End>,
}

pub fn start() -> State {
    State {
        q: Q::Choice,
        at: 0,
        text: String::new(),
        unknown: false,
        refused: None,
        folded: Vec::new(),
        end: None,
    }
}

fn wrapped(at: usize, key: Key) -> usize {
    match key {
        Key::Up => (at + CHOICES.len() - 1) % CHOICES.len(),
        _ => (at + 1) % CHOICES.len(),
    }
}

pub fn step(mut s: State, key: Key, var: &dyn Fn(&str) -> Option<OsString>) -> State {
    if s.end.is_some() {
        return s;
    }
    let on_a_line = s.q == Q::Path && (!s.text.is_empty() || s.unknown);
    match key {
        Key::Esc if on_a_line => {
            s.text.clear();
            s.unknown = false;
            s.refused = None;
            return s;
        }
        Key::Esc | Key::CtrlC => {
            s.end = Some(End::Nothing);
            return s;
        }
        Key::CtrlD => return s,
        _ => {}
    }
    match s.q {
        Q::Choice => match key {
            Key::Up | Key::Down => s.at = wrapped(s.at, key),
            Key::Enter => {
                s.folded.push((WHAT, CHOICES[s.at].to_owned()));
                match s.at {
                    0 => s.end = Some(End::Typed),
                    1 => s.end = Some(End::Editor),
                    _ => s.q = Q::Path,
                }
            }
            _ => {}
        },
        Q::Path => match key {
            Key::Char(typed_char) => {
                s.text.push(typed_char);
                s.refused = None;
            }
            Key::Backspace => {
                s.text.pop();
                s.refused = None;
            }
            Key::Other | Key::Tab | Key::Up | Key::Down | Key::Left | Key::Right => {
                s.unknown = true;
                s.refused = None;
            }
            Key::Enter if s.unknown => {}
            Key::Enter if s.text.is_empty() => s.end = Some(End::Nothing),
            Key::Enter => match typed(&s.text, var) {
                Ok(path) => {
                    s.folded.push((WHICH, s.text.clone()));
                    s.end = Some(End::File(path));
                }
                Err(fault) => s.refused = Some(fault.to_string()),
            },
            _ => {}
        },
    }
    s
}

fn hint(s: &State) -> &'static str {
    if s.text.is_empty() && !s.unknown {
        "cancel"
    } else {
        "clear"
    }
}

fn marked(view: &View, text: String) -> String {
    if view.paint {
        text
    } else {
        format!("{text}  {}", Glyph::Marked.text(view.unicode))
    }
}

fn tail(view: &View, text: &str, room: usize) -> String {
    let count = text.chars().count();
    if count <= room {
        return text.to_owned();
    }
    let ellipsis = Glyph::Ellipsis.text(view.unicode);
    let keep = room.saturating_sub(ellipsis.chars().count());
    format!(
        "{ellipsis}{}",
        text.chars().skip(count - keep).collect::<String>()
    )
}

fn folds(view: &View, s: &State) -> Vec<Vec<String>> {
    let mut blocks = vec![Block::Title(TITLE.to_owned())];
    blocks.extend(s.folded.iter().map(|(question, answer)| Block::Fold {
        question: (*question).to_owned(),
        answer: line(view, answer),
    }));
    blocks.iter().map(|block| block.drawn(view, true)).collect()
}

pub fn render(s: &State, view: &View) -> Frame {
    let history = folds(view, s);
    if s.end.is_some() {
        return Frame {
            history,
            ..Frame::default()
        };
    }
    let refused = s.refused.is_some() || s.unknown;
    let asking = if refused {
        Asking::Refused
    } else {
        Asking::Open
    };
    let bar = asking.bar(view);
    let mut lines = Vec::new();
    let mut cursor = None;
    let mut marking = None;
    let mut focus = 0..0;
    let pairs: Vec<(String, &str)>;
    match s.q {
        Q::Choice => {
            lines.push(format!("{}  {WHAT}", asking.lead(view)));
            for (at, name) in CHOICES.iter().enumerate() {
                let row = frame::choice_row(view, asking, at == s.at, name);
                if at == s.at {
                    lines.push(marked(view, row));
                    marking = Some(lines.len() - 1);
                    focus = lines.len() - 1..lines.len();
                } else {
                    lines.push(row);
                }
            }
            pairs = vec![
                (Glyph::UpDown.text(view.unicode).to_owned(), "move"),
                ("Enter".to_owned(), "choose"),
                ("Esc".to_owned(), "cancel"),
            ];
        }
        Q::Path => {
            if refused {
                lines.push(format!(
                    "{}  {}",
                    asking.lead(view),
                    paint(view, Style::Mark(Mark::Warning), REFUSED)
                ));
                let reason = s.refused.as_deref().unwrap_or(UNKNOWN_KEY);
                lines.push(format!(
                    "{bar}  {}",
                    paint(
                        view,
                        Style::Note,
                        &frame::cut(view, &line(view, reason), frame::BODY)
                    )
                ));
            } else {
                lines.push(format!("{}  {WHICH}", asking.lead(view)));
            }
            let shown = tail(view, &line(view, &s.text), frame::BODY);
            let before = format!("{bar}  {shown}");
            lines.push(before.clone());
            cursor = Some(Cursor {
                row: lines.len() - 1,
                before,
            });
            focus = 0..lines.len();
            pairs = vec![("Enter".to_owned(), "keep"), ("Esc".to_owned(), hint(s))];
        }
    }
    let pairs: Vec<(&str, &str)> = pairs
        .iter()
        .map(|(key, label)| (key.as_str(), *label))
        .collect();
    lines.push(format!(
        "{}  {}",
        asking.corner(view),
        frame::keys_line(view, &pairs)
    ));
    Frame {
        history,
        open: lines,
        cursor,
        marked: marking,
        focus,
    }
}

pub fn end_line(view: &View, end: &End, typed_text: &str) -> Vec<String> {
    let text = match end {
        End::Nothing => NOTHING_KEPT.to_owned(),
        End::Typed => TYPE_THE_NOTE.to_owned(),
        End::Editor => OPENING.to_owned(),
        End::File(_) => {
            let shown = line(view, typed_text);
            let room = frame::BODY - "Keeping .".len();
            format!("Keeping {}.", tail(view, &shown, room))
        }
    };
    Block::End(text).lines(view)
}

fn turn(
    session: &mut dyn Session,
    view: &View,
    var: &dyn Fn(&str) -> Option<OsString>,
) -> (State, io::Result<bool>) {
    let mut state = start();
    loop {
        if session.hung_up() {
            state.end = Some(End::Nothing);
            return (state, Ok(true));
        }
        if let Err(error) = session.draw(&render(&state, view)) {
            return (state, Err(error));
        }
        if state.end.is_some() {
            return (state, Ok(false));
        }
        match session.next() {
            Ok(Input::Key(key)) => state = step(state, key, var),
            Ok(Input::Wake) => {}
            Ok(Input::End) => {
                state.end = Some(End::Nothing);
                return (state, Ok(true));
            }
            Err(error) => return (state, Err(error)),
        }
    }
}

fn failed(error: &io::Error) -> Failure {
    Failure::Refused(sanitize(&bilbo_settings::fault::words(error)))
}

fn converse(
    terminal: &dyn Terminal,
    escape: Duration,
    var: &dyn Fn(&str) -> Option<OsString>,
) -> Result<State, Failure> {
    let mut session = terminal.open(escape).map_err(|error| failed(&error))?;
    let view = terminal.view();
    let (state, looped) = turn(&mut *session, &view, var);
    let closed = session.close();
    if matches!(looped, Ok(true)) {
        if closed.is_ok()
            && let Some(end) = &state.end
        {
            let _ = terminal.print(&end_line(&view, end, &state.text));
        }
        return Ok(state);
    }
    closed.map_err(|error| Failure::Refused(sanitize(&terminal::not_back(&error))))?;
    looped.map_err(|error| failed(&error))?;
    if let Some(end) = &state.end {
        terminal
            .print(&end_line(&view, end, &state.text))
            .map_err(|error| failed(&error))?;
    }
    Ok(state)
}

pub fn ask(env: &mut Env, escape: Duration, ways: &mut dyn Ways) -> Result<Outcome, Failure> {
    let Some(terminal) = env.terminal.take() else {
        return Ok(Outcome::new(""));
    };
    let var = std::rc::Rc::clone(&env.var);
    let state = converse(&*terminal, escape, &*var);
    env.terminal = Some(terminal);
    let Some(end) = state?.end else {
        return Ok(Outcome::new(""));
    };
    match end {
        End::Nothing => Ok(Outcome::new("")),
        End::Typed => {
            let stdin = std::mem::replace(&mut env.stdin, Box::new(io::empty()));
            ways.typed(env, &mut io::BufReader::new(stdin))
        }
        End::Editor => ways.editor(env),
        End::File(path) => ways.file(env, path),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::ffi::OsString;
    use std::io::{self, BufRead};
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::{CHOICES, End, Q, State, Ways, ask, end_line, render, start, step};
    use crate::console::env::{Env, Who};
    use crate::console::keys::Key;
    use crate::console::outcome::{Failure, Outcome};
    use crate::console::terminal::{Frame, Input, Session, Spinning, Terminal, Waker};
    use crate::console::view::View;

    fn var(home: Option<&'static str>) -> impl Fn(&str) -> Option<OsString> {
        move |name| (name == "HOME").then(|| home.map(OsString::from)).flatten()
    }

    fn pressed(keys: &[Key], home: Option<&'static str>) -> State {
        let home = var(home);
        keys.iter().fold(start(), |s, key| step(s, *key, &home))
    }

    fn typed(text: &str) -> Vec<Key> {
        text.chars().map(Key::Char).collect()
    }

    fn painted() -> View {
        View {
            columns: 80,
            home: None,
            ..View::HUMAN
        }
    }

    fn unpainted() -> View {
        View {
            paint: false,
            ..painted()
        }
    }

    fn rows(frame: &Frame) -> Vec<String> {
        frame
            .open
            .iter()
            .map(|row| crate::console::frame::plain(row))
            .collect()
    }

    #[test]
    fn each_key_moves_the_question_as_its_table_says() {
        let at_the_path = [Key::Down, Key::Down, Key::Enter];
        let cases: [(&[Key], Q, usize, Option<End>); 12] = [
            (&[], Q::Choice, 0, None),
            (&[Key::Down], Q::Choice, 1, None),
            (&[Key::Up], Q::Choice, 2, None),
            (&[Key::Down, Key::Down, Key::Down], Q::Choice, 0, None),
            (&[Key::Left, Key::Tab, Key::Char('x')], Q::Choice, 0, None),
            (&[Key::Enter], Q::Choice, 0, Some(End::Typed)),
            (&[Key::Down, Key::Enter], Q::Choice, 1, Some(End::Editor)),
            (&at_the_path, Q::Path, 2, None),
            (&[Key::Esc], Q::Choice, 0, Some(End::Nothing)),
            (&[Key::CtrlC], Q::Choice, 0, Some(End::Nothing)),
            (&[Key::CtrlD], Q::Choice, 0, None),
            (
                &[Key::Down, Key::CtrlD, Key::Enter],
                Q::Choice,
                1,
                Some(End::Editor),
            ),
        ];
        for (keys, q, at, end) in cases {
            let s = pressed(keys, None);
            assert_eq!((s.q, s.at, s.end), (q, at, end), "{keys:?}");
        }
        for (keys, end) in [
            (vec![Key::Esc], Some(End::Nothing)),
            (vec![Key::CtrlC], Some(End::Nothing)),
            (vec![Key::Enter], Some(End::Nothing)),
            (typed("a"), None),
            ([typed("ab"), vec![Key::Esc]].concat(), None),
            (
                [typed("ab"), vec![Key::Esc, Key::Esc]].concat(),
                Some(End::Nothing),
            ),
            ([typed("ab"), vec![Key::CtrlC]].concat(), Some(End::Nothing)),
            (
                [typed("/x y"), vec![Key::Enter]].concat(),
                Some(End::File(PathBuf::from("/x y"))),
            ),
            (
                [
                    typed("/x"),
                    vec![Key::Backspace, Key::Backspace, Key::Enter],
                ]
                .concat(),
                Some(End::Nothing),
            ),
        ] {
            let all = [&at_the_path[..], &keys].concat();
            let s = pressed(&all, Some("/home/me"));
            assert_eq!(s.end, end, "{keys:?}");
        }
        let typed_home = [&at_the_path[..], &typed("~/notes"), &[Key::Enter]].concat();
        assert_eq!(
            pressed(&typed_home, Some("/home/me")).end,
            Some(End::File(PathBuf::from("/home/me/notes")))
        );
        let refused = pressed(&typed_home, None);
        assert_eq!(refused.end, None);
        assert_eq!(
            refused.refused.as_deref(),
            Some("'~/notes' needs HOME, which is not set")
        );
        let again = step(refused, Key::Char('x'), &var(None));
        assert_eq!(again.refused, None);
    }

    #[test]
    fn each_state_has_its_frame() {
        let choice = rows(&render(&start(), &unpainted()));
        assert_eq!(
            choice,
            [
                "◈  What should bilbo keep?",
                "│  ◉ A note typed here  ‹",
                "│  ○ A note written in the editor",
                "│  ○ A file or folder",
                "└  ↑↓ move · Enter choose · Esc cancel",
            ]
        );
        let ascii = View {
            unicode: false,
            ..unpainted()
        };
        let drawn = rows(&render(&start(), &ascii));
        assert!(
            drawn[1].starts_with("|  (*) A note typed here"),
            "{drawn:?}"
        );
        assert!(drawn[2].starts_with("|  ( ) A note written"), "{drawn:?}");
        assert!(
            drawn[4].contains("Up/Down move") || drawn[4].contains("move"),
            "{drawn:?}"
        );
        let at_the_path = [Key::Down, Key::Down, Key::Enter];
        let open = pressed(&at_the_path, None);
        let frame = render(&open, &unpainted());
        assert_eq!(
            rows(&frame),
            [
                "◈  Which file or folder?",
                "│  ",
                "└  Enter keep · Esc cancel"
            ]
        );
        assert_eq!(
            frame
                .history
                .iter()
                .map(|block| block
                    .iter()
                    .map(|row| crate::console::frame::plain(row))
                    .collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            [
                vec!["┌  bilbo remember".to_owned(), "│".to_owned()],
                vec![
                    "◇  What should bilbo keep?".to_owned(),
                    "│  A file or folder".to_owned(),
                    "│".to_owned()
                ]
            ]
        );
        let home = var(None);
        let refused = [&at_the_path[..], &typed("~/x"), &[Key::Enter]]
            .concat()
            .iter()
            .fold(start(), |s, key| step(s, *key, &home));
        assert_eq!(
            rows(&render(&refused, &unpainted())),
            [
                "▲  bilbo can't use that path.",
                "│  '~/x' needs HOME, which is not set",
                "│  ~/x",
                "└  Enter keep · Esc clear"
            ]
        );
        let ends = [
            (End::Nothing, "└  Nothing kept."),
            (
                End::Typed,
                "└  Type the note, then Ctrl-D on a line of its own.",
            ),
            (End::Editor, "└  Opening the editor."),
            (
                End::File(PathBuf::from("~/notes/garden.md")),
                "└  Keeping ~/notes/garden.md.",
            ),
        ];
        for (end, line) in ends {
            let said: Vec<String> = end_line(&unpainted(), &end, "~/notes/garden.md");
            assert_eq!(said, [line]);
        }
        for keys in [
            vec![],
            vec![Key::Down, Key::Down, Key::Enter],
            [at_the_path.to_vec(), typed(&"é".repeat(200))].concat(),
        ] {
            let s = keys.iter().fold(start(), |s, key| step(s, *key, &home));
            for view in [painted(), unpainted()] {
                for row in render(&s, &view).open {
                    assert!(
                        crate::console::frame::plain(&row).chars().count()
                            <= crate::console::frame::WIDTH,
                        "{row}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_hint_says_what_esc_does_now() {
        let at_the_path = [Key::Down, Key::Down, Key::Enter];
        let hint = |keys: &[Key]| {
            let s = pressed(&[&at_the_path[..], keys].concat(), None);
            rows(&render(&s, &unpainted()))
                .last()
                .cloned()
                .expect("a row")
        };
        assert_eq!(hint(&[]), "└  Enter keep · Esc cancel");
        assert_eq!(hint(&typed("a")), "└  Enter keep · Esc clear");
        assert_eq!(hint(&[Key::Other]), "└  Enter keep · Esc clear");
        assert_eq!(
            hint(&[Key::Char('a'), Key::Backspace]),
            "└  Enter keep · Esc cancel"
        );
    }

    #[test]
    fn a_key_the_line_does_not_know_refuses_the_path() {
        let at_the_path = [Key::Down, Key::Down, Key::Enter];
        let with = |keys: &[Key]| pressed(&[&at_the_path[..], keys].concat(), Some("/home/me"));
        let mixed = with(&[Key::Char('a'), Key::Other, Key::Char('b'), Key::Enter]);
        assert_eq!((mixed.end.clone(), mixed.unknown), (None, true));
        assert_eq!(mixed.text, "ab");
        let shown = rows(&render(&mixed, &unpainted()));
        assert_eq!(shown[0], "▲  bilbo can't use that path.");
        assert_eq!(
            shown[1],
            "│  it holds a key or a byte that is no text; Esc clears it"
        );
        let cleared = step(mixed, Key::Esc, &var(Some("/home/me")));
        assert_eq!((cleared.text.as_str(), cleared.unknown), ("", false));
        let again = [typed("ab"), vec![Key::Enter]].concat();
        let cleared = [
            &at_the_path[..],
            &[Key::Char('a'), Key::Other, Key::Esc],
            &again,
        ]
        .concat();
        assert_eq!(
            pressed(&cleared, Some("/home/me")).end,
            Some(End::File(PathBuf::from("ab")))
        );
        let alone = with(&[Key::Other]);
        assert_eq!(alone.text, "");
        let shown = rows(&render(&alone, &unpainted()));
        assert_eq!(
            shown.last().map(String::as_str),
            Some("└  Enter keep · Esc clear")
        );
        assert_eq!(step(alone.clone(), Key::Enter, &var(None)).end, None);
        let cleared = step(alone, Key::Esc, &var(None));
        assert_eq!(
            rows(&render(&cleared, &unpainted()))
                .last()
                .map(String::as_str),
            Some("└  Enter keep · Esc cancel")
        );
        assert_eq!(step(cleared, Key::Esc, &var(None)).end, Some(End::Nothing));
    }

    #[test]
    fn a_long_path_is_cut_in_the_frame_and_whole_in_the_call() {
        let long = format!("/home/me/\u{202e}{}", "a".repeat(200));
        let at_the_path = [Key::Down, Key::Down, Key::Enter];
        let all = [&at_the_path[..], &typed(&long), &[Key::Enter]].concat();
        let home = var(Some("/home/me"));
        let typing = all[..all.len() - 1]
            .iter()
            .fold(start(), |s, key| step(s, *key, &home));
        for view in [painted(), unpainted()] {
            for row in render(&typing, &view).open {
                let plain = crate::console::frame::plain(&row);
                assert!(
                    plain.chars().count() <= crate::console::frame::WIDTH,
                    "{plain}"
                );
                assert!(!plain.contains('\u{202e}'), "{plain}");
            }
        }
        let done = step(typing, Key::Enter, &home);
        assert_eq!(done.end, Some(End::File(PathBuf::from(&long))));
        for view in [painted(), unpainted()] {
            let frame = render(&done, &view);
            for block in &frame.history {
                for row in block {
                    let plain = crate::console::frame::plain(row);
                    assert!(
                        plain.chars().count() <= crate::console::frame::WIDTH,
                        "{plain}"
                    );
                    assert!(!plain.contains('\u{202e}'), "{plain}");
                }
            }
            let end = end_line(&view, done.end.as_ref().expect("an end"), &done.text);
            assert_eq!(end.len(), 1);
            let plain = crate::console::frame::plain(&end[0]);
            assert!(
                plain.chars().count() <= crate::console::frame::WIDTH,
                "{plain}"
            );
            assert!(plain.starts_with("└  Keeping "), "{plain}");
            assert!(!plain.contains('\u{202e}'), "{plain}");
        }
    }

    type Log = Arc<Mutex<Vec<String>>>;

    #[derive(Clone, Copy, Default)]
    struct Faults {
        close: bool,
        print: bool,
        draw_from: Option<usize>,
        hangs_up_at: Option<usize>,
    }

    struct Floor {
        keys: Arc<Mutex<VecDeque<Input>>>,
        log: Log,
        faults: Faults,
        frames: Arc<Mutex<Vec<Frame>>>,
    }

    struct Seat {
        keys: Arc<Mutex<VecDeque<Input>>>,
        log: Log,
        faults: Faults,
        frames: Arc<Mutex<Vec<Frame>>>,
        nexts: std::sync::atomic::AtomicUsize,
    }

    impl Session for Seat {
        fn next(&mut self) -> io::Result<Input> {
            self.nexts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.log.lock().expect("held").push("next".to_owned());
            Ok(self
                .keys
                .lock()
                .expect("held")
                .pop_front()
                .unwrap_or(Input::End))
        }
        fn draw(&mut self, frame: &Frame) -> io::Result<()> {
            self.log.lock().expect("held").push("draw".to_owned());
            let mut frames = self.frames.lock().expect("held");
            if self
                .faults
                .draw_from
                .is_some_and(|from| frames.len() + 1 >= from)
            {
                return Err(io::Error::from_raw_os_error(5));
            }
            frames.push(frame.clone());
            Ok(())
        }
        fn waker(&self) -> Waker {
            Waker::new(|| {})
        }
        fn hung_up(&self) -> bool {
            self.faults
                .hangs_up_at
                .is_some_and(|at| self.nexts.load(std::sync::atomic::Ordering::SeqCst) >= at)
        }
        fn close(&mut self) -> io::Result<()> {
            self.log.lock().expect("held").push("close".to_owned());
            if self.faults.close {
                Err(io::Error::from_raw_os_error(25))
            } else {
                Ok(())
            }
        }
    }

    struct Quiet;

    impl Spinning for Quiet {
        fn say(&self, _text: &str) {}
        fn stop(self: Box<Self>) -> io::Result<()> {
            Ok(())
        }
    }

    impl Terminal for Floor {
        fn open(&self, _escape: Duration) -> io::Result<Box<dyn Session>> {
            Ok(Box::new(Seat {
                keys: Arc::clone(&self.keys),
                log: Arc::clone(&self.log),
                faults: self.faults,
                frames: Arc::clone(&self.frames),
                nexts: std::sync::atomic::AtomicUsize::new(0),
            }))
        }
        fn print(&self, lines: &[String]) -> io::Result<()> {
            if self.faults.print {
                self.log
                    .lock()
                    .expect("held")
                    .push("print failed".to_owned());
                return Err(io::Error::from_raw_os_error(32));
            }
            let plain: Vec<String> = lines
                .iter()
                .map(|line| crate::console::frame::plain(line))
                .collect();
            self.log
                .lock()
                .expect("held")
                .push(format!("print {}", plain.join("|")));
            Ok(())
        }
        fn spin(
            &self,
            _every: Duration,
            _wait: Option<Duration>,
            _text: &str,
        ) -> io::Result<Box<dyn Spinning>> {
            Ok(Box::new(Quiet))
        }
        fn view(&self) -> View {
            View {
                paint: false,
                ..View::HUMAN
            }
        }
    }

    struct Recorded {
        log: Log,
        left: Arc<Mutex<Vec<u8>>>,
    }

    impl Ways for Recorded {
        fn typed(&mut self, _: &mut Env, input: &mut dyn BufRead) -> Result<Outcome, Failure> {
            self.log.lock().expect("held").push("way typed".to_owned());
            input
                .read_to_end(&mut self.left.lock().expect("held"))
                .expect("the note");
            Ok(Outcome::new(""))
        }
        fn editor(&mut self, _: &mut Env) -> Result<Outcome, Failure> {
            self.log.lock().expect("held").push("way editor".to_owned());
            Ok(Outcome::new(""))
        }
        fn file(&mut self, _: &mut Env, target: PathBuf) -> Result<Outcome, Failure> {
            self.log
                .lock()
                .expect("held")
                .push(format!("way file {}", target.display()));
            Ok(Outcome::new(""))
        }
    }

    struct Run {
        result: Result<Outcome, Failure>,
        log: Vec<String>,
        frames: Vec<Frame>,
        note: Vec<u8>,
    }

    fn walk(keys: Vec<Input>, close_fails: bool, home: Option<&'static str>) -> Run {
        let faults = Faults {
            close: close_fails,
            ..Faults::default()
        };
        walk_with(keys, faults, home)
    }

    fn walk_with(keys: Vec<Input>, faults: Faults, home: Option<&'static str>) -> Run {
        let log: Log = Log::default();
        let frames = Arc::new(Mutex::new(Vec::new()));
        let floor = Floor {
            keys: Arc::new(Mutex::new(keys.into())),
            log: Arc::clone(&log),
            faults,
            frames: Arc::clone(&frames),
        };
        let home = home.map(OsString::from);
        let mut env = Env {
            var: Rc::new(move |name| (name == "HOME").then(|| home.clone()).flatten()),
            stdin: Box::new(io::Cursor::new(b"the note\n".to_vec())),
            who: Who::Person,
            program: None,
            terminal: Some(Rc::new(floor)),
            notice: Box::new(|_| {}),
        };
        let left = Arc::new(Mutex::new(Vec::new()));
        let mut ways = Recorded {
            log: Arc::clone(&log),
            left: Arc::clone(&left),
        };
        let result = ask(&mut env, Duration::from_millis(50), &mut ways);
        assert!(env.terminal.is_some(), "the terminal is handed back");
        let log = log.lock().expect("held").clone();
        let frames = frames.lock().expect("held").clone();
        let note = left.lock().expect("held").clone();
        Run {
            result,
            log,
            frames,
            note,
        }
    }

    fn keys(list: &[Key]) -> Vec<Input> {
        list.iter().map(|key| Input::Key(*key)).collect()
    }

    fn calls(run: &Run) -> Vec<&str> {
        run.log
            .iter()
            .map(String::as_str)
            .filter(|call| *call != "next" && *call != "draw")
            .collect()
    }

    #[test]
    fn the_session_is_closed_before_the_end_line_and_before_a_way_is_taken() {
        let run = walk(keys(&[Key::Enter]), false, None);
        assert!(run.result.is_ok());
        assert_eq!(
            calls(&run),
            [
                "close",
                "print └  Type the note, then Ctrl-D on a line of its own.",
                "way typed"
            ]
        );
        assert_eq!(run.note, b"the note\n");
        let run = walk(keys(&[Key::Down, Key::Enter]), false, None);
        assert_eq!(
            calls(&run),
            ["close", "print └  Opening the editor.", "way editor"]
        );
        let at_the_path = [Key::Down, Key::Down, Key::Enter];
        let run = walk(
            keys(&[&at_the_path[..], &typed("~/notes"), &[Key::Enter]].concat()),
            false,
            Some("/home/me"),
        );
        assert_eq!(
            calls(&run),
            [
                "close",
                "print └  Keeping ~/notes.",
                "way file /home/me/notes"
            ]
        );
        let cancelled = walk(keys(&[Key::Esc]), false, None);
        assert_eq!(calls(&cancelled), ["close", "print └  Nothing kept."]);
        assert!(cancelled.result.is_ok());

        let failing = walk(keys(&[Key::Enter]), true, None);
        assert_eq!(calls(&failing), ["close"]);
        match failing.result {
            Err(Failure::Refused(said)) => assert_eq!(
                said,
                "the terminal could not be put back as it was: inappropriate ioctl for device; run stty sane"
            ),
            other => panic!("{other:?}"),
        }
        let failing = walk(keys(&[Key::Down, Key::Enter]), true, None);
        assert_eq!(calls(&failing), ["close"]);
        let hung_up = walk(Vec::new(), true, None);
        assert!(hung_up.result.is_ok(), "{:?}", hung_up.result.err());
        assert!(!calls(&hung_up).contains(&"way typed"));
        let hung_up = walk(keys(&[Key::Down, Key::Down, Key::Enter]), true, None);
        assert!(hung_up.result.is_ok());
        assert_eq!(
            calls(&hung_up)
                .iter()
                .filter(|call| call.starts_with("way"))
                .count(),
            0
        );
    }

    #[test]
    fn a_print_that_fails_ends_the_run_before_any_way_is_taken_except_at_the_end_of_input() {
        let faults = Faults {
            print: true,
            ..Faults::default()
        };
        for enter in [vec![Key::Enter], vec![Key::Down, Key::Enter]] {
            let run = walk_with(keys(&enter), faults, None);
            assert!(
                matches!(&run.result, Err(Failure::Refused(said)) if said == "the reader went away"),
                "{enter:?}"
            );
            assert!(
                run.log.iter().all(|call| !call.starts_with("way")),
                "{:?}",
                run.log
            );
        }
        let at_the_path = [Key::Down, Key::Down, Key::Enter];
        let file = walk_with(
            keys(&[&at_the_path[..], &typed("/x"), &[Key::Enter]].concat()),
            faults,
            None,
        );
        assert!(file.result.is_err());
        assert!(file.log.iter().all(|call| !call.starts_with("way")));
        let hung_up = walk_with(Vec::new(), faults, None);
        assert!(hung_up.result.is_ok());
    }

    #[test]
    fn after_the_end_of_input_with_a_close_that_failed_no_end_line_is_tried_and_every_other_exit_says_stty()
     {
        let both = Faults {
            close: true,
            ..Faults::default()
        };
        let hung_up = walk_with(Vec::new(), both, None);
        assert!(hung_up.result.is_ok());
        assert!(
            hung_up.log.iter().all(|call| !call.starts_with("print")),
            "{:?}",
            hung_up.log
        );
        let broken = Faults {
            close: true,
            draw_from: Some(2),
            ..Faults::default()
        };
        for keys in [keys(&[Key::Down, Key::Down]), keys(&[Key::Down, Key::Esc])] {
            let run = walk_with(keys, broken, None);
            match run.result {
                Err(Failure::Refused(said)) => assert!(said.ends_with("run stty sane"), "{said}"),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_known_end_of_input_comes_before_the_keys_queued_ahead_of_it_and_nothing_is_drawn_after() {
        let at_the_path = keys(&[Key::Down, Key::Down, Key::Enter]);
        let mut two_bytes = at_the_path;
        two_bytes.push(Input::Key(Key::Other));
        two_bytes.push(Input::Key(Key::Other));
        two_bytes.push(Input::End);
        let faults = Faults {
            draw_from: Some(5),
            hangs_up_at: Some(4),
            ..Faults::default()
        };
        let run = walk_with(two_bytes, faults, None);
        assert!(run.result.is_ok(), "{:?}", run.result.err());
        assert!(run.log.iter().all(|call| !call.starts_with("way")));
        let draws = run.log.iter().filter(|call| *call == "draw").count();
        assert_eq!(
            draws, 4,
            "no draw was tried after the end was known: {:?}",
            run.log
        );
        assert_eq!(
            run.log.iter().filter(|call| *call == "next").count(),
            4,
            "and no key was asked for after it"
        );
    }

    #[test]
    fn a_draw_that_fails_closes_the_session_at_once_and_asks_for_no_key() {
        let early = Faults {
            draw_from: Some(2),
            ..Faults::default()
        };
        let broken = walk_with(keys(&[Key::Down, Key::Down, Key::Down]), early, None);
        assert!(
            matches!(&broken.result, Err(Failure::Refused(said)) if said == "input/output error")
        );
        assert_eq!(
            broken.log.iter().filter(|call| *call == "next").count(),
            1,
            "{:?}",
            broken.log
        );
        assert_eq!(broken.log.last().map(String::as_str), Some("close"));
        let stuck = Faults {
            close: true,
            ..early
        };
        match walk_with(keys(&[Key::Down, Key::Down]), stuck, None).result {
            Err(Failure::Refused(said)) => assert!(said.ends_with("run stty sane"), "{said}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_long_path_reaches_the_way_whole_and_is_shown_escaped_in_the_fold_and_the_end_line() {
        let at_the_path = [Key::Down, Key::Down, Key::Enter];
        for long in [
            format!("/home/me/\u{202e}{}", "a".repeat(200)),
            format!("/home/me/{}\u{202e}x", "a".repeat(200)),
        ] {
            let run = walk(
                keys(&[&at_the_path[..], &typed(&long), &[Key::Enter]].concat()),
                false,
                Some("/home/me"),
            );
            assert!(run.result.is_ok());
            let ways: Vec<&String> = run.log.iter().filter(|c| c.starts_with("way")).collect();
            assert_eq!(ways, [&format!("way file {long}")]);
            let last = run.frames.last().expect("a last frame");
            let folded: Vec<String> = last
                .history
                .iter()
                .flatten()
                .map(|row| crate::console::frame::plain(row))
                .collect();
            let printed = run
                .log
                .iter()
                .find(|call| call.starts_with("print"))
                .expect("the end line");
            let escaped = "\\u{202e}";
            let start_case = long.contains("\u{202e}a");
            if start_case {
                assert!(folded.iter().any(|row| row.contains(escaped)), "{folded:?}");
            } else {
                assert!(printed.contains(escaped), "{printed}");
            }
            assert!(folded.iter().all(|row| !row.contains('\u{202e}')));
            assert!(!printed.contains('\u{202e}'));
        }
    }

    #[test]
    fn a_key_the_line_does_not_take_holds_enter_until_the_line_is_cleared() {
        let at_the_path = [Key::Down, Key::Down, Key::Enter];
        for key in [
            Key::Tab,
            Key::Up,
            Key::Down,
            Key::Left,
            Key::Right,
            Key::Other,
        ] {
            let pasted = [
                &at_the_path[..],
                &typed("a"),
                &[key],
                &typed("b"),
                &[Key::Enter],
            ]
            .concat();
            let held = pressed(&pasted, Some("/home/me"));
            assert_eq!(held.end, None, "{key:?}");
            assert_eq!(held.text, "ab");
            let cleared = [&pasted[..], &[Key::Esc], &typed("ab"), &[Key::Enter]].concat();
            assert_eq!(
                pressed(&cleared, Some("/home/me")).end,
                Some(End::File(PathBuf::from("ab"))),
                "{key:?}"
            );
        }
        let kept = [&at_the_path[..], &[Key::CtrlD], &typed("a"), &[Key::Enter]].concat();
        assert_eq!(
            pressed(&kept, Some("/home/me")).end,
            Some(End::File(PathBuf::from("a"))),
            "Ctrl-D does nothing, as it does elsewhere"
        );
    }

    #[test]
    fn while_a_key_is_refused_the_screen_gives_its_reason_not_an_earlier_folders() {
        let at_the_path = [Key::Down, Key::Down, Key::Enter];
        let home = var(None);
        let walk = |keys: &[Key]| {
            [&at_the_path[..], keys]
                .concat()
                .iter()
                .fold(start(), |s, key| step(s, *key, &home))
        };
        let folder = walk(&[Key::Char('~'), Key::Char('/'), Key::Char('x'), Key::Enter]);
        let shown = rows(&render(&folder, &unpainted()));
        assert_eq!(
            shown[1], "│  '~/x' needs HOME, which is not set",
            "{shown:?}"
        );
        let held = step(
            walk(&[
                Key::Char('~'),
                Key::Char('/'),
                Key::Char('x'),
                Key::Enter,
                Key::Tab,
            ]),
            Key::Enter,
            &home,
        );
        assert!(held.unknown);
        assert_eq!(held.end, None, "Enter is held");
        let shown = rows(&render(&held, &unpainted()));
        assert_eq!(
            shown[1], "│  it holds a key or a byte that is no text; Esc clears it",
            "{shown:?}"
        );
    }

    #[test]
    fn what_was_read_after_the_accepting_key_is_dropped() {
        let alone = walk(keys(&[Key::Enter]), false, None);
        let with_tail = walk(
            keys(&[Key::Enter, Key::Char('7'), Key::Char('Z'), Key::Char('Z')]),
            false,
            None,
        );
        assert_eq!(calls(&with_tail), calls(&alone));
        assert_eq!(with_tail.frames, alone.frames);
        assert_eq!(
            with_tail.log.iter().filter(|call| *call == "next").count(),
            1,
            "the prompt asks for no key after the accepting one"
        );
        assert_eq!(with_tail.note, b"the note\n");
        assert_eq!(
            with_tail
                .log
                .iter()
                .filter(|call| call.starts_with("way"))
                .count(),
            1
        );
    }

    #[test]
    fn a_path_answer_takes_the_way_a_direct_target_takes() {
        let at_the_path = [Key::Down, Key::Down, Key::Enter];
        for (answer, path) in [
            ("~/notes", "/home/me/notes"),
            ("/etc/x y", "/etc/x y"),
            ("notes/../x", "notes/../x"),
        ] {
            let run = walk(
                keys(&[&at_the_path[..], &typed(answer), &[Key::Enter]].concat()),
                false,
                Some("/home/me"),
            );
            assert!(run.result.is_ok());
            let ways: Vec<&String> = run
                .log
                .iter()
                .filter(|call| call.starts_with("way"))
                .collect();
            assert_eq!(ways, [&format!("way file {path}")], "{answer}");
        }
        let _ = CHOICES;
    }
}
