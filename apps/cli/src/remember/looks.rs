use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bilbo_pages::held::{self, Held as Kind, Record, Stem};
use bilbo_settings::edit::{self, Within};
use rustix::fs::{AtFlags, Dir, FileType, Mode, fchmod, renameat, stat, statat, unlinkat};

use crate::console::private::{self, How};

const FOLDER: &str = ".looks";
const LOCK: &str = ".lock";
const PART: &str = ".part";

pub struct Looks {
    folder: fs::File,
    dir: PathBuf,
    config: PathBuf,
    given: Option<PathBuf>,
}

fn words(error: &io::Error) -> String {
    if private::is_refusal(error) {
        error.to_string()
    } else {
        bilbo_settings::fault::words(error)
    }
}

fn errno(error: rustix::io::Errno) -> String {
    words(&io::Error::from(error))
}

pub enum Unremoved {
    File {
        path: PathBuf,
        reason: String,
    },
    Locked {
        record: PathBuf,
        lock: PathBuf,
        why: String,
    },
}

pub enum Trouble {
    Collides { path: PathBuf, what: &'static str },
    Private { path: String, words: String },
    System(String),
}

impl Trouble {
    fn text(self) -> String {
        match self {
            Trouble::Collides { path, what } => format!("{} is {what}", path.display()),
            Trouble::Private { path, words } => format!("{path} {words}"),
            Trouble::System(text) => text,
        }
    }
}

fn trouble(error: &io::Error) -> Trouble {
    if let Some((path, words)) = private::refusal_parts(error) {
        Trouble::Private {
            path: path.to_owned(),
            words: words.to_owned(),
        }
    } else {
        Trouble::System(bilbo_settings::fault::words(error))
    }
}

pub struct Capture {
    pub stem: Stem,
    pub record: Record,
    pub record_bytes: Vec<u8>,
    pub text: String,
}

pub enum Found {
    Config(PathBuf),
    Nothing,
    Private(String),
    NoRecord,
    NotARecord,
    Old(Record),
    Gone(Record),
    Altered(Record),
    NotAHeading,
    Big,
    Held(Box<Capture>),
}

pub struct Judged {
    pub found: Found,
    pub not_removed: Vec<(PathBuf, String)>,
}

fn dated(found: &rustix::fs::Stat) -> SystemTime {
    let part = Duration::from_nanos(u64::try_from(found.st_mtime_nsec).unwrap_or(0));
    match u64::try_from(found.st_mtime) {
        Ok(seconds) => UNIX_EPOCH + Duration::from_secs(seconds) + part,
        Err(_) => UNIX_EPOCH - Duration::from_secs(found.st_mtime.unsigned_abs()) + part,
    }
}

pub enum Reading {
    Record { old: bool },
    NoRecord,
    Unreadable,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Sweeps {
    Nothing,
    Record,
    Pair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    Old,
    Young,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    Fits,
    Blocked,
}

pub fn sweeps(reading: &Reading, file: Age, capture: Room) -> Sweeps {
    match reading {
        Reading::Unreadable => Sweeps::Nothing,
        Reading::NoRecord if file == Age::Old => Sweeps::Record,
        Reading::NoRecord => Sweeps::Nothing,
        Reading::Record { old: true } if capture == Room::Fits => Sweeps::Pair,
        Reading::Record { .. } => Sweeps::Nothing,
    }
}

fn take_pair(
    record: &str,
    capture: &str,
    remove: &mut dyn FnMut(&str) -> Result<(), String>,
) -> Result<(), (String, String)> {
    remove(record).map_err(|reason| (record.to_owned(), reason))?;
    remove(capture).map_err(|reason| (capture.to_owned(), reason))
}

impl Looks {
    pub fn path(state: &Path) -> PathBuf {
        state.join(FOLDER)
    }

