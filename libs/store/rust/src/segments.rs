use bilbo_settings::fault::Fault;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::FileExt;
use std::path::{Component, Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::capture::{self, Action};
use crate::catalog::{self, Catalog, Fresh, Owner, Place};
use crate::entries::{
    Capture, CaptureError, Captured, Change, Cursor, Entries, Generation, Head, Kept, Meta,
    RecordRange, Stamp, StoreError,
};
use crate::files::{self, Create};
use crate::frame;
use crate::id::{Id, Short};
use crate::labels::{CaptureLabel, Filed, Labels, Relabel, StoredLabels, Tag, Tagged};
use crate::layout::Layout;
use crate::limits::{Compression, TearBudget};
use crate::meta;
use crate::opaque;
use crate::sealed::Sealed;

pub type Hook = Box<dyn FnMut(Step) -> io::Result<()> + Send>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// A writer holds the exclusive lock.
    Locked,
    /// A reader validated its paths and has not touched the store yet.
    Checked,
    /// The root passed the 0.20 guard; no folder is created yet.
    Guarded,
    /// The root or cache folder is about to be created.
    Creating,
    /// The root or cache folder exists and is not checked yet.
    Created,
    /// A new entry's meta frame is synced; its body frame is next.
    MetaSynced,
    /// A frame is written and not yet synced; a hook error here is a failed write.
    FrameWritten,
    /// A capture's frames are synced; its catalog commit is next.
    Appended,
    /// The marker is synced.
    SealMarked,
    /// The `.partial` copy is synced.
    SealCopied,
    /// The rename is done; the store root is not synced yet.
    SealRenamed,
    /// The store root is synced.
    SealSynced,
    /// The catalog names the new segment.
    SealCataloged,
    /// `open.seg` is cut to its header; the marker is next.
    SealCut,
    /// Recovery validated the sealed segment and synced the store root; it cuts `open.seg` next.
    RecoverySynced,
    /// Recovery cut `open.seg`; it removes the marker next.
    RecoveryCut,
    /// A writer found the store held and takes the again guard next.
    Asking,
    /// The again flag was clear; the store lock is released next, under the again guard.
    Releasing,
    /// Store lock and `store.writer` released; the again guard goes next.
    Released,
    Looked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    Wait,
    /// Set the again flag for a writer that holds the store and fail with `StoreError::Busy`;
    /// wait for readers.
    Flag,
}

pub enum Closed {
    Released,
    /// Another writer asked for one more run: the store is still open and locked.
    Again(Box<Store>),
}

impl std::fmt::Debug for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Released => "Released",
            Self::Again(_) => "Again",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    Waiting,
    CutTornTail {
        path: PathBuf,
        offset: u64,
        bytes: u64,
    },
    RebuiltCatalog {
        entries: u64,
        segments: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rebuild {
    Allowed,
    /// Discard the catalog and rebuild it from every segment. A growth stamp of the old catalog
    /// is kept when that catalog is this store's and the entry's head comes back the same.
    Always,
}

pub struct Options {
    pub seal_at: u64,
    /// Age of `open.seg`'s oldest frame at which `close` seals, whatever its size.
    pub seal_after: Duration,
    pub compression: Compression,
    /// The frame bytes the search after a torn frame may hash, in multiples of the file's size.
    pub tear_budget: TearBudget,
    pub wait: Duration,
    /// Between two tries of a waiting reader: `flock` has no timed wait.
    pub poll: Duration,
    pub hook: Option<Hook>,
    pub held: Held,
    pub rebuild: Rebuild,
}

struct Writer {
    file: File,
    len: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cache {
    /// Canonical and private, read under the store's lock, holding a catalog bound to this store's root and state.
    Own(PathBuf),
    Absent,
    /// The state folder has no `store.lock`: this read holds no lock.
    Unlocked,
    /// The folder holds no catalog this bilbo reads (none, unreadable, another catalog version).
    NoCatalog(PathBuf),
    OtherStore(PathBuf),
    /// Others can write it, another user owns it, or it cannot be looked at.
    Unsafe(PathBuf),
}

pub struct State {
    path: PathBuf,
    folder: File,
}

impl State {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn folder(&self) -> &File {
        &self.folder
    }

    pub fn try_clone(&self) -> io::Result<State> {
        Ok(State {
            path: self.path.clone(),
            folder: self.folder.try_clone()?,
        })
    }
}

pub struct Checked {
    configured: Layout,
    paths: Layout,
    options: Options,
    state: Option<State>,
}

impl Checked {
    pub fn state(&self) -> Option<&State> {
        self.state.as_ref()
    }

    pub fn open(self, notice: &mut dyn FnMut(Notice)) -> Result<Store, StoreError> {
        let Checked {
            configured,
            mut paths,
            options,
            state,
        } = self;
        let configured = &configured;
        let lock_path = lock_file(&paths);
        let lock = match File::open(&lock_path) {
            Ok(file) => {
                lock_shared_within(&file, &lock_path, options.wait, options.poll, notice)?;
                Some(file)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(files::io_err("lock", &lock_path, error)),
        };
        paths.root = current_root(&paths.root, configured)?;
        refuse_older(&paths.root, &configured.root)?;
        let layout = &paths;
        if lock.is_some() {
            check_root(layout, &layout.root, Root::Check)?;
        }
        let sealed = list_sealed(&layout.root)?;
        let reader_cache = judge_cache(configured, layout, lock.is_some());
        if let Cache::Own(cache) = &reader_cache
            && let Some(catalog) = kept_catalog(layout, cache, &sealed)
        {
            return Ok(Store {
                layout: layout.clone(),
                reader_cache,
                state,
                _writer: None,
                _lock: lock,
                writer: None,
                since: None,
                catalog,
                compressor: None,
                options,
                poisoned: false,
            });
        }
        let mut open = if lock.is_some() {
            files::read_optional(&open_seg(layout))?
        } else {
            None
        };
        if lock.is_some() {
            let named = files::read_optional(&marker_file(layout))?
                .as_deref()
                .and_then(marker_name);
            if let Some(name) = named {
                let path = segment_file(layout, &name);
                if let (Some(segment), Some(bytes)) =
                    (files::read_optional(&path)?, open.as_deref())
                    && bytes.len() > frame::SEGMENT_HEADER
                {
                    if bytes != segment {
                        return Err(damaged(
                            &path,
                            first_difference(bytes, &segment),
                            "the sealed segment differs from open.seg",
                        ));
                    }
                    open = None;
                }
            }
        }
        let mut catalog = Catalog::in_memory()?;
        populate(
            &mut catalog,
            layout,
            &sealed,
            open.as_deref(),
            options.tear_budget,
        )?;
        Ok(Store {
            layout: layout.clone(),
            reader_cache,
            state,
            _writer: None,
            _lock: lock,
            writer: None,
            since: None,
            catalog,
            compressor: None,
            options,
            poisoned: false,
        })
    }
}

pub struct Store {
    layout: Layout,
    reader_cache: Cache,
    state: Option<State>,
    /// Dropped before `_lock`: whoever holds `store.writer` holds the store lock too.
    _writer: Option<File>,
    _lock: Option<File>,
    writer: Option<Writer>,
    /// When `open.seg` got its oldest frame; `None` while it holds none.
    since: Option<SystemTime>,
    catalog: Catalog,
    compressor: Option<zstd::bulk::Compressor<'static>>,
    options: Options,
    poisoned: bool,
}

fn open_seg(layout: &Layout) -> PathBuf {
    layout.state.join("open.seg")
}

fn lock_file(layout: &Layout) -> PathBuf {
    layout.state.join("store.lock")
}

/// Held by every writer while it holds the store lock, so a writer that finds the store held can
/// tell a writer (which checks the again flag before releasing) from readers (which never do).
fn writer_file(layout: &Layout) -> PathBuf {
    layout.state.join("store.writer")
}

/// Opens a lock file, created private when missing and never truncated.
fn open_lock(path: &Path) -> Result<File, StoreError> {
    files::private_file()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|error| files::io_err("lock", path, error))
}

/// Asked under the again guard.
fn writer_holds(layout: &Layout) -> Result<bool, StoreError> {
    match open_lock(&writer_file(layout))?.try_lock() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(error)) => Err(files::io_err("lock", &writer_file(layout), error)),
    }
}

