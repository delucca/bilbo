use std::error::Error;
use std::fmt;
use std::path::PathBuf;
use std::time::SystemTime;

use bilbo_settings::fault::Fault;

use crate::id::{Id, MintError, Short};
use crate::labels::{CaptureLabel, StoredLabels, Tags};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub id: Id,
    pub kind: String,
    pub labels: StoredLabels,
    /// Whole milliseconds: the store truncates before writing.
    pub captured: SystemTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Generation(pub u32);

/// Records are numbered from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordRange {
    pub first: u64,
    pub count: u64,
}

/// What was captured: its byte offset and a hash of its bytes up to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub end: u64,
    pub hash: u128,
}

impl Mark {
    pub fn of(bytes: &[u8]) -> Self {
        Self {
            end: bytes.len() as u64,
            hash: xxhash_rust::xxh3::xxh3_128(bytes),
        }
    }

    pub fn begins(&self, bytes: &[u8]) -> bool {
        usize::try_from(self.end)
            .ok()
            .and_then(|end| bytes.get(..end))
            .is_some_and(|prefix| Self::of(prefix) == *self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    pub modified: SystemTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head {
    pub id: Id,
    pub generation: Generation,
    pub records: u64,
    pub mark: Mark,
    /// `None` until a capture records one; the catalog is rebuilt without them.
    pub stamp: Option<Stamp>,
}

pub struct Capture<'a> {
    pub label: &'a CaptureLabel,
    /// Used at first capture only.
    pub kind: &'a str,
    /// Used at first capture only; `None` mints one.
    pub id: Option<Id>,
    /// The entry this one belongs to, such as a subagent's session. Used at first capture only.
    pub id_label: Option<Id>,
    pub tags: &'a Tags,
    /// What was captured, as it was before its bytes were read.
    pub stamp: Option<Stamp>,
    pub bytes: &'a [u8],
    /// Each record's end offset: strictly rising, the last equal to `bytes.len()`.
    pub ends: &'a [usize],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    pub id: Id,
    pub generation: Generation,
    pub records: RecordRange,
    pub raw_bytes: u64,
    /// Bytes appended to `open.seg`, frame headers and the meta frame included.
    pub stored_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Captured {
    New(Kept),
    Appended(Kept),
    NewGeneration(Kept),
    Unchanged(Id),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Meta(Id),
    Records {
        id: Id,
        generation: Generation,
        records: RecordRange,
    },
}

impl Change {
    #[must_use]
    pub fn id(&self) -> Id {
        match self {
            Change::Meta(id) | Change::Records { id, .. } => *id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    catalog: [u8; 16],
    seq: u64,
}

impl Cursor {
    #[must_use]
    pub fn start() -> Cursor {
        Cursor::at([0; 16], 0)
    }

    #[must_use]
    pub fn at(catalog: [u8; 16], seq: u64) -> Cursor {
        Cursor { catalog, seq }
    }

    #[must_use]
    pub fn catalog(&self) -> [u8; 16] {
        self.catalog
    }

    #[must_use]
    pub fn seq(&self) -> u64 {
        self.seq
    }
}

#[derive(Debug)]
pub enum CaptureError {
    /// Refused per file.
    IdHeld { id: Id, by: Option<CaptureLabel> },
    /// Refused per file: the kind's records do not cover its bytes.
    Records(String),
    /// Refused per file: a frame holds at most 4 GiB.
    TooLarge,
    /// Stops the run.
    Store(StoreError),
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IdHeld {
                id,
                by: Some(label),
            } => {
                write!(f, "its id {id} is held by {label}")
            }
            Self::IdHeld { id, by: None } => write!(f, "its id {id} is held by another entry"),
            Self::Records(what) => write!(f, "its records do not cover it: {what}"),
            Self::TooLarge => f.write_str("it is too large to keep: a frame holds at most 4 GiB"),
            Self::Store(error) => write!(f, "{error}"),
        }
    }
}

impl Error for CaptureError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            _ => None,
        }
    }
}

impl From<StoreError> for CaptureError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

