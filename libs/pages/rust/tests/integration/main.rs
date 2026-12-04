use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;
use std::time::Duration;

mod child;
mod convert;
mod pdftotext;
mod ureq;

const STAND_IN: &str = include_str!("../../fixtures/programs/stand-in.sh");
const LIMIT: Duration = Duration::from_secs(15);

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
static NEXT: AtomicU32 = AtomicU32::new(0);

fn serial() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Folder(PathBuf);

impl std::ops::Deref for Folder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch() -> Folder {
    loop {
        let dir = std::env::temp_dir().join(format!(
            "bilbo-pages-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        match fs::create_dir(&dir) {
            Ok(()) => return Folder(dir),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => panic!("{}: {error}", dir.display()),
        }
    }
}

fn stand_in(folder: &Path) -> PathBuf {
    let path = folder.join("pdftotext");
    fs::write(&path, STAND_IN).expect("the stand-in");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("a mode");
    path
}

fn beside(stand_in: &Path, word: &str) -> PathBuf {
    let mut name = stand_in.as_os_str().to_owned();
    name.push(format!(".{word}"));
    PathBuf::from(name)
}

fn choose(stand_in: &Path, word: &str, value: &str) {
    fs::write(beside(stand_in, word), format!("{value}\n")).expect("a choice");
}

fn read_beside(stand_in: &Path, word: &str) -> String {
    fs::read_to_string(beside(stand_in, word)).expect("what the stand-in wrote")
}

fn fifo(stand_in: &Path, word: &str) -> PathBuf {
    let path = beside(stand_in, word);
    let made = Command::new("mkfifo").arg(&path).status().expect("mkfifo");
    assert!(made.success());
    path
}

fn watching(fifo: &Path) -> mpsc::Receiver<io::Result<usize>> {
    let (sender, receiver) = mpsc::channel();
    let path = fifo.to_owned();
    thread::spawn(move || {
        let read = File::open(&path).and_then(|mut file| {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)
        });
        let _ = sender.send(read);
    });
    receiver
}

fn held_by_the_child(watch: &mpsc::Receiver<io::Result<usize>>) {
    let read = watch
        .recv_timeout(LIMIT)
        .expect("the stand-in was not ready within the wait");
    assert_eq!(
        read.expect("a read"),
        1,
        "the stand-in was not ready within the wait: its pipe ended with no byte"
    );
}
