use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bilbo_cli::console::keys::Key;
use bilbo_cli::console::terminal::{Frame, Input, Session, Spinning, Terminal, Waker};
use bilbo_cli::console::view::View;

type Probe = Arc<dyn Fn(&str) + Send + Sync>;

pub enum Item {
    Input(Input),
    Do(Box<dyn FnOnce() + Send>),
}

#[derive(Default)]
struct Inside {
    items: VecDeque<Item>,
    frames: Vec<Frame>,
    printed: Vec<String>,
    spins: Vec<String>,
    opens: usize,
    stop_fails: bool,
    print_fails: bool,
    on_spin: Option<Probe>,
}

#[derive(Clone, Default)]
pub struct Scripted {
    inside: Arc<Mutex<Inside>>,
}

pub fn keys(parts: &[&str]) -> Vec<Item> {
    parts
        .iter()
        .flat_map(|part| match *part {
            "up" => vec![Key::Up],
            "down" => vec![Key::Down],
            "left" => vec![Key::Left],
            "right" => vec![Key::Right],
            "enter" => vec![Key::Enter],
            "backspace" => vec![Key::Backspace],
            "esc" => vec![Key::Esc],
            "ctrl-c" => vec![Key::CtrlC],
            "tab" => vec![Key::Tab],
            text => text.chars().map(Key::Char).collect(),
        })
        .map(|key| Item::Input(Input::Key(key)))
        .collect()
}

impl Scripted {
    pub fn new(items: Vec<Item>) -> Scripted {
        let scripted = Scripted::default();
        scripted.inside.lock().expect("held").items = items.into();
        scripted
    }

    pub fn on_spin(self, probe: impl Fn(&str) + Send + Sync + 'static) -> Scripted {
        self.inside.lock().expect("held").on_spin = Some(Arc::new(probe));
        self
    }

    pub fn failing_print(self) -> Scripted {
        self.inside.lock().expect("held").print_fails = true;
        self
    }

    pub fn failing_stop(self) -> Scripted {
        self.inside.lock().expect("held").stop_fails = true;
        self
    }

    pub fn opens(&self) -> usize {
        self.inside.lock().expect("held").opens
    }

    pub fn spins(&self) -> Vec<String> {
        self.inside.lock().expect("held").spins.clone()
    }

    pub fn last_lines(&self) -> Vec<String> {
        let inside = self.inside.lock().expect("held");
        inside
            .frames
            .iter()
            .filter_map(|frame| frame.open.last().cloned())
            .collect()
    }

    pub fn everything(&self) -> Vec<String> {
        let inside = self.inside.lock().expect("held");
        let mut lines = Vec::new();
        for frame in &inside.frames {
            lines.extend(frame.history.iter().flatten().cloned());
            lines.extend(frame.open.iter().cloned());
            lines.extend(frame.cursor.iter().map(|cursor| cursor.before.clone()));
        }
        lines.extend(inside.printed.iter().cloned());
        lines.extend(inside.spins.iter().cloned());
        lines
    }

    pub fn screen(&self) -> Vec<String> {
        let inside = self.inside.lock().expect("held");
        let mut lines: Vec<String> = inside
            .frames
            .last()
            .map(|frame| {
                frame
                    .history
                    .iter()
                    .flatten()
                    .chain(frame.open.iter())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        lines.extend(inside.printed.iter().cloned());
        lines
    }
}

struct Seat(Arc<Mutex<Inside>>, bool);

impl Session for Seat {
    fn pending(&mut self, waiting: bool) {
        self.1 = waiting;
    }

    fn next(&mut self) -> io::Result<Input> {
        let mut waited = 0;
        while self.1
            && !matches!(
                self.0.lock().expect("held").items.front(),
                Some(Item::Input(Input::Wake))
            )
        {
            waited += 1;
            assert!(waited < 10_000, "the worker never answered");
            std::thread::sleep(Duration::from_millis(1));
        }
        loop {
            let item = self.0.lock().expect("held").items.pop_front();
            match item {
                None => panic!("the script has no input left"),
                Some(Item::Input(input)) => return Ok(input),
                Some(Item::Do(act)) => act(),
            }
        }
    }

    fn draw(&mut self, frame: &Frame) -> io::Result<()> {
        self.0.lock().expect("held").frames.push(frame.clone());
        Ok(())
    }

    fn waker(&self) -> Waker {
        let inside = Arc::clone(&self.0);
        Waker::new(move || {
            inside
                .lock()
                .expect("held")
                .items
                .push_front(Item::Input(Input::Wake));
        })
    }

    fn close(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Turning(Arc<Mutex<Inside>>);

impl Spinning for Turning {
    fn say(&self, text: &str) {
        let probe = self.0.lock().expect("held").on_spin.clone();
        if let Some(probe) = probe {
            probe(text);
        }
        self.0.lock().expect("held").spins.push(text.to_owned());
    }

    fn stop(self: Box<Self>) -> io::Result<()> {
        if self.0.lock().expect("held").stop_fails {
            return Err(io::Error::other("the spinner could not be erased"));
        }
        Ok(())
    }
}

impl Terminal for Scripted {
    fn open(&self, _escape: Duration) -> io::Result<Box<dyn Session>> {
        self.inside.lock().expect("held").opens += 1;
        Ok(Box::new(Seat(Arc::clone(&self.inside), false)))
    }

    fn print(&self, lines: &[String]) -> io::Result<()> {
        if self.inside.lock().expect("held").print_fails {
            return Err(io::Error::other("the terminal takes no more writes"));
        }
        self.inside
            .lock()
            .expect("held")
            .printed
            .extend(lines.iter().cloned());
        Ok(())
    }

    fn spin(
        &self,
        _every: Duration,
        _wait: bilbo_cli::console::terminal::Start,
        text: &str,
    ) -> io::Result<Box<dyn Spinning>> {
        self.inside
            .lock()
            .expect("held")
            .spins
            .push(text.to_owned());
        Ok(Box::new(Turning(Arc::clone(&self.inside))))
    }

    fn view(&self) -> View {
        View {
            terminal: true,
            human: true,
            paint: false,
            unicode: true,
            columns: 80,
            home: None,
        }
    }
}