    pub fn make(
        state: &bilbo_store::segments::State,
        config: &Path,
        given: Option<&Path>,
    ) -> Result<Looks, String> {
        let dir = Self::path(state.path());
        let folder = match private::existing_exact_folder(state.folder(), FOLDER, &dir)
            .map_err(|error| words(&error))?
        {
            Some(folder) => folder,
            None => match private::exact_folder(state.folder(), FOLDER, &dir) {
                Ok(folder) => folder,
                Err(unmade) if unmade.error.error().kind() == io::ErrorKind::AlreadyExists => {
                    private::existing_exact_folder(state.folder(), FOLDER, &dir)
                        .map_err(|error| words(&error))?
                        .ok_or_else(|| words(unmade.error.error()))?
                }
                Err(unmade) => return Err(words(unmade.error.error())),
            },
        };
        Ok(Self::around(folder, dir, config, given))
    }

    pub fn existing(
        state: &bilbo_store::segments::State,
        config: &Path,
        given: Option<&Path>,
    ) -> Option<Looks> {
        Self::held(state, config, given).ok().flatten()
    }

    pub fn held(
        state: &bilbo_store::segments::State,
        config: &Path,
        given: Option<&Path>,
    ) -> Result<Option<Looks>, String> {
        let dir = Self::path(state.path());
        let folder = private::existing_exact_folder(state.folder(), FOLDER, &dir)
            .map_err(|error| words(&error))?;
        Ok(folder.map(|folder| Self::around(folder, dir, config, given)))
    }

    fn around(folder: fs::File, dir: PathBuf, config: &Path, given: Option<&Path>) -> Looks {
        Looks {
            folder,
            dir,
            config: config.to_owned(),
            given: given.map(Path::to_owned),
        }
    }

    fn found(&self, name: &str) -> Result<Option<rustix::fs::Stat>, String> {
        match statat(&self.folder, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(found) => Ok(Some(found)),
            Err(rustix::io::Errno::NOENT) => Ok(None),
            Err(error) => Err(errno(error)),
        }
    }

    fn collides(&self, name: &str) -> Result<(), Trouble> {
        let found = self.found(name).map_err(Trouble::System)?;
        let Some(here) = found else {
            return Ok(());
        };
        for (other, what) in [
            (Some(&self.config), "the config file"),
            (self.given.as_ref(), "the file the run was given"),
        ] {
            let Some(other) = other else { continue };
            let meta = match stat(other) {
                Ok(meta) => meta,
                Err(rustix::io::Errno::NOENT) => continue,
                Err(error) => {
                    return Err(Trouble::System(format!(
                        "{}: {}",
                        other.display(),
                        errno(error)
                    )));
                }
            };
            if here.st_dev == meta.st_dev && here.st_ino == meta.st_ino {
                return Err(Trouble::Collides {
                    path: self.dir.join(name),
                    what,
                });
            }
        }
        Ok(())
    }

    fn judged_as(&self, name: &str) -> Result<Option<fs::File>, Trouble> {
        self.collides(name)?;
        let path = self.dir.join(name);
        match private::open(&self.folder, name, &path, How::Read) {
            Ok(file) => private::exactly_private(&file, &path)
                .map(|()| Some(file))
                .map_err(|error| trouble(&error)),
            Err(error)
                if error.kind() == io::ErrorKind::NotFound && !private::is_refusal(&error) =>
            {
                Ok(None)
            }
            Err(error) => Err(trouble(&error)),
        }
    }

    fn judged(&self, name: &str) -> Result<Option<fs::File>, String> {
        self.judged_as(name).map_err(Trouble::text)
    }

    pub fn judge_lock(&self) -> Result<(), String> {
        self.judged(LOCK).map(|_| ())
    }

    fn lock_as(&self) -> Result<fs::File, Trouble> {
        self.judged_as(LOCK)?;
        let path = self.dir.join(LOCK);
        let file = private::open(&self.folder, LOCK, &path, How::Write)
            .map_err(|error| trouble(&error))?;
        fchmod(&file, Mode::from_raw_mode(0o600))
            .map_err(|error| trouble(&io::Error::from(error)))?;
        private::exactly_private(&file, &path).map_err(|error| trouble(&error))?;
        file.lock().map_err(|error| trouble(&error))?;
        Ok(file)
    }

