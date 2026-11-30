use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use rustix::io::Errno;

use super::drive::{Arrived, Reader};
use super::folders::{Entry, Listing, leads_into_guard, resolve};
use super::screen::{Job, KeyEnd, Linked, Probed};
use crate::console::terminal::Waker;

pub type Link = Box<dyn Fn(&Path) -> Linked + Send + Sync>;
pub type Names = Box<dyn Fn(&Path, usize) -> io::Result<(Vec<OsString>, bool)> + Send + Sync>;
pub type Folder = Box<dyn Fn(&Path) -> Option<PathBuf> + Send + Sync>;
pub type Probe = Box<dyn Fn(&Path) -> Probed + Send + Sync>;
pub type KeyLook = Box<dyn Fn(&str) -> KeyEnd + Send>;
pub type KeptOut = Arc<dyn Fn(&Path) -> Option<String> + Send + Sync>;

pub struct Reads {
    pub link: Link,
    pub names: Names,
    pub folder: Folder,
    pub probe: Probe,
}

pub fn read_names(
    entries: impl Iterator<Item = io::Result<OsString>>,
    bound: usize,
) -> io::Result<(Vec<OsString>, bool)> {
    let mut found = Vec::new();
    for entry in entries.take(bound) {
        found.push(entry?);
    }
    let stopped = found.len() == bound;
    Ok((found, stopped))
}

pub fn real() -> Reads {
    Reads {
        link: Box::new(|path| match fs::read_link(path) {
            Ok(text) => Linked::To(text),
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    || error.raw_os_error() == Some(Errno::INVAL.raw_os_error())
                    || error.raw_os_error() == Some(Errno::NOTDIR.raw_os_error()) =>
            {
                Linked::No
            }
            Err(_) => Linked::Unknown,
        }),
        names: Box::new(|folder, bound| {
            read_names(
                fs::read_dir(folder)?.map(|entry| entry.map(|found| found.file_name())),
                bound,
            )
        }),
        folder: Box::new(|path| {
            let meta = fs::metadata(path).ok()?;
            if meta.is_dir() {
                fs::canonicalize(path).ok()
            } else {
                None
            }
        }),
        probe: Box::new(probe),
    }
}

pub fn probe(path: &Path) -> Probed {
    match fs::metadata(path) {
        Ok(meta) => match fs::canonicalize(path) {
            Ok(canonical) if meta.is_dir() => Probed::Folder(canonical),
            Ok(canonical) => match canonical.parent() {
                Some(folder) => Probed::File(folder.to_path_buf()),
                None => Probed::Unreadable,
            },
            Err(_) => Probed::Unreadable,
        },
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                || error.raw_os_error() == Some(Errno::NOTDIR.raw_os_error()) =>
        {
            Probed::Nothing
        }
        Err(_) => Probed::Unreadable,
    }
}

fn clean(name: &OsString) -> Option<String> {
    let text = std::str::from_utf8(name.as_bytes()).ok()?;
    (!text.is_empty() && !text.chars().any(char::is_control)).then(|| text.to_owned())
}

pub fn look(reads: &Reads, kept_out: &KeptOut, path: &Path) -> Probed {
    match (reads.link)(path) {
        Linked::Unknown => return Probed::Unreadable,
        Linked::To(target) => {
            if let Some(place) = leads_into_guard(&**kept_out, path, &target) {
                return Probed::Guarded(place);
            }
        }
        Linked::No => {}
    }
    (reads.probe)(path)
}

pub fn list(reads: &Reads, kept_out: &KeptOut, folder: &Path, bound: usize) -> Listing {
    let here = resolve(folder);
    if kept_out(&here).is_some() {
        return Listing::default();
    }
    match (reads.link)(&here) {
        Linked::Unknown => return Listing::default(),
        Linked::To(target) if leads_into_guard(&**kept_out, &here, &target).is_some() => {
            return Listing::default();
        }
        Linked::To(_) | Linked::No => {}
    }
    let Ok((names, stopped)) = (reads.names)(&here, bound) else {
        return Listing::default();
    };
    let mut out = Vec::new();
    for name in &names {
        let Some(text) = clean(name) else { continue };
        let path = here.join(&text);
        if kept_out(&path).is_some() {
            continue;
        }
        match (reads.link)(&path) {
            Linked::Unknown => continue,
            Linked::To(target) if leads_into_guard(&**kept_out, &path, &target).is_some() => {
                continue;
            }
            Linked::To(_) | Linked::No => {}
        }
        if let Some(canonical) = (reads.folder)(&path) {
            out.push(Entry {
                name: text,
                canonical,
            });
        }
    }
    Listing {
        names: out,
        stopped,
    }
}

