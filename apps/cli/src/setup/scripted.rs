use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::console::terminal::{Frame, Input, Session, Spinning, Terminal, Waker};
use crate::console::view::View;

pub enum Item {
    Input(Input),
    Do(Box<dyn FnOnce() + Send>),
}

#[derive(Default)]
struct Inside {
    items: VecDeque<Item>,
    frames: Vec<Frame>,
    closes: usize,
    opens: usize,
    draws: usize,
    fail_draw_at: Option<usize>,
}

#[derive(Clone, Default)]
pub struct Scripted {
    inside: Arc<Mutex<Inside>>,
}

impl Scripted {
    pub fn new(items: Vec<Item>) -> Scripted {
        let scripted = Scripted::default();
        scripted.inside.lock().expect("held").items = items.into();
        scripted
    }

    pub fn queue(&self, items: Vec<Item>) {
        self.inside.lock().expect("held").items = items.into();
    }

    pub fn waiting(&self) -> bool {
        matches!(
            self.inside.lock().expect("held").items.front(),
            Some(Item::Input(Input::Wake))
        )
    }

    pub fn failing_at(self, draw: usize) -> Scripted {
        self.inside.lock().expect("held").fail_draw_at = Some(draw);
        self
    }

    pub fn closes(&self) -> usize {
        self.inside.lock().expect("held").closes
    }

    pub fn opens(&self) -> usize {
        self.inside.lock().expect("held").opens
    }

    pub fn frames(&self) -> Vec<Frame> {
        self.inside.lock().expect("held").frames.clone()
    }
}

struct Seat(Arc<Mutex<Inside>>);

impl Session for Seat {
    fn next(&mut self) -> io::Result<Input> {
        loop {
            let item = self.0.lock().expect("held").items.pop_front();
            match item {
                None => return Ok(Input::End),
                Some(Item::Input(input)) => return Ok(input),
                Some(Item::Do(act)) => act(),
            }
        }
    }

    fn draw(&mut self, frame: &Frame) -> io::Result<()> {
        let mut inside = self.0.lock().expect("held");
        inside.draws += 1;
        if inside.fail_draw_at == Some(inside.draws) {
            return Err(io::Error::other("a draw that fails"));
        }
        inside.frames.push(frame.clone());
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
        self.0.lock().expect("held").closes += 1;
        Ok(())
    }
}

struct Turning;

impl Spinning for Turning {
    fn say(&self, _text: &str) {}

    fn stop(self: Box<Self>) -> io::Result<()> {
        Ok(())
    }
}

impl Terminal for Scripted {
    fn open(&self, _escape: Duration) -> io::Result<Box<dyn Session>> {
        self.inside.lock().expect("held").opens += 1;
        Ok(Box::new(Seat(Arc::clone(&self.inside))))
    }

    fn print(&self, _lines: &[String]) -> io::Result<()> {
        Ok(())
    }

    fn spin(
        &self,
        _every: Duration,
        _wait: crate::console::terminal::Start,
        _text: &str,
    ) -> io::Result<Box<dyn Spinning>> {
        Ok(Box::new(Turning))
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
