use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::draw::render;
use super::folders::Listing;
use super::screen::{Input as Step, Job, KeyEnd, Looks, Now, Probed, State, start, step};
use crate::console::keys::Key;
use crate::console::terminal::{Input, Session, Terminal, Waker};

pub enum Arrived {
    Listing(PathBuf, Listing),
    Probed(u64, PathBuf, Probed),
    Key(u64, String, KeyEnd),
}

pub trait Reader {
    fn ask(&mut self, folder: PathBuf);
    fn run(&mut self, job: Job);
    fn arrived(&mut self) -> Vec<Arrived>;
}

pub struct Driven {
    pub state: State,
}

pub fn drive(
    terminal: &dyn Terminal,
    looks: &dyn Looks,
    now: Arc<Now>,
    escape: Duration,
    reader: impl FnOnce(Waker) -> io::Result<Box<dyn Reader>>,
) -> io::Result<Driven> {
    let mut session = terminal.open(escape)?;
    let mut reader = match reader(session.waker()) {
        Ok(reader) => reader,
        Err(error) => {
            let _ = session.close();
            return Err(error);
        }
    };
    let view = terminal.view();
    let looped = turn(&mut *session, looks, now, &view, &mut *reader);
    let closed = session.close();
    let state = looped?;
    closed.map_err(|error| {
        io::Error::new(error.kind(), crate::console::terminal::not_back(&error))
    })?;
    Ok(Driven { state })
}