    fn lock(&self) -> Result<fs::File, String> {
        self.lock_as().map_err(Trouble::text)
    }

    fn leftover(&self, name: &str) -> Result<(), String> {
        if self.judged(name)?.is_some() {
            unlinkat(&self.folder, name, AtFlags::empty()).map_err(errno)?;
        }
        Ok(())
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.judged(name)?;
        let part = format!("{name}{PART}");
        self.leftover(&part)?;
        let path = self.dir.join(&part);
        let mut file =
            private::open(&self.folder, &part, &path, How::New).map_err(|error| words(&error))?;
        let written = fchmod(&file, Mode::from_raw_mode(0o600))
            .map_err(io::Error::from)
            .and_then(|()| private::exactly_private(&file, &path))
            .and_then(|()| file.write_all(bytes))
            .and_then(|()| file.sync_all());
        let renamed = written
            .map_err(|error| words(&error))
            .and_then(|()| renameat(&self.folder, &part, &self.folder, name).map_err(errno));
        if let Err(reason) = renamed {
            let _ = unlinkat(&self.folder, &part, AtFlags::empty());
            return Err(reason);
        }
        Ok(())
    }

    pub fn publish(&self, stem: &Stem, capture: &[u8], record: &[u8]) -> Result<(), String> {
        let _lock = self.lock()?;
        self.write(&stem.capture_name(), capture)?;
        self.write(&stem.record_name(), record)?;
        self.folder.sync_all().map_err(|error| words(&error))
    }

    fn read_through(&self, name: &str, size: u64) -> Result<Option<Within>, Trouble> {
        match self.judged_as(name)? {
            Some(file) => edit::take_within(file, size)
                .map(Some)
                .map_err(|error| Trouble::System(words(&error))),
            None => Ok(None),
        }
    }

    pub fn inspect(
        &self,
        stem: &Stem,
        clock: &dyn Fn() -> SystemTime,
        old_after: Duration,
        size: u64,
    ) -> Result<Judged, String> {
        let said = |found| {
            Ok(Judged {
                found,
                not_removed: Vec::new(),
            })
        };
        let settle = |trouble: Trouble| match trouble {
            Trouble::Collides { path, .. } => said(Found::Config(path)),
            private @ Trouble::Private { .. } => said(Found::Private(private.text())),
            Trouble::System(text) => Err(text),
        };
        let _lock = match self.lock_as() {
            Ok(lock) => lock,
            Err(trouble) => return settle(trouble),
        };
        let (capture, record) = (stem.capture_name(), stem.record_name());
        for name in [&capture, &record] {
            if let Err(trouble) = self.collides(name) {
                return settle(trouble);
            }
        }
        let there = |name: &str| self.found(name).map(|found| found.is_some());
        let (capture_there, record_there) = (there(&capture)?, there(&record)?);
        if !capture_there && !record_there {
            return said(Found::Nothing);
        }
        let capture_file = match self.judged_as(&capture) {
            Ok(file) => file,
            Err(trouble) => return settle(trouble),
        };
        let record_file = match self.judged_as(&record) {
            Ok(file) => file,
            Err(trouble) => return settle(trouble),
        };
        let Some(record_file) = record_file else {
            return said(if capture_file.is_some() {
                Found::NoRecord
            } else {
                Found::Nothing
            });
        };
        let record_bytes = match edit::take_within(record_file, size) {
            Ok(Within::Bytes(bytes)) => bytes,
            Ok(Within::Over) => return said(Found::NotARecord),
            Err(error) => return Err(words(&error)),
        };
        let Some(parsed) = std::str::from_utf8(&record_bytes)
            .ok()
            .and_then(|text| Record::read(text, stem))
        else {
            return said(Found::NotARecord);
        };
        let removed_pair = |found| {
            let mut not_removed = Vec::new();
            if let Err((name, reason)) = take_pair(&record, &capture, &mut |name| self.unlink(name))
            {
                not_removed.push((self.dir.join(name), reason));
            }
            Ok(Judged { found, not_removed })
        };
        if parsed.is_old(clock(), old_after) {
            return removed_pair(Found::Old(parsed));
        }
        let Some(capture_file) = capture_file else {
            return Ok(Judged {
                found: Found::Gone(parsed),
                not_removed: self
                    .unlink(&record)
                    .err()
                    .map(|reason| (self.dir.join(&record), reason))
                    .into_iter()
                    .collect(),
            });
        };
        let bytes = match edit::take_within(capture_file, size) {
            Ok(Within::Bytes(bytes)) => bytes,
            Ok(Within::Over) => return said(Found::Big),
            Err(error) => return Err(words(&error)),
        };
        if !parsed.is_capture(&bytes) {
            return removed_pair(Found::Altered(parsed));
        }
        let Ok(text) = String::from_utf8(bytes) else {
            return said(Found::NotAHeading);
        };
        if !parsed.title_is_a_heading(&text) {
            return said(Found::NotAHeading);
        }
        said(Found::Held(Box::new(Capture {
            stem: stem.clone(),
            record: parsed,
            record_bytes,
            text,
        })))
    }