fn again_file(layout: &Layout) -> PathBuf {
    layout.state.join("store.again")
}

/// The catalog cannot say it: a body frame carries no time.
fn since_file(layout: &Layout) -> PathBuf {
    layout.state.join("open.since")
}

fn write_since(layout: &Layout, at: SystemTime) -> Result<(), StoreError> {
    let text = format!("{}\n", meta::millis(at));
    files::write_synced(&since_file(layout), text.as_bytes(), Create::Replace)
}

/// A missing, torn or future record is now, written down: a lost record delays a seal by at most
/// `seal_after`.
fn read_since(layout: &Layout) -> Result<SystemTime, StoreError> {
    let recorded = files::read_optional(&since_file(layout))?
        .and_then(|text| String::from_utf8(text).ok())
        .and_then(|text| text.strip_suffix('\n')?.parse::<i64>().ok())
        .map(meta::time_of);
    let now = SystemTime::now();
    match recorded.filter(|at| *at <= now) {
        Some(at) => Ok(at),
        None => {
            write_since(layout, now)?;
            Ok(now)
        }
    }
}

/// The flag is the file's length, set, taken and checked only under this lock; a holder releases
/// the store lock under it too, so a request cannot fall between its last look and its release.
///
/// Lock order: `store.lock`, then `store.writer`, then this guard (blocking). Whoever holds the
/// guard only tries the other two.
struct Guard {
    file: File,
    path: PathBuf,
}

impl Guard {
    fn take(layout: &Layout) -> Result<Guard, StoreError> {
        let path = again_file(layout);
        let file = open_lock(&path)?;
        file.lock()
            .map_err(|error| files::io_err("lock", &path, error))?;
        Ok(Guard { file, path })
    }

    fn set(&self) -> Result<(), StoreError> {
        self.file
            .set_len(1)
            .map_err(|error| files::io_err("write", &self.path, error))
    }

    /// Whether the flag was set; it is clear after.
    fn take_flag(&self) -> Result<bool, StoreError> {
        let set = self
            .file
            .metadata()
            .map_err(|error| files::io_err("read", &self.path, error))?
            .len()
            > 0;
        if set {
            self.file
                .set_len(0)
                .map_err(|error| files::io_err("write", &self.path, error))?;
        }
        Ok(set)
    }
}

fn marker_file(layout: &Layout) -> PathBuf {
    layout.state.join("sealing")
}

fn root_file(layout: &Layout) -> PathBuf {
    layout.state.join("root")
}

fn catalog_file(layout: &Layout) -> PathBuf {
    layout.cache.join("catalog.sqlite")
}

fn segment_file(layout: &Layout, name: &str) -> PathBuf {
    layout.root.join(format!("{name}.seg"))
}

fn partial_file(layout: &Layout, name: &str) -> PathBuf {
    layout.root.join(format!(".{name}.seg.partial"))
}

fn hook_io(hook: &mut Option<Hook>, step: Step) -> io::Result<()> {
    match hook {
        Some(hook) => hook(step),
        None => Ok(()),
    }
}

fn step(hook: &mut Option<Hook>, step: Step) -> Result<(), StoreError> {
    hook_io(hook, step).map_err(|_| StoreError::Stopped(format!("{step:?}")))
}

#[derive(Debug, Clone, Copy)]
enum Root {
    /// Compare with the record, if there is one.
    Check,
    /// Compare, and write the record when there is none.
    Record,
}

/// The state folder keeps the segments of one store root; another root must not share it.
/// A record that is empty or lacks its newline was torn: it counts as absent.
fn check_root(layout: &Layout, asked: &Path, mode: Root) -> Result<(), StoreError> {
    let path = root_file(layout);
    let whole = files::read_optional(&path)?.filter(|text| text.len() > 1 && text.ends_with(b"\n"));
    match whole {
        Some(text) => {
            let recorded = PathBuf::from(OsString::from_vec(text[..text.len() - 1].to_vec()));
            if recorded == asked {
                Ok(())
            } else {
                Err(StoreError::OtherRoot {
                    state: layout.state.clone(),
                    recorded,
                    asked: asked.to_path_buf(),
                })
            }
        }
        None if matches!(mode, Root::Record) => {
            let mut line = asked.as_os_str().as_bytes().to_vec();
            line.push(b'\n');
            let temporary = layout.state.join("root.tmp");
            files::write_synced(&temporary, &line, Create::Replace)?;
            fs::rename(&temporary, &path)
                .map_err(|error| files::io_err("rename", &temporary, error))?;
            files::sync_dir(&layout.state)
        }
        None => Ok(()),
    }
}

fn binding(layout: &Layout) -> Result<catalog::Binding, StoreError> {
    Ok(catalog::Binding {
        root: canonical(&layout.root)?.as_os_str().as_bytes().to_vec(),
        state: canonical(&layout.state)?.as_os_str().as_bytes().to_vec(),
    })
}

fn refuse_older(root: &Path, shown: &Path) -> Result<(), StoreError> {
    for name in ["notes", "library"] {
        let folder = root.join(name);
        match fs::symlink_metadata(&folder) {
            Ok(_) => return Err(StoreError::Older(shown.join(name))),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) => {}
            Err(error) => return Err(files::io_err("read", &folder, error)),
        }
    }
    Ok(())
}

/// The root as it is now, checked for 0.20's folders. A store uses this path from here on, never
/// the configured one: a link in the configured path could be repointed after it was checked.
/// The check is on a pathname, not a handle: each open checks the canonical root again once it
/// exists, and a root swapped for a link after that is the residual the folder guards accept.
fn guarded_root(configured: &Layout) -> Result<PathBuf, StoreError> {
    let root = files::resolve(&configured.root)?;
    refuse_older(&root, &configured.root)?;
    refuse_inside(configured, &root)?;
    Ok(root)
}

/// The root is one flat folder of segments: a state or cache folder in it, or the root itself,
/// would make the root hold more than segments. Compared lexically and with every link followed,
/// a dangling one included, so a link cannot hide the nesting.
fn refuse_inside(configured: &Layout, root: &Path) -> Result<(), StoreError> {
    let roots = root_forms(configured, root)?;
    for (folder, path) in [("state", &configured.state), ("cache", &configured.cache)] {
        if inside(&roots, path)? {
            return Err(StoreError::Inside {
                folder,
                path: path.clone(),
                root: configured.root.clone(),
            });
        }
    }
    Ok(())
}

fn root_forms(configured: &Layout, root: &Path) -> Result<[PathBuf; 3], StoreError> {
    Ok([
        lexical(&configured.root),
        root.to_path_buf(),
        files::follow(&configured.root)?,
    ])
}

fn inside(roots: &[PathBuf; 3], path: &Path) -> Result<bool, StoreError> {
    let lexical = lexical(path);
    let followed = files::follow(&lexical)?;
    Ok(roots
        .iter()
        .any(|root| lexical.starts_with(root) || followed.starts_with(root)))
}