pub struct Lister {
    lists: Option<Sender<PathBuf>>,
    probes: Option<Sender<(u64, PathBuf)>>,
    keys: Option<Sender<(u64, String)>>,
    stop: Arc<AtomicBool>,
    arrived: Arc<Mutex<Vec<Arrived>>>,
}

type Held = Arc<Mutex<Vec<Arrived>>>;

fn answer(held: &Held, stop: &AtomicBool, waker: &Waker, arrived: Arrived) -> bool {
    if stop.load(Ordering::SeqCst) {
        return false;
    }
    if let Ok(mut guard) = held.lock() {
        guard.push(arrived);
    }
    waker.wake();
    true
}

fn each<T: Send + 'static>(
    name: &str,
    queue: mpsc::Receiver<T>,
    (held, stop, waker): (Held, Arc<AtomicBool>, Waker),
    work: impl Fn(T) -> Arrived + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            while let Ok(next) = queue.recv() {
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                let arrived = work(next);
                if !answer(&held, &stop, &waker, arrived) {
                    return;
                }
            }
        })
        .map(|_| ())
}

impl Lister {
    pub fn start(
        reads: Reads,
        key: KeyLook,
        kept_out: &KeptOut,
        bound: usize,
        waker: &Waker,
    ) -> io::Result<Lister> {
        let reads = Arc::new(reads);
        let arrived: Held = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let shared = |name: &str| {
            (
                name.to_owned(),
                (Arc::clone(&arrived), Arc::clone(&stop), waker.clone()),
            )
        };
        let (lists, queue) = mpsc::channel::<PathBuf>();
        let (name, kit) = shared("lister");
        let (listed, listing_reads, listing_out) = (kit, Arc::clone(&reads), Arc::clone(kept_out));
        thread::Builder::new().name(name).spawn(move || {
            let (held, halted, waker) = listed;
            let mut done: BTreeSet<PathBuf> = BTreeSet::new();
            let mut pending: Vec<PathBuf> = Vec::new();
            loop {
                if pending.is_empty() {
                    match queue.recv() {
                        Ok(next) => pending.push(next),
                        Err(_) => return,
                    }
                }
                pending.extend(queue.try_iter());
                if halted.load(Ordering::SeqCst) {
                    return;
                }
                let Some(folder) = pending.pop() else {
                    continue;
                };
                if !done.insert(folder.clone()) {
                    continue;
                }
                let listing = list(&listing_reads, &listing_out, &folder, bound);
                if !answer(&held, &halted, &waker, Arrived::Listing(folder, listing)) {
                    return;
                }
            }
        })?;
        let (probes, probe_queue) = mpsc::channel::<(u64, PathBuf)>();
        let (name, kit) = shared("prober");
        let (probing_reads, probing_out) = (Arc::clone(&reads), Arc::clone(kept_out));
        each(
            &name,
            probe_queue,
            kit,
            move |(id, path): (u64, PathBuf)| {
                let answer = look(&probing_reads, &probing_out, &path);
                Arrived::Probed(id, path, answer)
            },
        )?;
        let (keys, key_queue) = mpsc::channel::<(u64, String)>();
        let (name, kit) = shared("keyer");
        each(
            &name,
            key_queue,
            kit,
            move |(id, provider): (u64, String)| {
                let end = key(&provider);
                Arrived::Key(id, provider, end)
            },
        )?;
        Ok(Lister {
            lists: Some(lists),
            probes: Some(probes),
            keys: Some(keys),
            stop,
            arrived,
        })
    }
}

impl Drop for Lister {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.lists = None;
        self.probes = None;
        self.keys = None;
    }
}

impl Reader for Lister {
    fn ask(&mut self, folder: PathBuf) {
        if let Some(lists) = &self.lists {
            let _ = lists.send(folder);
        }
    }

    fn run(&mut self, job: Job) {
        match job {
            Job::Probe(id, path) => {
                if let Some(probes) = &self.probes {
                    let _ = probes.send((id, path));
                }
            }
            Job::Key(id, provider) => {
                if let Some(keys) = &self.keys {
                    let _ = keys.send((id, provider));
                }
            }
        }
    }