    pub fn finish(&self, held: &Capture, size: u64) -> Vec<Unremoved> {
        let record = held.stem.record_name();
        let capture = held.stem.capture_name();
        let path = |name: &str| self.dir.join(name);
        let lock_path = path(LOCK);
        let _lock = match self.lock_as() {
            Ok(lock) => lock,
            Err(trouble) => {
                return vec![Unremoved::Locked {
                    record: path(&record),
                    lock: match &trouble {
                        Trouble::Collides { path: at, .. } => at.clone(),
                        Trouble::Private { path: at, .. } => PathBuf::from(at),
                        Trouble::System(_) => lock_path,
                    },
                    why: match trouble {
                        Trouble::System(words) => format!("could not be locked: {words}"),
                        Trouble::Collides { what, .. } => format!("is {what}"),
                        Trouble::Private { words, .. } => words,
                    },
                }];
            }
        };
        match self.read_through(&record, size) {
            Ok(None) => return Vec::new(),
            Ok(Some(Within::Bytes(bytes))) if bytes == held.record_bytes => {}
            Ok(Some(_)) => return Vec::new(),
            Err(trouble) => {
                return vec![Unremoved::File {
                    path: path(&record),
                    reason: trouble.text(),
                }];
            }
        }
        let mut remove = |name: &str| self.unlink(name);
        match self.judged(&capture) {
            Ok(_) => take_pair(&record, &capture, &mut remove)
                .err()
                .map(|(name, reason)| Unremoved::File {
                    path: path(&name),
                    reason,
                })
                .into_iter()
                .collect(),
            Err(reason) => {
                let first = remove(&record).err().map(|reason| Unremoved::File {
                    path: path(&record),
                    reason,
                });
                first
                    .into_iter()
                    .chain(std::iter::once(Unremoved::File {
                        path: path(&capture),
                        reason,
                    }))
                    .collect()
            }
        }
    }

    fn unlink(&self, name: &str) -> Result<(), String> {
        match unlinkat(&self.folder, name, AtFlags::empty()) {
            Ok(()) | Err(rustix::io::Errno::NOENT) => Ok(()),
            Err(error) => Err(errno(error)),
        }
    }