/// `path` without `.` and without the components `..` cancels.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir
                if matches!(out.components().next_back(), Some(Component::Normal(_))) =>
            {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// A root that is gone is no store to a reader, not an I/O failure.
fn vanished(error: StoreError, configured: &Layout) -> StoreError {
    match error {
        StoreError::Io { fault, .. } if fault.kind() == io::ErrorKind::NotFound => {
            StoreError::Missing(format!("no store at {}", configured.root.display()))
        }
        other => other,
    }
}

/// Where `root` leads now. A reader binds and reads this path, so a link swapped in since the
/// last look is seen by the binding check.
fn current_root(root: &Path, configured: &Layout) -> Result<PathBuf, StoreError> {
    canonical(root).map_err(|error| vanished(error, configured))
}

/// Creates `dir` private if it is missing and returns it canonical, checked after the creation.
fn make_private(dir: &Path, hook: &mut Option<Hook>) -> Result<PathBuf, StoreError> {
    files::check_parents(dir)?;
    step(hook, Step::Creating)?;
    files::create_dir(dir)?;
    step(hook, Step::Created)?;
    files::check_private(dir)?;
    files::check_parents(dir)?;
    canonical(dir)
}

fn canonical(path: &Path) -> Result<PathBuf, StoreError> {
    fs::canonicalize(path).map_err(|error| files::io_err("read", path, error))
}

/// Whether the store lock was given. A writer that holds it is asked to run again (`StoreError::Busy`); `false` is readers.
/// The guard is dropped on return: nobody blocks on `store.lock` while holding it.
fn taken_or_asked(layout: &Layout, lock: &File, lock_path: &Path) -> Result<bool, StoreError> {
    let guard = Guard::take(layout)?;
    match lock.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) if writer_holds(layout)? => {
            guard.set()?;
            Err(StoreError::Busy)
        }
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(error)) => Err(files::io_err("lock", lock_path, error)),
    }
}

fn lock_shared_within(
    file: &File,
    path: &Path,
    wait: Duration,
    poll: Duration,
    notice: &mut dyn FnMut(Notice),
) -> Result<(), StoreError> {
    let started = Instant::now();
    let mut said = false;
    loop {
        match file.try_lock_shared() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) => {
                let left = wait.saturating_sub(started.elapsed());
                if left.is_zero() {
                    return Err(StoreError::Busy);
                }
                if !said {
                    notice(Notice::Waiting);
                    said = true;
                }
                thread::sleep(poll.min(left));
            }
            Err(TryLockError::Error(error)) => return Err(files::io_err("lock", path, error)),
        }
    }
}

fn kept_catalog(layout: &Layout, cache: &Path, sealed: &[(String, u64)]) -> Option<Catalog> {
    if files::read_optional(&marker_file(layout)).ok()?.is_some() {
        return None;
    }
    let open_len = fs::metadata(open_seg(layout)).ok()?.len();
    if open_len > frame::SEGMENT_HEADER as u64 {
        let mut head = [0u8; frame::SEGMENT_HEADER];
        File::open(open_seg(layout))
            .ok()?
            .read_exact_at(&mut head, 0)
            .ok()?;
        if holds_older_frames(&head) {
            return None;
        }
    }
    Catalog::open_unchanged(
        &cache.join("catalog.sqlite"),
        &binding(layout).ok()?,
        sealed,
        open_len,
    )
}

fn holds_older_frames(open: &[u8]) -> bool {
    open.len() >= frame::SEGMENT_HEADER
        && matches!(
            frame::check_segment_header(open),
            Ok(frame::HeaderState::Whole(format)) if format < frame::FORMAT
        )
}

fn judge_cache(configured: &Layout, layout: &Layout, locked: bool) -> Cache {
    if !locked {
        return Cache::Unlocked;
    }
    let Ok(resolved) = files::resolve(&configured.cache) else {
        return Cache::Unsafe(configured.cache.clone());
    };
    match fs::metadata(&resolved) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Cache::Absent,
        Err(_) => return Cache::Unsafe(resolved),
    }
    if let Err(error) = files::check_parents(&resolved) {
        return Cache::Unsafe(match error {
            StoreError::Unsafe(ancestor) => ancestor,
            _ => resolved,
        });
    }
    if files::check_private(&resolved).is_err() {
        return Cache::Unsafe(resolved);
    }
    let Ok(cache) = canonical(&resolved) else {
        return Cache::Unsafe(resolved);
    };
    let Ok(binding) = binding(layout) else {
        return Cache::Unsafe(cache);
    };
    match Catalog::owner(&cache.join("catalog.sqlite"), &binding) {
        Owner::Bound => Cache::Own(cache),
        Owner::Other => Cache::OtherStore(cache),
        Owner::Unknown => Cache::NoCatalog(cache),
    }
}

fn list_sealed(root: &Path) -> Result<Vec<(String, u64)>, StoreError> {
    let mut sealed = Vec::new();
    for entry in fs::read_dir(root).map_err(|error| files::io_err("list", root, error))? {
        let entry = entry.map_err(|error| files::io_err("list", root, error))?;
        let name = entry.file_name();
        let Some(stem) = name.to_str().and_then(|name| name.strip_suffix(".seg")) else {
            continue;
        };
        if Id::parse(stem).is_none() {
            continue;
        }
        let length = entry
            .metadata()
            .map_err(|error| files::io_err("list", &entry.path(), error))?
            .len();
        sealed.push((stem.to_string(), length));
    }
    sealed.sort();
    Ok(sealed)
}

fn holding_in(layout: &Layout, hook: &mut Option<Hook>) -> Holding {
    let mut looks = vec![look_at(&open_seg(layout))];
    if hook_io(hook, Step::Looked).is_err() {
        return Holding::Unknown;
    }
    match fs::read_dir(&layout.root) {
        Ok(list) => {
            for item in list {
                let Ok(item) = item else {
                    looks.push(Look::Unreadable);
                    continue;
                };
                let name = item.file_name();
                let is_segment = name
                    .to_str()
                    .and_then(|name| name.strip_suffix(".seg"))
                    .is_some_and(|stem| Id::parse(stem).is_some());
                if is_segment {
                    looks.push(look_at(&item.path()));
                }
            }
        }
        Err(_) => looks.push(Look::Unreadable),
    }
    judge(&looks)
}

/// What a store holds, as far as its segment files say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holding {
    /// Every segment file is exactly one header long, or there is none.
    Nothing,
    Entry,
    /// A file or a place could not be read as a segment, so nothing is said.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Look {
    Missing,
    Unreadable,
    Seen { length: u64, head: Vec<u8> },
}

fn look_at(path: &Path) -> Look {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Look::Missing,
        Err(_) => return Look::Unreadable,
    };
    if !meta.file_type().is_file() {
        return Look::Unreadable;
    }
    let mut head = Vec::new();
    let read = File::open(path).and_then(|file| {
        file.take(frame::SEGMENT_HEADER as u64)
            .read_to_end(&mut head)
    });
    match read {
        Ok(_) => Look::Seen {
            length: meta.len(),
            head,
        },
        Err(_) => Look::Unreadable,
    }
}

fn judge(looks: &[Look]) -> Holding {
    let mut unknown = false;
    for look in looks {
        match look {
            Look::Missing => {}
            Look::Unreadable => unknown = true,
            Look::Seen { length, head } => match frame::check_segment_header(head) {
                Ok(frame::HeaderState::Whole(_)) if *length > frame::SEGMENT_HEADER as u64 => {
                    return Holding::Entry;
                }
                Ok(frame::HeaderState::Whole(_)) => {}
                _ => unknown = true,
            },
        }
    }
    if unknown {
        Holding::Unknown
    } else {
        Holding::Nothing
    }
}

fn marker_name(text: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(text).ok()?.strip_suffix('\n')?;
    Id::parse(text).map(|_| text.to_string())
}

fn damaged(path: &Path, offset: u64, what: impl Into<String>) -> StoreError {
    StoreError::Damaged {
        path: path.to_path_buf(),
        offset,
        what: what.into(),
    }
}