#[derive(Debug)]
pub enum StoreError {
    Io {
        action: &'static str,
        path: PathBuf,
        fault: Fault,
    },
    Damaged {
        path: PathBuf,
        offset: u64,
        what: String,
    },
    Newer {
        path: PathBuf,
        version: u32,
    },
    Catalog {
        path: PathBuf,
        error: String,
    },
    Missing(String),
    ReadOnly,
    /// An earlier write failed or was stopped half way: the store must be opened again.
    Poisoned,
    TooManyGenerations(Id),
    MetaTooLarge,
    /// A minted id is already held by an entry.
    IdTaken(Id),
    MetaMismatch {
        meta: Id,
        given: Id,
    },
    CaptureHeld {
        label: CaptureLabel,
        by: Id,
    },
    /// A folder that group or others can write: bilbo will not use it.
    Unsafe(PathBuf),
    /// An id could not be made: the clock or `/dev/urandom` failed.
    Id(MintError),
    /// The state folder was first opened for another store root.
    OtherRoot {
        state: PathBuf,
        recorded: PathBuf,
        asked: PathBuf,
    },
    /// A test hook stopped the store at this step (the step's `Debug` name).
    Stopped(String),
    /// The root holds bilbo 0.20's `notes/` or `library/`.
    Older(PathBuf),
    /// The state or cache folder is the root or lies beneath it: the root holds only segments.
    Inside {
        folder: &'static str,
        path: PathBuf,
        root: PathBuf,
    },
    /// A writer holds the store: a writer set the again flag for it, a reader waited as long as its options allow.
    Busy,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io {
                action,
                path,
                fault,
            } => write!(f, "cannot {action} {}: {fault}", path.display()),
            Self::Damaged { path, offset, what } => {
                write!(f, "{} is damaged at byte {offset}: {what}", path.display())
            }
            Self::Newer { path, version } => write!(
                f,
                "{} is segment format {version}; this bilbo reads formats 1 and 2",
                path.display()
            ),
            Self::Catalog { path, error } => {
                write!(f, "cannot use the catalog {}: {error}", path.display())
            }
            Self::Missing(what) => f.write_str(what),
            Self::Older(folder) => write!(f, "{} belongs to bilbo 0.20", folder.display()),
            Self::Inside { folder, path, root } => write!(
                f,
                "the {folder} folder {} is inside the store root {}, which holds only segments",
                path.display(),
                root.display()
            ),
            Self::ReadOnly => f.write_str("the store is open read-only"),
            Self::Unsafe(path) => write!(
                f,
                "{} can be written by others; bilbo will not use it",
                path.display()
            ),
            Self::Id(error) => write!(f, "cannot make an id: {error}"),
            Self::Poisoned => f.write_str("the store stopped on an error; open it again"),
            Self::TooManyGenerations(id) => write!(f, "entry {id} has too many generations"),
            Self::MetaTooLarge => f.write_str("a meta field is larger than 4 GiB"),
            Self::IdTaken(id) => write!(f, "minted id {id} is already held"),
            Self::MetaMismatch { meta, given } => write!(f, "meta for {meta} given to {given}"),
            Self::CaptureHeld { label, by } => {
                write!(f, "the capture label {label} is held by {by}")
            }
            Self::OtherRoot {
                state,
                recorded,
                asked,
            } => write!(
                f,
                "the state folder {} belongs to the store at {}, not {}",
                state.display(),
                recorded.display(),
                asked.display()
            ),
            Self::Stopped(step) => write!(f, "stopped at the test hook {step}"),
            Self::Busy => f.write_str("another bilbo is writing the store"),
        }
    }
}

impl Error for StoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { fault, .. } => Some(fault),
            Self::Id(error) => Some(error),
            _ => None,
        }
    }
}