    pub fn sweep(
        &self,
        clock: &dyn Fn() -> SystemTime,
        old_after: Duration,
        size: u64,
        spare: Option<&Stem>,
    ) {
        let Ok(_lock) = self.lock() else {
            return;
        };
        let now = clock();
        let Ok(dir) = Dir::read_from(&self.folder) else {
            return;
        };
        let names: Vec<String> = dir
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().to_str().ok().map(str::to_owned))
            .collect();
        let old_file = |name: &str| {
            let Ok(Some(found)) = self.found(name) else {
                return false;
            };
            FileType::from_raw_mode(found.st_mode) == FileType::RegularFile
                && held::old(dated(&found), now, old_after)
        };
        let usable = |name: &str| matches!(self.judged(name), Ok(Some(_)));
        let spared = |stem: &Stem| spare.is_some_and(|spare| spare == stem);
        for name in &names {
            let Some((stem, Kind::Record)) = Stem::of_path(&self.dir.join(name)) else {
                continue;
            };
            if spared(&stem) {
                continue;
            }
            let reading = match self.read_through(name, size) {
                Ok(Some(Within::Bytes(bytes))) => std::str::from_utf8(&bytes)
                    .ok()
                    .and_then(|text| Record::read(text, &stem))
                    .map_or(Reading::NoRecord, |record| Reading::Record {
                        old: record.is_old(now, old_after),
                    }),
                Ok(Some(Within::Over)) => Reading::NoRecord,
                Ok(None) => continue,
                Err(_) => Reading::Unreadable,
            };
            let capture = stem.capture_name();
            let capture_fits = match self.found(&capture) {
                Ok(None) => true,
                Ok(Some(_)) => usable(&capture),
                Err(_) => false,
            };
            let file = if old_file(name) { Age::Old } else { Age::Young };
            let fit = if capture_fits {
                Room::Fits
            } else {
                Room::Blocked
            };
            match sweeps(&reading, file, fit) {
                Sweeps::Nothing => {}
                Sweeps::Record => {
                    let _ = self.unlink(name);
                }
                Sweeps::Pair => {
                    let _ = take_pair(name, &capture, &mut |name| self.unlink(name));
                }
            }
        }
        for name in &names {
            let Some((stem, Kind::Capture)) = Stem::of_path(&self.dir.join(name)) else {
                continue;
            };
            if spared(&stem) {
                continue;
            }
            if matches!(self.found(&stem.record_name()), Ok(None)) && old_file(name) && usable(name)
            {
                let _ = self.unlink(name);
            }
        }
        for name in &names {
            let Some(base) = name.strip_suffix(PART) else {
                continue;
            };
            let Some((stem, _)) = Stem::of_path(&self.dir.join(base)) else {
                continue;
            };
            if !spared(&stem) && old_file(name) && usable(name) {
                let _ = self.unlink(name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Age, Reading, Room, Sweeps, sweeps, take_pair};

    #[test]
    fn the_sweep_leaves_a_record_it_could_not_read() {
        let record = |old| Reading::Record { old };
        let (old, young) = (Age::Old, Age::Young);
        let (fits, blocked) = (Room::Fits, Room::Blocked);
        for (reading, file, capture, want) in [
            (Reading::Unreadable, old, fits, Sweeps::Nothing),
            (Reading::NoRecord, old, fits, Sweeps::Record),
            (Reading::NoRecord, young, fits, Sweeps::Nothing),
            (record(true), young, fits, Sweeps::Pair),
            (record(true), old, blocked, Sweeps::Nothing),
            (record(false), old, fits, Sweeps::Nothing),
        ] {
            assert_eq!(sweeps(&reading, file, capture), want);
        }
    }

    #[test]
    fn a_pair_goes_record_first_and_its_capture_only_once_the_record_is_gone() {
        let mut asked = Vec::new();
        let failed = take_pair("r", "c", &mut |name| {
            asked.push(name.to_owned());
            if name == "r" {
                Err("busy".to_owned())
            } else {
                Ok(())
            }
        });
        assert_eq!(failed, Err(("r".to_owned(), "busy".to_owned())));
        assert_eq!(asked, ["r"]);
        let mut asked = Vec::new();
        let done = take_pair("r", "c", &mut |name| {
            asked.push(name.to_owned());
            Ok(())
        });
        assert_eq!(done, Ok(()));
        assert_eq!(asked, ["r", "c"]);
    }
}