fn header_fault(path: &Path, fault: frame::HeaderFault) -> StoreError {
    match fault {
        frame::HeaderFault::Bad(what) => damaged(path, 0, what),
        frame::HeaderFault::Newer(version) => StoreError::Newer {
            path: path.to_path_buf(),
            version,
        },
    }
}

fn first_difference(a: &[u8], b: &[u8]) -> u64 {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len())) as u64
}

fn apply_frame(
    batch: &mut catalog::Batch<'_>,
    segment: &str,
    path: &Path,
    offset: usize,
    frame: &frame::Frame<'_>,
    format: u32,
) -> Result<(), StoreError> {
    let place = Place {
        segment,
        path,
        offset: offset as u64,
        length: frame.total as u64,
    };
    match frame.header.kind {
        frame::Kind::Meta => {
            let decoded = frame::unpack(frame.payload)
                .and_then(|plain| meta::decode(frame.header.entry, &plain, format))
                .map_err(|what| damaged(path, offset as u64, what))?;
            batch.meta(&decoded, &place)
        }
        frame::Kind::Body => {
            frame::unpack(frame.payload)
                .and_then(|plain| frame::split_records(&plain, frame.header.count).map(|_| ()))
                .map_err(|what| damaged(path, offset as u64, what))?;
            batch.body(&frame.header, &place)
        }
    }
}

fn apply_walk(
    batch: &mut catalog::Batch<'_>,
    segment: &str,
    path: &Path,
    bytes: &[u8],
    from: usize,
    format: u32,
) -> Result<u64, StoreError> {
    let mut applied = 0;
    for item in frame::walk(bytes, from) {
        let (offset, frame) = item.map_err(|(at, fault)| damaged(path, at as u64, fault.what()))?;
        apply_frame(batch, segment, path, offset, &frame, format)?;
        applied += 1;
    }
    Ok(applied)
}

/// Fills an empty catalog from the sealed segments, then from the good frames of `open`.
fn populate(
    catalog: &mut Catalog,
    layout: &Layout,
    sealed: &[(String, u64)],
    open: Option<&[u8]>,
    budget: TearBudget,
) -> Result<u64, StoreError> {
    let mut batch = catalog.batch()?;
    let mut frames = 0;
    for (name, _) in sealed {
        let path = segment_file(layout, name);
        let bytes = files::read_file(&path)?;
        let format = match frame::check_segment_header(&bytes) {
            Ok(frame::HeaderState::Whole(format)) => format,
            Ok(frame::HeaderState::Torn) => {
                return Err(damaged(&path, 0, "the header is cut short"));
            }
            Err(fault) => return Err(header_fault(&path, fault)),
        };
        frames += apply_walk(
            &mut batch,
            name,
            &path,
            &bytes,
            frame::SEGMENT_HEADER,
            format,
        )?;
        batch.set_segment(name, bytes.len() as u64)?;
    }
    if let Some(bytes) = open {
        let path = open_seg(layout);
        match frame::check_segment_header(bytes) {
            Ok(frame::HeaderState::Whole(format)) => {
                let end = frame::good_end(bytes, budget)
                    .map_err(|damage| damaged(&path, damage.offset, damage.what))?;
                frames += apply_walk(
                    &mut batch,
                    catalog::OPEN,
                    &path,
                    &bytes[..end],
                    frame::SEGMENT_HEADER,
                    format,
                )?;
                batch.set_segment(catalog::OPEN, end as u64)?;
            }
            Ok(frame::HeaderState::Torn) => batch.set_segment(catalog::OPEN, 0)?,
            Err(fault) => return Err(header_fault(&path, fault)),
        }
    }
    batch.commit()?;
    Ok(frames)
}

fn rebuild(
    layout: &Layout,
    binding: &catalog::Binding,
    sealed: &[(String, u64)],
    open: &[u8],
    budget: TearBudget,
    notice: &mut dyn FnMut(Notice),
) -> Result<Catalog, StoreError> {
    let mut catalog = Catalog::create(&catalog_file(layout), binding)?;
    let frames = populate(&mut catalog, layout, sealed, Some(open), budget)?;
    if frames > 0 {
        let (entries, segments) = catalog.counts()?;
        notice(Notice::RebuiltCatalog { entries, segments });
    }
    Ok(catalog)
}

fn load_catalog(
    layout: &Layout,
    budget: TearBudget,
    mode: Rebuild,
    notice: &mut dyn FnMut(Notice),
) -> Result<Catalog, StoreError> {
    let binding = binding(layout)?;
    let sealed = list_sealed(&layout.root)?;
    let open = files::read_file(&open_seg(layout))?;
    let fresh = Catalog::open_current(&catalog_file(layout), &binding, &sealed, open.len() as u64);
    if mode == Rebuild::Always {
        let stamped = match fresh {
            Fresh::Current(catalog) | Fresh::CatchUp(catalog, _) => {
                catalog.stamped().unwrap_or_default()
            }
            Fresh::Rebuild => Vec::new(),
        };
        let mut catalog = rebuild(layout, &binding, &sealed, &open, budget, notice)?;
        catalog.restamp(&stamped)?;
        return Ok(catalog);
    }
    let fresh = if open.len() > frame::SEGMENT_HEADER && holds_older_frames(&open) {
        drop(fresh);
        Fresh::Rebuild
    } else {
        fresh
    };
    match fresh {
        Fresh::Current(catalog) => Ok(catalog),
        Fresh::CatchUp(mut catalog, from) => {
            let caught_up = (|| {
                let format = match frame::check_segment_header(&open) {
                    Ok(frame::HeaderState::Whole(format)) => format,
                    Ok(frame::HeaderState::Torn) => {
                        return Err(damaged(&open_seg(layout), 0, "the header is cut short"));
                    }
                    Err(fault) => return Err(header_fault(&open_seg(layout), fault)),
                };
                let mut batch = catalog.batch()?;
                apply_walk(
                    &mut batch,
                    catalog::OPEN,
                    &open_seg(layout),
                    &open,
                    usize::try_from(from).unwrap_or(usize::MAX),
                    format,
                )?;
                batch.set_segment(catalog::OPEN, open.len() as u64)?;
                batch.commit()
            })();
            match caught_up {
                Ok(()) => Ok(catalog),
                Err(_) => {
                    drop(catalog);
                    rebuild(layout, &binding, &sealed, &open, budget, notice)
                }
            }
        }
        Fresh::Rebuild => rebuild(layout, &binding, &sealed, &open, budget, notice),
    }
}

/// Finishes or abandons a seal that an earlier writer began.
fn recover(layout: &Layout, hook: &mut Option<Hook>) -> Result<(), StoreError> {
    let marker = marker_file(layout);
    let Some(text) = files::read_optional(&marker)? else {
        return Ok(());
    };
    let Some(name) = marker_name(&text) else {
        files::remove_if_present(&marker)?;
        return files::sync_dir(&layout.state);
    };
    let sealed_path = segment_file(layout, &name);
    let Some(sealed) = files::read_optional(&sealed_path)? else {
        files::remove_if_present(&partial_file(layout, &name))?;
        files::sync_dir(&layout.root)?;
        files::remove_if_present(&marker)?;
        return files::sync_dir(&layout.state);
    };
    let open_path = open_seg(layout);
    let open = files::read_optional(&open_path)?.unwrap_or_default();
    if open.len() > frame::SEGMENT_HEADER {
        if open != sealed {
            return Err(damaged(
                &sealed_path,
                first_difference(&open, &sealed),
                "the sealed segment differs from open.seg",
            ));
        }
    } else {
        match frame::check_segment_header(&sealed) {
            Ok(frame::HeaderState::Whole(_)) => {}
            Ok(frame::HeaderState::Torn) => {
                return Err(damaged(&sealed_path, 0, "the header is cut short"));
            }
            Err(fault) => return Err(header_fault(&sealed_path, fault)),
        }
        if let Some(Err((at, fault))) =
            frame::walk(&sealed, frame::SEGMENT_HEADER).find(Result::is_err)
        {
            return Err(damaged(&sealed_path, at as u64, fault.what()));
        }
    }
    files::sync_dir(&layout.root)?;
    step(hook, Step::RecoverySynced)?;
    if open.len() > frame::SEGMENT_HEADER {
        cut(&open_path, frame::SEGMENT_HEADER as u64)?;
    }
    step(hook, Step::RecoveryCut)?;
    files::remove_if_present(&marker)?;
    files::sync_dir(&layout.state)
}