pub trait Entries {
    fn capture(&mut self, input: &Capture<'_>) -> Result<Captured, CaptureError>;
    /// Returns the bytes the store grew by.
    fn set_meta(&mut self, id: Id, meta: &Meta) -> Result<u64, StoreError>;
    fn read(
        &self,
        id: Id,
        generation: Generation,
        records: RecordRange,
    ) -> Result<Vec<Vec<u8>>, StoreError>;
    fn meta(&self, id: Id) -> Result<Option<Meta>, StoreError>;
    fn changes(&self, since: &Cursor) -> Result<(Vec<Change>, Cursor), StoreError>;
    fn by_capture(&self, label: &CaptureLabel) -> Result<Option<Head>, StoreError>;
    /// `None` asks for the newest generation. `Ok(None)`: no such entry or generation.
    fn extent(
        &self,
        id: Id,
        generation: Option<Generation>,
    ) -> Result<Option<(Generation, u64)>, StoreError>;
    /// The entries whose capture label holds `part`, whatever the case of its ASCII letters, in id order.
    fn captures_with(&self, part: &str) -> Result<Vec<(Id, CaptureLabel)>, StoreError>;
    fn by_shorts(&self, shorts: &[Short]) -> Result<Vec<Id>, StoreError>;
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::{Path, PathBuf};

    use xxhash_rust::xxh3;

    use bilbo_settings::fault::Fault;

    use crate::id::MintError;

    use super::{CaptureError, Cursor, Mark, StoreError};
    use crate::id::Id;
    use crate::labels::CaptureLabel;

    #[test]
    fn a_mark_is_the_length_of_its_bytes_and_their_digest() {
        let cases: [&[u8]; 3] = [b"a\n", b"first\nsecond\n", b"\x00\xff tail"];
        for bytes in cases {
            let mark = Mark::of(bytes);
            assert_eq!(mark.end, bytes.len() as u64);
            assert_eq!(mark.hash, xxh3::xxh3_128(bytes));
        }
        let nothing = Mark::of(b"");
        assert_eq!(nothing.end, 0);
        assert_eq!(nothing.hash, xxh3::xxh3_128(b""));
    }

    #[test]
    fn bytes_begin_with_a_mark_only_when_their_first_bytes_have_its_digest() {
        let mark = Mark::of(b"a\nb\n");
        let cases: [(&str, &[u8], bool); 6] = [
            ("the same bytes", b"a\nb\n", true),
            ("the bytes and more", b"a\nb\nc\n", true),
            ("fewer bytes", b"a\nb", false),
            ("one byte changed inside", b"a\nx\n", false),
            ("one byte changed after", b"a\nb\nz", true),
            ("other bytes of the same length", b"c\nd\n", false),
        ];
        for (name, bytes, expected) in cases {
            assert_eq!(mark.begins(bytes), expected, "{name}");
        }
        for bytes in [&b""[..], b"anything"] {
            assert!(Mark::of(b"").begins(bytes));
        }
    }

    #[test]
    fn every_error_says_what_failed_and_where() {
        let id = Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DB").expect("id");
        let label = CaptureLabel::file(Path::new("/n/a.md")).expect("label");
        let path = PathBuf::from("/s/open.seg");
        let cases = [
            (
                StoreError::Io {
                    action: "lock",
                    path: path.clone(),
                    fault: Fault::new(io::Error::other("busy")),
                }
                .to_string(),
                "cannot lock /s/open.seg: busy",
            ),
            (
                StoreError::Damaged {
                    path: path.clone(),
                    offset: 12,
                    what: "checksum mismatch".into(),
                }
                .to_string(),
                "/s/open.seg is damaged at byte 12: checksum mismatch",
            ),
            (
                StoreError::Newer {
                    path: path.clone(),
                    version: 3,
                }
                .to_string(),
                "/s/open.seg is segment format 3; this bilbo reads formats 1 and 2",
            ),
            (
                StoreError::Catalog {
                    path: PathBuf::from("/c/catalog.sqlite"),
                    error: "locked".into(),
                }
                .to_string(),
                "cannot use the catalog /c/catalog.sqlite: locked",
            ),
            (
                StoreError::Missing("no entry X".into()).to_string(),
                "no entry X",
            ),
            (
                StoreError::ReadOnly.to_string(),
                "the store is open read-only",
            ),
            (
                StoreError::Stopped("Appended".into()).to_string(),
                "stopped at the test hook Appended",
            ),
            (
                CaptureError::IdHeld {
                    id,
                    by: Some(label),
                }
                .to_string(),
                "its id 01JC5Q3V7XKM4P8R2T6W9YB0DB is held by file:/n/a.md",
            ),
            (
                CaptureError::IdHeld { id, by: None }.to_string(),
                "its id 01JC5Q3V7XKM4P8R2T6W9YB0DB is held by another entry",
            ),
            (
                CaptureError::Records("ends rise".into()).to_string(),
                "its records do not cover it: ends rise",
            ),
            (
                CaptureError::TooLarge.to_string(),
                "it is too large to keep: a frame holds at most 4 GiB",
            ),
            (
                StoreError::Unsafe(PathBuf::from("/s")).to_string(),
                "/s can be written by others; bilbo will not use it",
            ),
            (
                StoreError::Id(MintError::Clock).to_string(),
                "cannot make an id: the clock is before 1970",
            ),
            (
                StoreError::Poisoned.to_string(),
                "the store stopped on an error; open it again",
            ),
            (
                StoreError::TooManyGenerations(id).to_string(),
                "entry 01JC5Q3V7XKM4P8R2T6W9YB0DB has too many generations",
            ),
            (
                StoreError::MetaTooLarge.to_string(),
                "a meta field is larger than 4 GiB",
            ),
            (
                StoreError::IdTaken(id).to_string(),
                "minted id 01JC5Q3V7XKM4P8R2T6W9YB0DB is already held",
            ),
            (
                StoreError::MetaMismatch {
                    meta: id,
                    given: id,
                }
                .to_string(),
                "meta for 01JC5Q3V7XKM4P8R2T6W9YB0DB given to 01JC5Q3V7XKM4P8R2T6W9YB0DB",
            ),
            (
                StoreError::CaptureHeld {
                    label: CaptureLabel::file(Path::new("/n/a.md")).expect("label"),
                    by: id,
                }
                .to_string(),
                "the capture label file:/n/a.md is held by 01JC5Q3V7XKM4P8R2T6W9YB0DB",
            ),
            (
                StoreError::OtherRoot {
                    state: PathBuf::from("/s"),
                    recorded: PathBuf::from("/r1"),
                    asked: PathBuf::from("/r2"),
                }
                .to_string(),
                "the state folder /s belongs to the store at /r1, not /r2",
            ),
            (
                CaptureError::Store(StoreError::ReadOnly).to_string(),
                "the store is open read-only",
            ),
            (
                StoreError::Busy.to_string(),
                "another bilbo is writing the store",
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(text, expected);
        }
    }

    #[test]
    fn a_cursor_starts_at_the_zero_catalog_and_sequence() {
        let start = Cursor::start();
        assert_eq!(start.catalog(), [0; 16]);
        assert_eq!(start.seq(), 0);
        assert_eq!(Cursor::at([1; 16], 7).seq(), 7);
    }

    #[test]
    fn an_error_names_its_cause() {
        use std::error::Error;
        let io_error = StoreError::Io {
            action: "read",
            path: PathBuf::from("/s"),
            fault: Fault::new(io::Error::other("busy")),
        };
        assert_eq!(
            io_error.source().map(ToString::to_string),
            Some("busy".into())
        );
        let id_error = StoreError::Id(MintError::Exhausted);
        assert_eq!(
            id_error.source().map(ToString::to_string),
            Some("no id is greater than the greatest id".into())
        );
        assert!(StoreError::ReadOnly.source().is_none());
        let wrapped = CaptureError::Store(StoreError::ReadOnly);
        assert_eq!(
            wrapped.source().map(ToString::to_string),
            Some("the store is open read-only".into())
        );
        assert!(CaptureError::TooLarge.source().is_none());
    }

    #[test]
    fn an_error_of_the_system_is_said_in_words_and_an_id_failure_too() {
        let os = |code| Fault::new(io::Error::from_raw_os_error(code));
        assert_eq!(
            StoreError::Io {
                action: "create",
                path: PathBuf::from("/s/open.seg"),
                fault: os(13),
            }
            .to_string(),
            "cannot create /s/open.seg: permission denied"
        );
        assert_eq!(
            StoreError::Id(MintError::Random(os(13))).to_string(),
            "cannot make an id: cannot read /dev/urandom: permission denied"
        );
    }
}