fn turn(
    session: &mut dyn Session,
    looks: &dyn Looks,
    now: Arc<Now>,
    view: &crate::console::view::View,
    reader: &mut dyn Reader,
) -> io::Result<State> {
    let mut state = start(now, looks);
    let mut ahead: VecDeque<Key> = VecDeque::new();
    loop {
        session.draw(&render(&state, view))?;
        if state.ended || state.q == super::screen::Q::Run {
            return Ok(state);
        }
        let steps = if state.waiting.is_none() && !ahead.is_empty() {
            ahead.pop_front().map(Step::Key).into_iter().collect()
        } else {
            session.pending(state.waiting.is_some());
            match session.next()? {
                Input::Key(key) if state.waiting.is_some() => {
                    if matches!(key, Key::Esc | Key::CtrlC) {
                        ahead.clear();
                        vec![Step::Key(key)]
                    } else {
                        ahead.push_back(key);
                        continue;
                    }
                }
                Input::Key(key) => vec![Step::Key(key)],
                Input::End => vec![Step::End],
                Input::Wake => reader
                    .arrived()
                    .into_iter()
                    .map(|arrived| match arrived {
                        Arrived::Listing(folder, listing) => Step::Listing(folder, listing),
                        Arrived::Probed(id, path, answer) => Step::Probed(id, path, answer),
                        Arrived::Key(id, provider, end) => Step::Keyed(id, provider, end),
                    })
                    .collect(),
            }
        };
        for next in steps {
            let (stepped, request) = step(state, looks, next);
            state = stepped;
            if let Some(folder) = request {
                reader.ask(folder);
            }
            if let Some(job) = state.job.take() {
                reader.run(job);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::{Arrived, Reader, drive};
    use crate::console::terminal::{Input, Waker};
    use crate::setup::machine::{Flags, Machine, keys_of};
    use crate::setup::screen::Q;
    use crate::setup::screen::{Job, KeyEnd, Probed};
    use crate::setup::scripted::{Item, Scripted};

    const ESCAPE: Duration = Duration::from_millis(50);

    #[derive(Default)]
    struct Shared {
        asked: Vec<PathBuf>,
        answers: Vec<Arrived>,
        jobs: Vec<Job>,
        waker: Option<Waker>,
    }

    struct Held(Arc<Mutex<Shared>>);

    impl Reader for Held {
        fn ask(&mut self, folder: PathBuf) {
            self.0.lock().expect("held").asked.push(folder);
        }

        fn run(&mut self, job: Job) {
            self.0.lock().expect("held").jobs.push(job);
        }

        fn arrived(&mut self) -> Vec<Arrived> {
            std::mem::take(&mut self.0.lock().expect("held").answers)
        }
    }

    fn typed(parts: &[&str]) -> Vec<Item> {
        parts
            .iter()
            .flat_map(|part| keys_of(part))
            .map(|key| Item::Input(Input::Key(key)))
            .collect()
    }

    fn run(script: &Scripted, shared: &Arc<Mutex<Shared>>) -> std::io::Result<super::Driven> {
        let m = Machine::new(Flags::default());
        let held = Arc::clone(shared);
        drive(script, &m, Arc::new(m.now(false)), ESCAPE, move |waker| {
            held.lock().expect("held").waker = Some(waker);
            Ok(Box::new(Held(held)))
        })
    }

    #[test]
    fn the_session_is_closed_on_every_way_out() {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let answered = Scripted::new(typed(&[
            "enter", "y", "enter", "y", "down", "enter", "k", "enter", "enter",
        ]));
        let driven = run(&answered, &shared).expect("a run");
        assert_eq!(driven.state.q, Q::Run);
        assert_eq!((answered.opens(), answered.closes()), (1, 1));

        let cancelled = Scripted::new(typed(&["enter", "esc"]));
        let driven = run(&cancelled, &shared).expect("a run");
        assert!(driven.state.ended);
        assert_eq!((cancelled.opens(), cancelled.closes()), (1, 1));

        let ended = Scripted::new(typed(&["enter"]));
        let driven = run(&ended, &shared).expect("a run");
        assert!(driven.state.ended, "the end of input cancels");
        assert_eq!((ended.opens(), ended.closes()), (1, 1));

        let failing = Scripted::new(typed(&["enter", "y"])).failing_at(3);
        assert!(run(&failing, &shared).is_err());
        assert_eq!((failing.opens(), failing.closes()), (1, 1));
        let first = Scripted::new(typed(&["enter"])).failing_at(1);
        assert!(run(&first, &shared).is_err());
        assert_eq!((first.opens(), first.closes()), (1, 1));

        let refused = Scripted::new(typed(&["enter"]));
        let m = Machine::new(Flags::default());
        let result = drive(&refused, &m, Arc::new(m.now(false)), ESCAPE, |_| {
            Err(std::io::Error::other("no thread"))
        });
        assert!(result.is_err());
        assert_eq!((refused.opens(), refused.closes()), (1, 1));
    }

    #[test]
    fn a_request_reaches_the_lister_once_a_folder() {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mut items = typed(&["enter", "y", "down", "down", "~/work/"]);
        items.extend(typed(&["backspace"; 7]));
        items.extend(typed(&["~/work/"]));
        run(&Scripted::new(items), &shared).expect("a run");
        assert_eq!(
            shared.lock().expect("held").asked,
            [
                PathBuf::from("/Users/you"),
                PathBuf::from("/Users/you/work")
            ]
        );
    }

    #[test]
    fn esc_clears_the_path_of_a_probe_in_flight_and_drops_the_probe() {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mut items = typed(&["enter", "y", "down", "down", "~/work", "enter"]);
        items.extend(typed(&["x", "enter", "esc"]));
        let driven = run(&Scripted::new(items), &shared).expect("a run");
        assert!(driven.state.ended, "the end of input cancels");
        assert_eq!(driven.state.text, "");
        assert_eq!(driven.state.waiting, None);
        assert_eq!(
            shared.lock().expect("held").jobs,
            [Job::Probe(1, PathBuf::from("/Users/you/work"))]
        );
    }

    #[test]
    fn keys_typed_while_a_probe_is_in_flight_are_applied_after_its_answer() {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mut items = typed(&["enter", "y", "down", "down", "~/work", "enter", "x"]);
        let answering = Arc::clone(&shared);
        items.push(Item::Do(Box::new(move || {
            let mut held = answering.lock().expect("held");
            let path = PathBuf::from("/Users/you/work");
            held.answers
                .push(Arrived::Probed(1, path.clone(), Probed::Folder(path)));
            held.waker.as_ref().expect("a waker").wake();
        })));
        let driven = run(&Scripted::new(items), &shared).expect("a run");
        assert!(driven.state.ended);
        let labels: Vec<&str> = driven
            .state
            .rows
            .iter()
            .map(|row| row.label.as_str())
            .collect();
        assert!(labels.contains(&"~/work"), "{labels:?}");
        assert_eq!(driven.state.text, "x");
    }

    #[test]
    fn a_listing_wakes_the_loop_and_nothing_is_offered_before_it() {
        use std::ffi::OsString;

        use crate::setup::lister::{Lister, Reads};
        use crate::setup::screen::Linked;

        let m = Machine::new(Flags::default());
        let (hold, gate) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let (_hold_later, later) = std::sync::mpsc::channel::<()>();
        let later = Mutex::new(later);
        let reads = Reads {
            link: Box::new(|_| Linked::No),
            names: Box::new(move |_, _| {
                if asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0 {
                    later.lock().expect("held").recv().ok();
                    return Ok((Vec::new(), false));
                }
                gate.lock().expect("held").recv().ok();
                Ok((
                    vec![OsString::from("Field Notes"), OsString::from("Field Trips")],
                    false,
                ))
            }),
            folder: Box::new(|path| Some(path.to_path_buf())),
            probe: Box::new(|_| crate::setup::screen::Probed::Nothing),
        };
        let script = Scripted::new(Vec::new());
        let release = {
            let script = script.clone();
            Item::Do(Box::new(move || {
                hold.send(()).expect("released");
                for _ in 0..2500 {
                    if script.waiting() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }))
        };
        let mut items = typed(&["enter", "y", "down", "down", "~/Fi", "tab"]);
        items.push(release);
        items.extend(typed(&["tab"]));
        script.queue(items);
        let driven = drive(&script, &m, Arc::new(m.now(false)), ESCAPE, move |waker| {
            Ok(Box::new(Lister::start(
                reads,
                Box::new(|_| KeyEnd::Nothing),
                &(Arc::new(|_: &std::path::Path| None) as crate::setup::lister::KeptOut),
                2000,
                &waker,
            )?) as Box<dyn Reader>)
        })
        .expect("a run");
        let frames = script.frames();
        let n = frames.len();
        let tail = |at: usize, count: usize| -> Vec<String> {
            let open = &frames[at].open;
            open[open.len() - count..].to_vec()
        };
        let rows =
            |items: &[&str]| -> Vec<String> { items.iter().map(|r| (*r).to_owned()).collect() };
        assert_eq!(
            tail(n - 4, 2),
            rows(&["│  + ~/Fi", "└  enter add typed path · esc clear the path"])
        );
        assert_eq!(
            tail(n - 3, 4),
            rows(&[
                "│  + ~/Field Notes/",
                "│      Field Notes/  ‹",
                "│      Field Trips/",
                "└  tab complete · ↑↓ choose · enter add typed path · esc clear the path",
            ])
        );
        assert_eq!(
            tail(n - 2, 2),
            rows(&[
                "│  + ~/Field Notes/",
                "└  enter add typed path · esc clear the path"
            ])
        );
        assert!(driven.state.ended);
        assert_eq!(driven.state.text, "~/Field Notes/");
    }
}