fn cut(path: &Path, length: u64) -> Result<(), StoreError> {
    let file = OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|error| files::io_err("cut", path, error))?;
    file.set_len(length)
        .and_then(|()| file.sync_all())
        .map_err(|error| files::io_err("cut", path, error))
}

fn prepare_open_seg(
    layout: &Layout,
    budget: TearBudget,
    notice: &mut dyn FnMut(Notice),
) -> Result<(Writer, u32), StoreError> {
    let path = open_seg(layout);
    let mut format = frame::FORMAT;
    match files::read_optional(&path)? {
        None => {
            files::write_synced(&path, &frame::segment_header(), Create::New)?;
            files::sync_dir(&layout.state)?;
        }
        Some(bytes) => match frame::check_segment_header(&bytes) {
            Err(fault) => return Err(header_fault(&path, fault)),
            Ok(frame::HeaderState::Torn) => {
                files::write_synced(&path, &frame::segment_header(), Create::Replace)?;
                notice(Notice::CutTornTail {
                    path: path.clone(),
                    offset: 0,
                    bytes: bytes.len() as u64,
                });
            }
            Ok(frame::HeaderState::Whole(found)) => {
                format = found;
                let end = frame::good_end(&bytes, budget)
                    .map_err(|damage| damaged(&path, damage.offset, damage.what))?;
                if end < bytes.len() {
                    cut(&path, end as u64)?;
                    notice(Notice::CutTornTail {
                        path: path.clone(),
                        offset: end as u64,
                        bytes: (bytes.len() - end) as u64,
                    });
                }
            }
        },
    }
    let file = OpenOptions::new()
        .read(true)
        .append(true)
        .open(&path)
        .map_err(|error| files::io_err("write", &path, error))?;
    let len = file
        .metadata()
        .map_err(|error| files::io_err("read", &path, error))?
        .len();
    Ok((Writer { file, len }, format))
}

struct Pending {
    bytes: Vec<u8>,
    pieces: Vec<(Piece, usize, usize)>,
    stamp: Option<(Id, Option<Stamp>)>,
}

enum Piece {
    Meta(Meta),
    Body(frame::Header),
}

impl Store {
    /// What both opens refuse before they create or write anything, so a caller with nothing to
    /// keep still reports a root it must not use. Creates nothing.
    pub fn check(layout: &Layout) -> Result<(), StoreError> {
        guarded_root(layout).map(|_| ())
    }

    pub fn state_folder(configured: &Layout, make: bool) -> Result<Option<State>, StoreError> {
        let state = files::resolve(&configured.state)?;
        files::check_parents(&state)?;
        if make {
            files::create_dir(&state)?;
        }
        files::check_private_if_present(&state)?;
        files::check_parents(&state)?;
        if !state.exists() {
            return Ok(None);
        }
        let path = canonical(&state)?;
        let folder = files::open_private_dir_checked(&path)?;
        Ok(Some(State { path, folder }))
    }

    pub fn is_inside_root(configured: &Layout, path: &Path) -> Result<bool, StoreError> {
        let root = files::resolve(&configured.root)?;
        inside(&root_forms(configured, &root)?, path)
    }

    pub fn open(
        configured: &Layout,
        mut options: Options,
        notice: &mut dyn FnMut(Notice),
    ) -> Result<Store, StoreError> {
        let root = guarded_root(configured)?;
        step(&mut options.hook, Step::Guarded)?;
        let root = make_private(&root, &mut options.hook)?;
        refuse_older(&root, &configured.root)?;
        let state = files::resolve(&configured.state)?;
        files::check_parents(&state)?;
        files::create_dir(&state)?;
        files::check_private(&state)?;
        files::check_parents(&state)?;
        let mut paths = Layout {
            root,
            state: canonical(&state)?,
            cache: configured.cache.clone(),
        };
        let layout = &paths;
        let lock_path = lock_file(layout);
        let lock = open_lock(&lock_path)?;
        match (lock.try_lock(), options.held) {
            (Ok(()), _) => {}
            (Err(TryLockError::WouldBlock), Held::Wait) => {
                notice(Notice::Waiting);
                lock.lock()
                    .map_err(|error| files::io_err("lock", &lock_path, error))?;
            }
            (Err(TryLockError::WouldBlock), Held::Flag) => {
                step(&mut options.hook, Step::Asking)?;
                if !taken_or_asked(layout, &lock, &lock_path)? {
                    notice(Notice::Waiting);
                    lock.lock()
                        .map_err(|error| files::io_err("lock", &lock_path, error))?;
                }
            }
            (Err(TryLockError::Error(error)), _) => {
                return Err(files::io_err("lock", &lock_path, error));
            }
        }
        // Blocks only while a writer that let go of the store lock drops this one too.
        let writer_lock = open_lock(&writer_file(layout))?;
        writer_lock
            .lock()
            .map_err(|error| files::io_err("lock", &writer_file(layout), error))?;
        check_root(layout, &layout.root, Root::Check)?;
        paths.cache = make_private(&files::resolve(&configured.cache)?, &mut options.hook)?;
        let layout = &paths;
        check_root(layout, &layout.root, Root::Record)?;
        step(&mut options.hook, Step::Locked)?;
        recover(layout, &mut options.hook)?;
        let (writer, format) = prepare_open_seg(layout, options.tear_budget, notice)?;
        let since = if writer.len > frame::SEGMENT_HEADER as u64 {
            Some(read_since(layout)?)
        } else {
            None
        };
        let catalog = load_catalog(layout, options.tear_budget, options.rebuild, notice)?;
        let mut store = Store {
            layout: layout.clone(),
            reader_cache: Cache::Own(layout.cache.clone()),
            state: None,
            _writer: Some(writer_lock),
            _lock: Some(lock),
            writer: Some(writer),
            since,
            catalog,
            compressor: Some(new_compressor(&layout.state, options.compression)?),
            options,
            poisoned: false,
        };
        if format == frame::OLDEST {
            if store.open_len() > frame::SEGMENT_HEADER as u64 {
                store.seal()?;
            }
            files::write_synced(&open_seg(layout), &frame::segment_header(), Create::Replace)?;
            files::sync_dir(&layout.state)?;
        }
        Ok(store)
    }

    pub fn open_read_only(
        configured: &Layout,
        options: Options,
        notice: &mut dyn FnMut(Notice),
    ) -> Result<Store, StoreError> {
        Store::checked(configured, options)?.open(notice)
    }