    fn arrived(&mut self) -> Vec<Arrived> {
        self.arrived
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    use super::{KeptOut, Lister, Reads, list, probe, real};
    use crate::console::terminal::Waker;
    use crate::setup::drive::Arrived;
    use crate::setup::drive::Reader;
    use crate::setup::screen::{Job, KeyEnd};
    use crate::setup::screen::{Linked, Probed};

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(test: &str) -> Scratch {
        let base = std::env::temp_dir().canonicalize().expect("a temp folder");
        let mut attempt = 0;
        loop {
            let dir = base.join(format!("lister-{test}-{}-{attempt}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => return Scratch(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => attempt += 1,
                Err(error) => panic!("a scratch folder: {error}"),
            }
        }
    }

    fn nothing_guarded() -> KeptOut {
        Arc::new(|_| None)
    }

    fn names(listing: &crate::setup::folders::Listing) -> Vec<String> {
        let mut found: Vec<String> = listing.names.iter().map(|e| e.name.clone()).collect();
        found.sort();
        found
    }

    #[test]
    fn the_disk_tells_a_folder_a_file_nothing_and_unreadable_apart() {
        let dir = scratch("probe");
        let root = &dir.0;
        fs::create_dir_all(root.join("real/inner")).expect("folders");
        fs::write(root.join("real/inner/file.md"), "x").expect("a file");
        symlink(root.join("real"), root.join("linked")).expect("a link");
        assert_eq!(probe(&root.join("real")), Probed::Folder(root.join("real")));
        assert_eq!(
            probe(&root.join("linked")),
            Probed::Folder(root.join("real"))
        );
        assert_eq!(
            probe(&root.join("real/inner/file.md")),
            Probed::File(root.join("real/inner"))
        );
        assert_eq!(
            probe(&root.join("linked/inner/file.md")),
            Probed::File(root.join("real/inner")),
            "a file reached through a linked folder gives that folder's canonical path"
        );
        assert_eq!(probe(&root.join("missing")), Probed::Nothing);
        assert_eq!(
            probe(&root.join("real/inner/file.md/below")),
            Probed::Nothing
        );
        symlink(root.join("two"), root.join("one")).expect("a loop");
        symlink(root.join("one"), root.join("two")).expect("a loop");
        assert_eq!(probe(&root.join("one")), Probed::Unreadable);
    }

    #[test]
    fn a_name_that_cannot_be_typed_is_never_offered() {
        let dir = scratch("names");
        fs::create_dir(dir.0.join("fine")).expect("a folder");
        fs::create_dir(dir.0.join("a\nb")).expect("a line feed");
        let listing = list(&real(), &nothing_guarded(), &dir.0, 100);
        assert_eq!(names(&listing), ["fine"]);
        #[cfg(target_os = "linux")]
        {
            fs::create_dir(dir.0.join(OsString::from_vec(b"caf\xff".to_vec()))).expect("a byte");
            let real_listing = list(&real(), &nothing_guarded(), &dir.0, 100);
            assert_eq!(names(&real_listing), ["fine"]);
        }
        let odd = Reads {
            link: Box::new(|_| Linked::No),
            names: Box::new(|_, _| {
                Ok((
                    vec![
                        OsString::from_vec(b"caf\xff".to_vec()),
                        OsString::from("fine"),
                    ],
                    false,
                ))
            }),
            folder: Box::new(|path| Some(path.to_path_buf())),
            probe: Box::new(|_| Probed::Nothing),
        };
        let listing = list(&odd, &nothing_guarded(), Path::new("/h"), 100);
        assert_eq!(names(&listing), ["fine"]);
    }

    #[test]
    fn the_lister_reads_one_level_and_stops_at_its_bound() {
        let dir = scratch("level");
        let root = &dir.0;
        fs::create_dir_all(root.join("one/deeper")).expect("folders");
        fs::create_dir(root.join("two")).expect("a folder");
        fs::write(root.join("file.md"), "x").expect("a file");
        symlink(root.join("one"), root.join("link")).expect("a link");
        let listing = list(&real(), &nothing_guarded(), root, 100);
        assert_eq!(names(&listing), ["link", "one", "two"]);
        assert!(!listing.stopped);
        assert!(listing.names.iter().all(|e| e.name != "deeper"));
        let link = listing
            .names
            .iter()
            .find(|e| e.name == "link")
            .expect("link");
        assert_eq!(link.canonical, root.join("one"));
        let many = scratch("bound");
        for at in 0..5 {
            fs::create_dir(many.0.join(format!("d{at}"))).expect("a folder");
        }
        let bounded = list(&real(), &nothing_guarded(), &many.0, 3);
        assert_eq!(bounded.names.len(), 3);
        assert!(bounded.stopped);
        let whole = list(&real(), &nothing_guarded(), &many.0, 6);
        assert_eq!(whole.names.len(), 5);
        assert!(!whole.stopped);
        let reached = list(&real(), &nothing_guarded(), &many.0, 5);
        assert!(reached.stopped, "reaching the bound is maybe incomplete");
        let pulled = std::cell::Cell::new(0);
        let counting = (0..10).map(|at| {
            pulled.set(pulled.get() + 1);
            Ok(OsString::from(format!("n{at}")))
        });
        let (read, stopped) = super::read_names(counting, 3).expect("names");
        assert_eq!((read.len(), pulled.get(), stopped), (3, 3, true));
    }

    fn noting() -> (Reads, Arc<Mutex<Vec<String>>>) {
        let calls = Arc::new(Mutex::new(Vec::<String>::new()));
        let (a, b, c) = (calls.clone(), calls.clone(), calls.clone());
        let reads = Reads {
            link: Box::new(move |path| {
                a.lock()
                    .expect("held")
                    .push(format!("link {}", path.display()));
                match path.to_str() {
                    Some("/h/shortcut") => Linked::To(PathBuf::from("Documents/private")),
                    Some("/h/work/bad") => Linked::To(PathBuf::from("../Documents/x")),
                    Some("/h/work/good") => Linked::To(PathBuf::from("/elsewhere/dir")),
                    Some("/h/work/unknown") => Linked::Unknown,
                    _ => Linked::No,
                }
            }),
            names: Box::new(move |folder, _| {
                b.lock()
                    .expect("held")
                    .push(format!("names {}", folder.display()));
                Ok((
                    vec![
                        OsString::from("bad"),
                        OsString::from("good"),
                        OsString::from("unknown"),
                    ],
                    false,
                ))
            }),
            folder: Box::new(move |path| {
                c.lock()
                    .expect("held")
                    .push(format!("folder {}", path.display()));
                Some(PathBuf::from("/elsewhere/dir"))
            }),
            probe: Box::new(|_| Probed::Nothing),
        };
        (reads, calls)
    }

    #[test]
    fn the_lister_opens_no_folder_and_looks_at_no_name_a_link_guards() {
        let guard: KeptOut = Arc::new(|path| {
            path.starts_with("/h/Documents")
                .then(|| "~/Documents".to_owned())
        });
        let (reads, calls) = noting();
        let listing = list(&reads, &guard, Path::new("/h/shortcut"), 100);
        assert!(listing.names.is_empty());
        let seen = calls.lock().expect("held").clone();
        assert_eq!(seen, ["link /h/shortcut"], "{seen:?}");
        let (reads, calls) = noting();
        let listing = list(&reads, &guard, Path::new("/h/work"), 100);
        assert_eq!(names(&listing), ["good"]);
        let seen = calls.lock().expect("held").clone();
        assert!(seen.contains(&"folder /h/work/good".to_owned()));
        assert!(!seen.contains(&"folder /h/work/bad".to_owned()), "{seen:?}");
        assert!(
            !seen.contains(&"folder /h/work/unknown".to_owned()),
            "{seen:?}"
        );
        let (reads, calls) = noting();
        let spelled = list(&reads, &guard, Path::new("/h/other/../work/./"), 100);
        assert_eq!(names(&spelled), ["good"]);
        let seen = calls.lock().expect("held").clone();
        assert!(seen.iter().all(|call| !call.contains("..")), "{seen:?}");
        let (reads, calls) = noting();
        let listing = list(&reads, &guard, Path::new("/h/Documents/x"), 100);
        assert!(listing.names.is_empty());
        assert!(calls.lock().expect("held").is_empty());
    }

    #[test]
    fn the_newest_request_is_read_first_behind_a_read_that_is_held() {
        let (hold, gate) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let order: Arc<Mutex<Vec<PathBuf>>> = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&order);
        let reads = Reads {
            link: Box::new(|_| Linked::No),
            names: Box::new(move |folder, _| {
                let first = {
                    let mut seen = seen.lock().expect("held");
                    seen.push(folder.to_path_buf());
                    seen.len() == 1
                };
                if first {
                    gate.lock().expect("held").recv().expect("let go");
                }
                Ok((Vec::new(), false))
            }),
            folder: Box::new(|_| None),
            probe: Box::new(|_| Probed::Nothing),
        };
        let mut lister = Lister::start(
            reads,
            Box::new(|_| KeyEnd::Nothing),
            &nothing_guarded(),
            10,
            &Waker::new(|| {}),
        )
        .expect("a worker");
        lister.ask(PathBuf::from("/a"));
        while order.lock().expect("held").is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        lister.ask(PathBuf::from("/b"));
        lister.ask(PathBuf::from("/c"));
        std::thread::sleep(std::time::Duration::from_millis(50));
        hold.send(()).expect("released");
        let mut arrived = Vec::new();
        for _ in 0..2500 {
            arrived.extend(lister.arrived());
            if arrived.len() == 3 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(arrived.len(), 3);
        assert_eq!(
            *order.lock().expect("held"),
            [
                PathBuf::from("/a"),
                PathBuf::from("/c"),
                PathBuf::from("/b")
            ]
        );
    }

    #[test]
    fn a_link_is_read_before_a_probe_and_a_guarded_one_is_never_probed() {
        let guard: KeptOut = Arc::new(|path| {
            path.starts_with("/h/Documents")
                .then(|| "~/Documents".to_owned())
        });
        let (reads, calls) = noting();
        assert_eq!(
            super::look(&reads, &guard, Path::new("/h/shortcut")),
            Probed::Guarded("~/Documents".to_owned())
        );
        assert_eq!(*calls.lock().expect("held"), ["link /h/shortcut"]);
        assert_eq!(
            super::look(&reads, &guard, Path::new("/h/work/unknown")),
            Probed::Unreadable
        );
        assert_eq!(
            super::look(&reads, &guard, Path::new("/h/plain")),
            Probed::Nothing
        );
    }

    #[test]
    fn a_probe_and_a_key_look_come_back_while_a_listing_never_ends() {
        let (hold, gate) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let (begun, started) = std::sync::mpsc::channel::<()>();
        let begun = Mutex::new(begun);
        let reads = Reads {
            link: Box::new(|_| Linked::No),
            names: Box::new(move |_, _| {
                begun.lock().expect("held").send(()).ok();
                gate.lock().expect("held").recv().ok();
                Ok((Vec::new(), false))
            }),
            folder: Box::new(|_| None),
            probe: Box::new(|path| Probed::File(path.to_path_buf())),
        };
        let mut lister = Lister::start(
            reads,
            Box::new(|provider| {
                if provider == "anthropic" {
                    KeyEnd::Came
                } else {
                    KeyEnd::Nothing
                }
            }),
            &nothing_guarded(),
            10,
            &Waker::new(|| {}),
        )
        .expect("a worker");
        lister.ask(PathBuf::from("/never-ends"));
        started
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the listing began");
        lister.run(Job::Probe(1, PathBuf::from("/p")));
        lister.run(Job::Key(2, "anthropic".to_owned()));
        let mut arrived = Vec::new();
        for _ in 0..2500 {
            arrived.extend(lister.arrived());
            if arrived.len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let probed = arrived.iter().any(
            |one| matches!(one, Arrived::Probed(1, path, Probed::File(_)) if path == Path::new("/p")),
        );
        let keyed = arrived
            .iter()
            .any(|one| matches!(one, Arrived::Key(2, who, KeyEnd::Came) if who == "anthropic"));
        assert!(
            probed && keyed && arrived.len() == 2,
            "both came while the listing was held"
        );
        drop(hold);
    }

    #[test]
    fn a_path_below_a_file_is_nothing_there_without_a_second_look() {
        let dir = scratch("below-file");
        fs::write(dir.0.join("note.md"), "x").expect("a file");
        let below = dir.0.join("note.md/child");
        assert_eq!((real().link)(&below), Linked::No);
        assert_eq!(probe(&below), Probed::Nothing);
        let missing = dir.0.join("missing/child");
        assert_eq!((real().link)(&missing), Linked::No);
    }
}