    pub fn checked(configured: &Layout, mut options: Options) -> Result<Checked, StoreError> {
        let root = guarded_root(configured)?;
        match fs::metadata(&configured.root) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(StoreError::Missing(format!(
                    "no store at {}",
                    configured.root.display()
                )));
            }
            Err(error) => return Err(files::io_err("read", &configured.root, error)),
        }
        step(&mut options.hook, Step::Guarded)?;
        let mut paths = Layout {
            root,
            state: files::resolve(&configured.state)?,
            cache: configured.cache.clone(),
        };
        files::check_parents(&paths.root)?;
        files::check_parents(&paths.state)?;
        files::check_private(&paths.root).map_err(|error| vanished(error, configured))?;
        files::check_private_if_present(&paths.state)?;
        let state = files::open_private_dir(&paths.state).map(|folder| State {
            path: paths.state.clone(),
            folder,
        });
        paths.root = current_root(&paths.root, configured)?;
        refuse_older(&paths.root, &configured.root)?;
        check_root(&paths, &paths.root, Root::Check)?;
        step(&mut options.hook, Step::Checked)?;
        Ok(Checked {
            configured: configured.clone(),
            paths,
            options,
            state,
        })
    }

    /// Unless a writer that found the store held asked for a rerun: then the store comes back,
    /// still locked, with the request taken.
    pub fn close(mut self) -> Result<Closed, StoreError> {
        if self.due() && !self.poisoned {
            self.seal()?;
        }
        if self.writer.is_none() || self.poisoned {
            return Ok(Closed::Released);
        }
        let guard = Guard::take(&self.layout)?;
        if guard.take_flag()? {
            return Ok(Closed::Again(Box::new(self)));
        }
        step(&mut self.options.hook, Step::Releasing)?;
        let mut hook = self.options.hook.take();
        drop(self);
        step(&mut hook, Step::Released)?;
        drop(guard);
        Ok(Closed::Released)
    }

    /// Whether the store holds an entry, from the length and the header of each segment file
    /// alone. Opens nothing for writing, takes no lock and makes nothing. `open.seg` is looked
    /// at first and the root listed after: a writer's seal renames into the root and only then
    /// cuts `open.seg`, so a reader that holds no lock cannot miss an entry between the two.
    pub fn holding(&mut self) -> Holding {
        holding_in(&self.layout, &mut self.options.hook)
    }

    /// The cache folder as this store validated it: what is rebuilt from the store lives there.
    pub fn cache(&self) -> &Path {
        &self.layout.cache
    }

    /// A writer's store always answers `Own`.
    pub fn reader_cache(&self) -> &Cache {
        &self.reader_cache
    }

    /// A reader's state folder as this open opened and checked it; a writer's store has none.
    pub fn state(&self) -> Option<&State> {
        self.state.as_ref()
    }

    /// No seal and no rerun request taken: it stays for the next writer that closes.
    pub fn release(self) {
        drop(self);
    }

    fn due(&self) -> bool {
        let Some(since) = self.since else {
            return false;
        };
        let age = SystemTime::now()
            .duration_since(since)
            .unwrap_or(Duration::ZERO);
        self.open_len() >= self.options.seal_at || age >= self.options.seal_after
    }

    fn writable(&self) -> Result<(), StoreError> {
        if self.writer.is_none() {
            return Err(StoreError::ReadOnly);
        }
        if self.poisoned {
            return Err(StoreError::Poisoned);
        }
        Ok(())
    }

    fn open_len(&self) -> u64 {
        self.writer.as_ref().map_or(0, |writer| writer.len)
    }

    fn path_of(&self, segment: &str) -> PathBuf {
        if segment == catalog::OPEN {
            open_seg(&self.layout)
        } else {
            segment_file(&self.layout, segment)
        }
    }

    /// Writes each frame at the end of `open.seg` and syncs it, then commits them all to the
    /// catalog. The store stays poisoned until the commit, or until a rollback that left the
    /// file as it was.
    fn persist(&mut self, pending: &Pending) -> Result<(), StoreError> {
        let path = open_seg(&self.layout);
        let Some(base) = self.writer.as_ref().map(|writer| writer.len) else {
            return Err(StoreError::ReadOnly);
        };
        // Recorded before the frame, so a crash between the two never leaves frames timed by a
        // record from an earlier open.seg; a record beside an empty open.seg is ignored.
        let first = (base == frame::SEGMENT_HEADER as u64).then(SystemTime::now);
        if let Some(now) = first {
            write_since(&self.layout, now)?;
        }
        self.poisoned = true;
        let last = pending.pieces.len().saturating_sub(1);
        for (index, (_, offset, length)) in pending.pieces.iter().enumerate() {
            let Some(writer) = self.writer.as_mut() else {
                return Err(StoreError::ReadOnly);
            };
            let written = writer
                .file
                .write_all(&pending.bytes[*offset..*offset + *length])
                .and_then(|()| hook_io(&mut self.options.hook, Step::FrameWritten))
                .and_then(|()| writer.file.sync_all());
            if let Err(error) = written {
                let rolled_back = writer
                    .file
                    .set_len(writer.len)
                    .and_then(|()| writer.file.sync_all())
                    .and_then(|()| writer.file.metadata())
                    .is_ok_and(|meta| meta.len() == writer.len);
                if rolled_back && index == 0 {
                    self.poisoned = false;
                }
                return Err(files::io_err("write", &path, error));
            }
            writer.len += *length as u64;
            if index < last {
                step(&mut self.options.hook, Step::MetaSynced)?;
            }
        }
        let end = self.open_len();
        step(&mut self.options.hook, Step::Appended)?;
        let mut batch = self.catalog.batch()?;
        for (piece, offset, length) in &pending.pieces {
            let place = Place {
                segment: catalog::OPEN,
                path: &path,
                offset: base + *offset as u64,
                length: *length as u64,
            };
            match piece {
                Piece::Meta(meta) => batch.meta(meta, &place)?,
                Piece::Body(header) => batch.body(header, &place)?,
            }
        }
        if let Some((id, stamp)) = &pending.stamp {
            batch.stamp(*id, stamp.as_ref())?;
        }
        batch.set_segment(catalog::OPEN, end)?;
        batch.commit()?;
        self.poisoned = false;
        if first.is_some() {
            self.since = first;
        }
        Ok(())
    }

    /// During a run only the size seals; the age is weighed at `close`, once per run.
    fn seal_if_full(&mut self) -> Result<(), StoreError> {
        if self.open_len() >= self.options.seal_at {
            self.seal()?;
        }
        Ok(())
    }

    fn seal(&mut self) -> Result<(), StoreError> {
        self.poisoned = true;
        self.seal_steps()?;
        self.poisoned = false;
        Ok(())
    }

    fn seal_steps(&mut self) -> Result<(), StoreError> {
        let layout = self.layout.clone();
        let sealed = list_sealed(&layout.root)?;
        let floor = sealed.last().and_then(|(name, _)| Id::parse(name));
        let id = Id::mint_after(floor).map_err(|error| StoreError::Id(Fault::new(error)))?;
        let name = id.to_string();
        let open_path = open_seg(&layout);
        let length = self.open_len();

        let marker = marker_file(&layout);
        files::write_synced(&marker, format!("{name}\n").as_bytes(), Create::Replace)?;
        files::sync_dir(&layout.state)?;
        step(&mut self.options.hook, Step::SealMarked)?;

        let mut bytes = files::read_file(&open_path)?;
        bytes.truncate(usize::try_from(length).unwrap_or(usize::MAX));
        let partial = partial_file(&layout, &name);
        files::write_synced(&partial, &bytes, Create::New)?;
        step(&mut self.options.hook, Step::SealCopied)?;

        let sealed_path = segment_file(&layout, &name);
        fs::rename(&partial, &sealed_path)
            .map_err(|error| files::io_err("rename", &partial, error))?;
        step(&mut self.options.hook, Step::SealRenamed)?;

        files::sync_dir(&layout.root)?;
        step(&mut self.options.hook, Step::SealSynced)?;

        let mut batch = self.catalog.batch()?;
        batch.seal(&name, length, frame::SEGMENT_HEADER as u64)?;
        batch.commit()?;
        step(&mut self.options.hook, Step::SealCataloged)?;

        cut(&open_path, frame::SEGMENT_HEADER as u64)?;
        if let Some(writer) = self.writer.as_mut() {
            writer.len = frame::SEGMENT_HEADER as u64;
        }
        self.since = None;
        files::remove_if_present(&since_file(&layout))?;
        step(&mut self.options.hook, Step::SealCut)?;

        files::remove_if_present(&marker)?;
        files::sync_dir(&layout.state)
    }

    fn pack(&mut self, plain: &[u8]) -> Result<Vec<u8>, StoreError> {
        let compressor = self.compressor.as_mut().ok_or(StoreError::ReadOnly)?;
        compressor
            .compress(plain)
            .map_err(|error| files::io_err("compress", &open_seg(&self.layout), error))
    }
}

fn covered(catalog: &Catalog, found: u64, wanted: u64) -> Result<(), StoreError> {
    if found == wanted {
        Ok(())
    } else {
        Err(StoreError::Catalog {
            path: catalog.path().to_path_buf(),
            error: "its frames do not cover the records".into(),
        })
    }
}

fn new_compressor(
    near: &Path,
    level: Compression,
) -> Result<zstd::bulk::Compressor<'static>, StoreError> {
    zstd::bulk::Compressor::new(level.level())
        .map_err(|error| files::io_err("compress", near, error))
}

impl Pending {
    fn new() -> Pending {
        Pending {
            bytes: Vec::new(),
            pieces: Vec::new(),
            stamp: None,
        }
    }

    fn push(&mut self, piece: Piece, frame: &[u8]) {
        self.pieces.push((piece, self.bytes.len(), frame.len()));
        self.bytes.extend_from_slice(frame);
    }
}

impl Entries for Store {
    fn capture(&mut self, input: &Capture<'_>) -> Result<Captured, CaptureError> {
        self.writable()?;
        capture::validate(input.bytes, input.ends)
            .map_err(|bad| CaptureError::Records(bad.to_string()))?;
        let head = self.catalog.head_by_capture(input.label)?;
        let id = match &head {
            Some(head) => head.id,
            None => match input.id {
                Some(id) => {
                    if let Some(by) = self.catalog.holder_of_id(id)? {
                        return Err(CaptureError::IdHeld { id, by });
                    }
                    id
                }
                None => {
                    let id = Id::mint().map_err(|error| StoreError::Id(Fault::new(error)))?;
                    if self.catalog.entry_exists(id)? {
                        return Err(StoreError::IdTaken(id).into());
                    }
                    id
                }
            },
        };
        let decision = capture::decide(head.as_ref(), input.bytes, input.ends);
        let (generation, first, from, prior_end, with_meta) = match decision.action {
            Action::Unchanged => {
                if head.as_ref().and_then(|head| head.stamp) != input.stamp {
                    self.catalog.set_stamp(id, input.stamp.as_ref())?;
                }
                return Ok(Captured::Unchanged(id));
            }
            Action::New { with_meta } => (1, 1, 0, 0, with_meta),
            Action::NewGeneration => {
                let next = head
                    .as_ref()
                    .and_then(|head| head.generation.0.checked_add(1))
                    .ok_or(StoreError::TooManyGenerations(id))?;
                (next, 1, 0, 0, false)
            }
            Action::Appended { from, prior_end } => {
                let head = head
                    .as_ref()
                    .ok_or_else(|| StoreError::Missing(format!("no entry {id}")))?;
                (head.generation.0, head.records + 1, from, prior_end, false)
            }
        };
        let records = &input.ends[from..];
        let count = records.len() as u64;
        let mut pending = Pending::new();
        if with_meta {
            let meta = Meta {
                id,
                kind: input.kind.to_string(),
                labels: StoredLabels {
                    capture: Some(input.label.clone()),
                    id: input.id_label,
                    tags: input.tags.clone(),
                },
                captured: meta::time_of(meta::millis(SystemTime::now())),
            };
            let plain = meta::encode(&meta).ok_or(CaptureError::TooLarge)?;
            let payload = self.pack(&plain)?;
            let frame =
                frame::encode(&frame::Header::meta(id), &payload).ok_or(CaptureError::TooLarge)?;
            pending.push(Piece::Meta(meta), &frame);
        }
        let mut start = prior_end;
        let filtered: Vec<_> = records
            .iter()
            .map(|&end| {
                let record = opaque::filter(&input.bytes[start..end]);
                start = end;
                record
            })
            .collect();
        let plain = frame::pack_records(&filtered);
        let payload = self.pack(&plain)?;
        let header = frame::Header::body(
            id,
            generation,
            first,
            count,
            decision.mark.end,
            decision.mark.hash,
        );
        let frame = frame::encode(&header, &payload).ok_or(CaptureError::TooLarge)?;
        pending.push(Piece::Body(header), &frame);
        pending.stamp = Some((id, input.stamp));
        self.persist(&pending)?;
        self.seal_if_full()?;
        let kept = Kept {
            id,
            generation: Generation(generation),
            records: RecordRange { first, count },
            raw_bytes: (input.bytes.len() - prior_end) as u64,
            stored_bytes: pending.bytes.len() as u64,
        };
        Ok(match decision.action {
            Action::New { .. } => Captured::New(kept),
            Action::NewGeneration => Captured::NewGeneration(kept),
            _ => Captured::Appended(kept),
        })
    }

    fn set_meta(&mut self, id: Id, meta: &Meta) -> Result<u64, StoreError> {
        self.writable()?;
        if meta.id != id {
            return Err(StoreError::MetaMismatch {
                meta: meta.id,
                given: id,
            });
        }
        if !self.catalog.entry_exists(id)? {
            return Err(StoreError::Missing(format!("no entry {id}")));
        }
        if let Some(label) = &meta.labels.capture
            && let Some(other) = self.catalog.holder_of_capture(label)?
            && other != id
        {
            return Err(StoreError::CaptureHeld {
                label: label.clone(),
                by: other,
            });
        }
        let meta = Meta {
            captured: meta::time_of(meta::millis(meta.captured)),
            ..meta.clone()
        };
        let plain = meta::encode(&meta).ok_or(StoreError::MetaTooLarge)?;
        let payload = self.pack(&plain)?;
        let frame =
            frame::encode(&frame::Header::meta(id), &payload).ok_or(StoreError::MetaTooLarge)?;
        let grew = u64::try_from(frame.len()).unwrap_or(u64::MAX);
        let mut pending = Pending::new();
        pending.push(Piece::Meta(meta), &frame);
        self.persist(&pending)?;
        self.seal_if_full()?;
        Ok(grew)
    }

    fn read(
        &self,
        id: Id,
        generation: Generation,
        records: RecordRange,
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        if !self.catalog.entry_exists(id)? {
            return Err(StoreError::Missing(format!("no entry {id}")));
        }
        let Some(total) = self.catalog.generation_records(id, generation.0)? else {
            return Err(StoreError::Missing(format!(
                "entry {id} has no generation {}",
                generation.0
            )));
        };
        if records.count == 0 {
            return Ok(Vec::new());
        }
        let last = records.first.checked_add(records.count - 1);
        let last = match last {
            Some(last) if records.first >= 1 && last <= total => last,
            _ => {
                return Err(StoreError::Missing(format!(
                    "entry {id} generation {} has {total} records, not {}-{}",
                    generation.0,
                    records.first,
                    records.first.saturating_add(records.count - 1)
                )));
            }
        };
        let mut out = Vec::new();
        for row in self.catalog.rows(id, generation.0, records.first, last)? {
            if row.segment != catalog::OPEN && Id::parse(&row.segment).is_none() {
                return Err(StoreError::Catalog {
                    path: self.catalog.path().to_path_buf(),
                    error: format!("a frame row names the segment {:?}", row.segment),
                });
            }
            let path = self.path_of(&row.segment);
            let file = File::open(&path).map_err(|error| files::io_err("read", &path, error))?;
            let file_length = file
                .metadata()
                .map_err(|error| files::io_err("read", &path, error))?
                .len();
            if row.offset < frame::SEGMENT_HEADER as u64 {
                return Err(damaged(
                    &path,
                    row.offset,
                    "the frame starts inside the segment header",
                ));
            }
            if row
                .offset
                .checked_add(row.length)
                .is_none_or(|end| end > file_length)
            {
                return Err(damaged(
                    &path,
                    row.offset,
                    "the frame is past the end of the file",
                ));
            }
            let mut length = [0u8; 4];
            let past_end = |error: io::Error| {
                if error.kind() == io::ErrorKind::UnexpectedEof {
                    damaged(&path, row.offset, "the frame is past the end of the file")
                } else {
                    files::io_err("read", &path, error)
                }
            };
            file.read_exact_at(&mut length, row.offset)
                .map_err(past_end)?;
            if 4 + u64::from(u32::from_le_bytes(length)) != row.length {
                return Err(damaged(
                    &path,
                    row.offset,
                    "the frame's length does not match the catalog",
                ));
            }
            let mut raw = vec![0u8; usize::try_from(row.length).unwrap_or(0)];
            file.read_exact_at(&mut raw, row.offset).map_err(past_end)?;
            let frame =
                frame::parse(&raw, 0).map_err(|fault| damaged(&path, row.offset, fault.what()))?;
            let header = frame.header;
            if header.kind != frame::Kind::Body
                || header.entry != id
                || header.generation != generation.0
                || header.first != row.first
                || header.count != row.count
            {
                return Err(damaged(
                    &path,
                    row.offset,
                    "the frame does not match the catalog",
                ));
            }
            let plain =
                frame::unpack(frame.payload).map_err(|what| damaged(&path, row.offset, what))?;
            let split = frame::split_records(&plain, header.count)
                .map_err(|what| damaged(&path, row.offset, what))?;
            for (index, record) in split.into_iter().enumerate() {
                let number = header.first + index as u64;
                if number >= records.first && number <= last {
                    out.push(record.to_vec());
                }
            }
        }
        covered(&self.catalog, out.len() as u64, records.count)?;
        Ok(out)
    }

    fn meta(&self, id: Id) -> Result<Option<Meta>, StoreError> {
        self.catalog.meta(id)
    }

    fn changes(&self, since: &Cursor) -> Result<(Vec<Change>, Cursor), StoreError> {
        let id = self.catalog.id();
        let from = if since.catalog() == id {
            since.seq()
        } else {
            0
        };
        let (changes, last) = self.catalog.changes_since(from)?;
        Ok((changes, Cursor::at(id, last)))
    }

    fn by_capture(&self, label: &CaptureLabel) -> Result<Option<Head>, StoreError> {
        self.catalog.head_by_capture(label)
    }

    fn extent(
        &self,
        id: Id,
        generation: Option<Generation>,
    ) -> Result<Option<(Generation, u64)>, StoreError> {
        if !self.catalog.entry_exists(id)? {
            return Ok(None);
        }
        match generation {
            None => {
                let head = self.catalog.head_of(id)?;
                Ok(Some((head.generation, head.records)))
            }
            Some(generation) => Ok(self
                .catalog
                .generation_records(id, generation.0)?
                .map(|records| (generation, records))),
        }
    }

    fn captures_with(&self, part: &str) -> Result<Vec<(Id, CaptureLabel)>, StoreError> {
        self.catalog.captures_with(part)
    }

    fn by_shorts(&self, shorts: &[Short]) -> Result<Vec<Id>, StoreError> {
        self.catalog.ids_ending(shorts)
    }
}

impl Labels for Store {
    fn with_words(&self, words: &[String]) -> Result<Vec<Id>, StoreError> {
        self.catalog.with_words(words)
    }

    fn belonging_to(&self, entries: &[Id]) -> Result<Vec<Id>, StoreError> {
        self.catalog.belonging_to(entries)
    }

    fn tagged(&self, tag: &Tag) -> Result<Vec<Id>, StoreError> {
        self.catalog.tagged(tag)
    }

    fn tags(&self) -> Result<Vec<Tagged>, StoreError> {
        self.catalog.tags()
    }
}

impl Sealed for Store {
    fn sealed_at(&self, id: Id) -> Result<Option<SystemTime>, StoreError> {
        Ok(self
            .catalog
            .newest_segment(id)?
            .filter(|name| name != catalog::OPEN)
            .map(|name| Id::parse(&name).map_or(UNIX_EPOCH, Id::minted)))
    }
}

impl Relabel for Store {
    fn relabel(&self, filed: &[Filed]) -> Result<(), StoreError> {
        self.writable()?;
        self.catalog.relabel(filed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(bytes: &[u8], length: u64) -> Look {
        Look::Seen {
            length,
            head: bytes[..bytes.len().min(12)].to_vec(),
        }
    }

    #[test]
    fn a_store_holds_nothing_only_when_every_file_is_one_header_and_no_place_is_unread() {
        let header = frame::header_of(frame::FORMAT);
        let old = frame::header_of(frame::OLDEST);
        assert_eq!(judge(&[]), Holding::Nothing);
        assert_eq!(judge(&[Look::Missing, Look::Missing]), Holding::Nothing);
        assert_eq!(judge(&[seen(&header, 12)]), Holding::Nothing);
        assert_eq!(
            judge(&[seen(&header, 12), seen(&old, 12)]),
            Holding::Nothing
        );
        assert_eq!(judge(&[seen(&header, 13)]), Holding::Entry);
        assert_eq!(judge(&[seen(&old, 90)]), Holding::Entry);
        assert_eq!(judge(&[seen(&header[..5], 5)]), Holding::Unknown);
        assert_eq!(judge(&[seen(b"", 0)]), Holding::Unknown);
        assert_eq!(judge(&[seen(b"NOTASEGMENT!", 40)]), Holding::Unknown);
        assert_eq!(judge(&[seen(&frame::header_of(9), 40)]), Holding::Unknown);
        assert_eq!(judge(&[Look::Unreadable, Look::Missing]), Holding::Unknown);
        assert_eq!(
            judge(&[Look::Unreadable, seen(&header, 13)]),
            Holding::Entry,
            "a file with a byte past its header decides"
        );
    }

    #[test]
    fn records_the_frames_do_not_cover_name_the_catalog_in_use() {
        let in_memory = Catalog::in_memory().expect("catalog");
        assert_eq!(covered(&in_memory, 2, 2).ok(), Some(()));
        assert_eq!(
            covered(&in_memory, 1, 2).err().map(|e| e.to_string()),
            Some("cannot use the catalog :memory:: its frames do not cover the records".into())
        );
    }

    #[test]
    fn the_compressor_packs_at_the_level_it_is_given() {
        let mut text = Vec::new();
        let mut seed = 12345u32;
        for _ in 0..40_000 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            text.extend_from_slice(format!("word{} ", (seed >> 16) % 900).as_bytes());
        }
        let level = Options::default().compression;
        let mut compressor = new_compressor(Path::new("/s"), level).expect("compressor");
        let packed = compressor.compress(&text).expect("compress");
        assert_eq!(
            packed,
            zstd::bulk::compress(&text, level.level()).expect("default")
        );
        assert_ne!(packed, zstd::bulk::compress(&text, 3).expect("level 3"));
        let three = Compression::try_from(3).expect("in range");
        let mut fast = new_compressor(Path::new("/s"), three).expect("compressor");
        assert_eq!(
            fast.compress(&text).expect("compress"),
            zstd::bulk::compress(&text, 3).expect("level 3")
        );
    }
}
