use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bilbo_entries::files::{Files, Memory, Node};
use bilbo_entries::forget::{Request as Forget, forget};
use bilbo_entries::kind::{Claim, Claims, Field, Fields, Kind, Proposal, Refusal};
use bilbo_entries::read::refs::Target;
use bilbo_store::entries::{
    Capture, CaptureError, Captured, Change, Cursor, Entries, Generation, Head, Kept, Mark, Meta,
    RecordRange, Stamp, StoreError,
};
use bilbo_store::id::{Id, Short};
use bilbo_store::labels::{CaptureLabel, Labels, StoredLabels, Tag, Tagged, Tags};

pub fn forgetting(entries: &mut FakeEntries, held: Id) {
    let asked = Forget {
        targets: vec![Target::Entry(held)],
        listed: 5,
    };
    forget(&asked, &|_| Vec::new(), entries).expect("forgotten");
}

pub struct FakeKind {
    pub refused: Vec<(PathBuf, String)>,
    pub overrun: bool,
    pub promises: bool,
    pub keeps: bool,
    pub fielded: bool,
}

/// A document's first line `name=value` is its one field; a first `?` cannot be told.
fn first_line(bytes: &[u8]) -> Fields {
    let text = String::from_utf8_lossy(bytes).into_owned();
    if text.starts_with('?') {
        return Fields::Untold {
            reason: "the fake kind cannot tell it".into(),
            text,
        };
    }
    let first = text.split(['|', '\n']).next().unwrap_or_default();
    Fields::Told(
        first
            .split_once('=')
            .map(|(name, value)| Field {
                name: name.into(),
                values: vec![value.into()],
            })
            .into_iter()
            .collect(),
    )
}

impl FakeKind {
    pub fn new() -> FakeKind {
        FakeKind {
            refused: Vec::new(),
            overrun: false,
            promises: false,
            keeps: false,
            fielded: false,
        }
    }

    pub fn fielded() -> FakeKind {
        FakeKind {
            fielded: true,
            ..FakeKind::new()
        }
    }

    pub fn keeping() -> FakeKind {
        FakeKind {
            keeps: true,
            ..FakeKind::new()
        }
    }

    pub fn promising() -> FakeKind {
        FakeKind {
            promises: true,
            ..FakeKind::new()
        }
    }

    pub fn overrunning() -> FakeKind {
        FakeKind {
            overrun: true,
            ..FakeKind::new()
        }
    }

    fn walk(files: &dyn Files, path: &Path, claims: &mut Claims) {
        match files.node(path) {
            Ok(Node::File) => FakeKind::claim(path, claims),
            Ok(Node::Folder) => {
                for name in files.list(path).unwrap_or_default() {
                    FakeKind::walk(files, &path.join(name), claims);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if matches!(files.node(&sibling(path)), Ok(Node::File)) {
                    FakeKind::claim(path, claims);
                }
            }
            _ => {}
        }
    }

    fn claim(path: &Path, claims: &mut Claims) {
        let Some(label) = label(path) else {
            return;
        };
        if claims.entries.iter().all(|claim| claim.label() != label) {
            let claim = Claim::file(label.clone()).or(packed(&label));
            let parent = label
                .to_str()
                .and_then(|path| path.strip_suffix(".sub.fake"))
                .map(|stem| PathBuf::from(format!("{stem}.fake")));
            claims.entries.push(match parent {
                Some(parent) => claim.belonging_to(parent),
                None => claim,
            });
        }
    }
}

fn label(path: &Path) -> Option<PathBuf> {
    let extension = path.extension()?;
    if extension == "fake" {
        return Some(path.to_path_buf());
    }
    let unpacked = path.with_extension("");
    (extension == "z" && unpacked.extension().is_some_and(|e| e == "fake")).then_some(unpacked)
}

fn packed(label: &Path) -> PathBuf {
    let mut name = label.as_os_str().to_owned();
    name.push(".z");
    PathBuf::from(name)
}

fn sibling(path: &Path) -> PathBuf {
    match label(path) {
        Some(label) if label != path => label,
        _ => packed(path),
    }
}

impl Kind for FakeKind {
    fn name(&self) -> &'static str {
        "fake"
    }

    fn claims(&self, files: &dyn Files, target: &Path) -> Claims {
        let mut claims = Claims::default();
        FakeKind::walk(files, target, &mut claims);
        claims.refused.clone_from(&self.refused);
        claims
    }

    fn unpack(&self, file: &Path, bytes: Vec<u8>) -> Result<Vec<u8>, Refusal> {
        if file.extension().is_some_and(|e| e == "z") {
            return match bytes.split_first() {
                Some((b'z', rest)) => Ok(rest.to_vec()),
                _ => Err(Refusal("the fake kind cannot unpack it".into())),
            };
        }
        Ok(bytes)
    }

    fn split(&self, bytes: &[u8]) -> Result<Vec<usize>, Refusal> {
        if bytes.starts_with(b"!") {
            return Err(Refusal("the fake kind refuses it".into()));
        }
        if self.overrun {
            return Ok(vec![bytes.len() + 1]);
        }
        Ok(bytes
            .iter()
            .enumerate()
            .filter(|(_, byte)| **byte == b'|')
            .map(|(at, _)| at + 1)
            .collect())
    }

    fn withdraws_gone(&self) -> bool {
        self.promises
    }

    fn keeps_identity(&self) -> bool {
        self.keeps
    }

    fn fields(&self) -> Option<fn(&[u8]) -> Fields> {
        self.fielded.then_some(first_line as fn(&[u8]) -> Fields)
    }

    fn propose(&self, claim: &Claim, bytes: &[u8], kept: &dyn Fn(&Path) -> Option<Id>) -> Proposal {
        let text = String::from_utf8_lossy(bytes);
        let id = text
            .split_once("id=")
            .and_then(|(_, rest)| rest.get(..26))
            .and_then(Id::parse);
        let id_label = claim.belongs_to().and_then(kept);
        Proposal { id, id_label }
    }
}

pub struct Counting {
    pub files: Memory,
    pub nodes: RefCell<Vec<PathBuf>>,
    pub stamps: RefCell<Vec<PathBuf>>,
    pub read_paths: RefCell<Vec<PathBuf>>,
}

impl Counting {
    pub fn new(files: Memory) -> Counting {
        Counting {
            files,
            nodes: RefCell::default(),
            stamps: RefCell::default(),
            read_paths: RefCell::default(),
        }
    }

    pub fn count(calls: &RefCell<Vec<PathBuf>>, path: &str) -> usize {
        calls.borrow().iter().filter(|seen| *seen == path).count()
    }
}

impl Files for Counting {
    fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        self.files.canonical(path)
    }

    fn node(&self, path: &Path) -> io::Result<Node> {
        self.nodes.borrow_mut().push(path.to_path_buf());
        self.files.node(path)
    }

    fn list(&self, folder: &Path) -> io::Result<Vec<OsString>> {
        self.files.list(folder)
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.read_paths.borrow_mut().push(path.to_path_buf());
        self.files.read(path)
    }

    fn stamp(&self, path: &Path) -> io::Result<Stamp> {
        self.stamps.borrow_mut().push(path.to_path_buf());
        self.files.stamp(path)
    }

    fn now(&self) -> SystemTime {
        self.files.now()
    }
}

/// What `FakeEntries` answers for a label.
#[derive(Clone)]
pub enum Script {
    New,
    Appended,
    NewGeneration,
    Unchanged,
    IdHeld(Option<CaptureLabel>),
    Records(String),
    TooLarge,
    Failure,
    Answered(Captured),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub label: String,
    pub kind: String,
    pub id: Option<Id>,
    pub id_label: Option<Id>,
    pub stamp: Option<Stamp>,
    pub bytes: Vec<u8>,
    pub ends: Vec<usize>,
    pub head: Option<Head>,
    pub lookups_before: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write {
    Meta(Id, Option<CaptureLabel>),
    Capture(String),
}

#[derive(Default)]
pub struct FakeEntries {
    pub script: HashMap<String, Script>,
    pub seen: Vec<Seen>,
    pub heads: HashMap<String, Head>,
    pub metas: HashMap<Id, Meta>,
    pub adopted: Vec<(Id, Option<Id>)>,
    pub labelled: Vec<(Id, Option<CaptureLabel>)>,
    pub looked: RefCell<Vec<String>>,
    pub asked: RefCell<Vec<String>>,
    pub writes: Vec<Write>,
    pub fail_write: Option<usize>,
    pub fail_meta: Option<usize>,
    pub meta_calls: std::cell::Cell<usize>,
    pub belonging: bool,
    pub fail_captures_with: bool,
    pub fail_belonging: bool,
    pub fail_capture_of: Option<String>,
    pub lookup_fails: bool,
    pub resolving: bool,
    pub reading: bool,
    pub kept: HashMap<(Id, Generation), Vec<Vec<u8>>>,
}

impl FakeEntries {
    pub fn new() -> FakeEntries {
        FakeEntries::default()
    }

    #[must_use]
    pub fn on(mut self, label: &str, script: Script) -> FakeEntries {
        self.script.insert(label.to_string(), script);
        self
    }

    #[must_use]
    pub fn belonging(mut self) -> FakeEntries {
        self.belonging = true;
        self
    }

    #[must_use]
    pub fn resolving(mut self) -> FakeEntries {
        self.resolving = true;
        self
    }

    #[must_use]
    pub fn reading(mut self) -> FakeEntries {
        self.reading = true;
        self
    }

    #[must_use]
    pub fn holding(
        mut self,
        label: &CaptureLabel,
        id: Id,
        kind: &str,
        generation: u32,
        records: &[&[u8]],
        tags: Tags,
    ) -> FakeEntries {
        self = self.held(id, kind, tags);
        if let Some(meta) = self.metas.get_mut(&id) {
            meta.labels.capture = Some(label.clone());
        }
        self.heads.insert(
            label.to_string(),
            Head {
                id,
                generation: Generation(generation),
                records: records.len() as u64,
                mark: Mark { end: 0, hash: 0 },
                stamp: None,
            },
        );
        self.kept.insert(
            (id, Generation(generation)),
            records.iter().map(|record| record.to_vec()).collect(),
        );
        self
    }

    pub fn state(&self) -> String {
        let mut lines: Vec<String> = self
            .heads
            .iter()
            .map(|(label, head)| format!("head {label} {head:?}"))
            .chain(self.metas.values().map(|meta| format!("meta {meta:?}")))
            .chain(
                self.kept
                    .iter()
                    .map(|(key, records)| format!("kept {key:?} {records:?}")),
            )
            .collect();
        lines.sort();
        lines.join("\n")
    }

    #[must_use]
    pub fn kept_under(self, label: Option<&str>, id: Id, kind: &str, tags: Tags) -> FakeEntries {
        let mut entries = self.held(id, kind, tags);
        if let Some(label) = label.and_then(|label| CaptureLabel::new(label.to_string())) {
            entries.heads.insert(
                label.to_string(),
                Head {
                    id,
                    generation: Generation(1),
                    records: 1,
                    mark: Mark { end: 0, hash: 0 },
                    stamp: None,
                },
            );
            if let Some(meta) = entries.metas.get_mut(&id) {
                meta.labels.capture = Some(label);
            }
        }
        entries
    }

    #[must_use]
    pub fn held(mut self, id: Id, kind: &str, tags: Tags) -> FakeEntries {
        self.metas.insert(
            id,
            Meta {
                id,
                kind: kind.to_string(),
                labels: StoredLabels {
                    capture: None,
                    id: None,
                    tags,
                },
                captured: std::time::SystemTime::UNIX_EPOCH,
            },
        );
        self
    }
}

pub const ADOPTED: u64 = 64;

pub fn id(n: u8) -> Id {
    Id::from_bytes([n; 16])
}

/// The ids `FakeEntries` hands to an entry it creates: `id(n)` for the n-th capture.
impl Entries for FakeEntries {
    fn capture(&mut self, input: &Capture<'_>) -> Result<Captured, CaptureError> {
        if self.fail_write == Some(self.writes.len() + 1) {
            self.fail_write = None;
            return Err(CaptureError::Store(StoreError::Stopped("capture".into())));
        }
        self.writes.push(Write::Capture(input.label.to_string()));
        self.seen.push(Seen {
            label: input.label.to_string(),
            kind: input.kind.to_string(),
            id: input.id,
            id_label: input.id_label,
            stamp: input.stamp,
            bytes: input.bytes.to_vec(),
            ends: input.ends.to_vec(),
            head: self.heads.get(input.label.as_str()).copied(),
            lookups_before: self.looked.borrow().len(),
        });
        let n = u8::try_from(self.seen.len()).unwrap_or(u8::MAX);
        let held = self.heads.get(input.label.as_str()).map(|head| head.id);
        let current = self.heads.get(input.label.as_str()).copied();
        let held_records: Vec<Vec<u8>> = current
            .and_then(|head| self.kept.get(&(head.id, head.generation)))
            .cloned()
            .unwrap_or_default();
        let held_bytes = held_records.concat();
        let decided = current
            .filter(|head| self.reading && head.generation.0 > 0)
            .map(|head| {
                let boundary = held_bytes.is_empty()
                    || input.ends.iter().position(|&end| end == held_bytes.len())
                        == Some(held_records.len() - 1);
                if input.bytes.starts_with(&held_bytes)
                    && boundary
                    && held_records.len() as u64 == head.records
                {
                    if held_bytes.len() == input.bytes.len() {
                        Script::Unchanged
                    } else {
                        Script::Appended
                    }
                } else {
                    Script::NewGeneration
                }
            });
        let script = self
            .script
            .get(input.label.as_str())
            .cloned()
            .or_else(|| decided.clone())
            .unwrap_or(match current {
                Some(head) if input.ends.is_empty() && head.generation.0 > 0 => {
                    if head.records == 0 {
                        Script::Unchanged
                    } else {
                        Script::NewGeneration
                    }
                }
                _ => Script::New,
            });
        if let Some(decided) = &decided
            && matches!(
                script,
                Script::Appended | Script::NewGeneration | Script::Unchanged
            )
        {
            assert_eq!(
                std::mem::discriminant(&script),
                std::mem::discriminant(decided),
                "the store decides by the records held: appended where they open the bytes and one end stands where they end, a new generation otherwise"
            );
        }
        let generation = match (&script, self.heads.get(input.label.as_str())) {
            (Script::NewGeneration, Some(head)) => Generation(
                head.generation
                    .0
                    .checked_add(1)
                    .ok_or(CaptureError::Store(StoreError::TooManyGenerations(head.id)))?,
            ),
            (Script::Appended, Some(head)) if self.reading => head.generation,
            _ => Generation(1),
        };
        let after = if self.reading && matches!(script, Script::Appended) {
            held_records.len()
        } else {
            0
        };
        let added = input.bytes.len() - if after > 0 { held_bytes.len() } else { 0 };
        let kept = Kept {
            id: held.or(input.id).unwrap_or_else(|| id(n)),
            generation,
            records: RecordRange {
                first: after as u64 + 1,
                count: (input.ends.len() - after) as u64,
            },
            raw_bytes: added as u64,
            stored_bytes: added as u64 + 100,
        };
        if matches!(
            script,
            Script::New | Script::Appended | Script::NewGeneration | Script::Unchanged
        ) {
            self.metas.entry(kept.id).or_insert_with(|| Meta {
                id: kept.id,
                kind: input.kind.to_string(),
                labels: StoredLabels {
                    capture: Some(input.label.clone()),
                    id: input.id_label,
                    tags: input.tags.clone(),
                },
                captured: std::time::SystemTime::UNIX_EPOCH,
            });
            let head = match (&script, current) {
                (Script::Unchanged, Some(head)) => Head {
                    stamp: input.stamp,
                    ..head
                },
                _ => Head {
                    id: kept.id,
                    generation: kept.generation,
                    records: kept.records.count + after as u64,
                    mark: if input.ends.is_empty() {
                        Mark::of(b"")
                    } else {
                        Mark { end: 0, hash: 0 }
                    },
                    stamp: input.stamp,
                },
            };
            self.heads.insert(input.label.to_string(), head);
            if self.reading && !matches!(script, Script::Unchanged) {
                let mut start = if after > 0 { held_bytes.len() } else { 0 };
                let records = self.kept.entry((kept.id, kept.generation)).or_default();
                for end in &input.ends[after..] {
                    records.push(input.bytes[start..*end].to_vec());
                    start = *end;
                }
            }
        }
        match script {
            Script::New => Ok(Captured::New(kept)),
            Script::Appended => Ok(Captured::Appended(kept)),
            Script::NewGeneration => Ok(Captured::NewGeneration(kept)),
            Script::Unchanged => Ok(Captured::Unchanged(kept.id)),
            Script::IdHeld(by) => Err(CaptureError::IdHeld { id: kept.id, by }),
            Script::Records(what) => Err(CaptureError::Records(what)),
            Script::TooLarge => Err(CaptureError::TooLarge),
            Script::Failure => Err(CaptureError::Store(StoreError::Stopped("Appended".into()))),
            Script::Answered(answer) => Ok(answer),
        }
    }

    fn set_meta(&mut self, id: Id, meta: &Meta) -> Result<u64, StoreError> {
        if self.fail_write == Some(self.writes.len() + 1) {
            self.fail_write = None;
            return Err(StoreError::Stopped("set_meta".into()));
        }
        self.writes
            .push(Write::Meta(id, meta.labels.capture.clone()));
        self.adopted.push((id, meta.labels.id));
        self.labelled.push((id, meta.labels.capture.clone()));
        let moved = self
            .metas
            .get(&id)
            .and_then(|held| held.labels.capture.clone())
            .filter(|old| Some(old) != meta.labels.capture.as_ref());
        if let (Some(old), Some(new)) = (moved, &meta.labels.capture)
            && let Some(mut head) = self.heads.remove(old.as_str())
        {
            head.stamp = None;
            self.heads.insert(new.to_string(), head);
        }
        self.metas.insert(id, meta.clone());
        Ok(ADOPTED)
    }

    fn read(
        &self,
        id: Id,
        generation: Generation,
        records: RecordRange,
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        assert!(self.reading, "remember must not call read");
        if !self.metas.contains_key(&id) {
            return Err(StoreError::Missing(format!("no entry {id}")));
        }
        let Some(held) = self.kept.get(&(id, generation)) else {
            return Err(StoreError::Missing(format!(
                "entry {id} has no generation {}",
                generation.0
            )));
        };
        if records.count == 0 {
            return Ok(Vec::new());
        }
        let total = held.len() as u64;
        match records.first.checked_add(records.count - 1) {
            Some(last) if records.first >= 1 && last <= total => {
                let first = usize::try_from(records.first - 1).unwrap_or(usize::MAX);
                let count = usize::try_from(records.count).unwrap_or(usize::MAX);
                Ok(held.iter().skip(first).take(count).cloned().collect())
            }
            _ => Err(StoreError::Missing(format!(
                "entry {id} generation {} has {total} records, not {}-{}",
                generation.0,
                records.first,
                records.first.saturating_add(records.count - 1)
            ))),
        }
    }

    fn meta(&self, id: Id) -> Result<Option<Meta>, StoreError> {
        self.meta_calls.set(self.meta_calls.get() + 1);
        if self.fail_meta == Some(self.meta_calls.get()) {
            return Err(StoreError::Stopped("meta".into()));
        }
        Ok(self.metas.get(&id).cloned())
    }

    fn changes(&self, _since: &Cursor) -> Result<(Vec<Change>, Cursor), StoreError> {
        panic!("remember must not call changes")
    }

    fn by_capture(&self, label: &CaptureLabel) -> Result<Option<Head>, StoreError> {
        self.looked.borrow_mut().push(label.to_string());
        if self.fail_capture_of.as_deref() == Some(label.as_str()) {
            return Err(StoreError::Stopped("by_capture".into()));
        }
        if self.lookup_fails {
            return Err(StoreError::Stopped("by_capture".into()));
        }
        Ok(self.heads.get(label.as_str()).copied())
    }

    fn extent(
        &self,
        id: Id,
        generation: Option<Generation>,
    ) -> Result<Option<(Generation, u64)>, StoreError> {
        assert!(self.reading, "remember must not call extent");
        let newest = self
            .kept
            .keys()
            .filter(|(held, _)| *held == id)
            .map(|(_, generation)| *generation)
            .max();
        Ok(generation.or(newest).and_then(|generation| {
            self.kept
                .get(&(id, generation))
                .map(|records| (generation, records.len() as u64))
        }))
    }

    fn captures_with(&self, part: &str) -> Result<Vec<(Id, CaptureLabel)>, StoreError> {
        self.asked.borrow_mut().push(part.to_string());
        if self.fail_captures_with {
            return Err(StoreError::Stopped("captures_with".into()));
        }
        let mut found: Vec<(Id, CaptureLabel)> = self
            .metas
            .values()
            .filter_map(|meta| {
                let label = meta.labels.capture.clone()?;
                label
                    .as_str()
                    .to_ascii_lowercase()
                    .contains(&part.to_ascii_lowercase())
                    .then_some((meta.id, label))
            })
            .collect();
        found.sort_by_key(|(id, _)| *id);
        Ok(found)
    }

    fn by_shorts(&self, shorts: &[Short]) -> Result<Vec<Id>, StoreError> {
        assert!(self.resolving, "remember must not call by_shorts");
        let mut found: Vec<Id> = self
            .metas
            .keys()
            .copied()
            .filter(|id| shorts.iter().any(|short| short.ends(*id)))
            .collect();
        found.sort();
        Ok(found)
    }
}

impl Labels for FakeEntries {
    fn with_words(&self, _words: &[String]) -> Result<Vec<Id>, StoreError> {
        panic!("remember must not call with_words")
    }

    fn belonging_to(&self, entries: &[Id]) -> Result<Vec<Id>, StoreError> {
        assert!(self.belonging, "remember must not call belonging_to");
        if self.fail_belonging {
            return Err(StoreError::Stopped("belonging_to".into()));
        }
        let mut seen: Vec<Id> = entries.to_vec();
        let mut found = Vec::new();
        let mut next = 0;
        while next < seen.len() {
            let above = seen[next];
            next += 1;
            for meta in self.metas.values() {
                if meta.labels.id == Some(above) && !seen.contains(&meta.id) {
                    seen.push(meta.id);
                    found.push(meta.id);
                }
            }
        }
        found.sort_unstable();
        Ok(found)
    }

    fn tagged(&self, tag: &Tag) -> Result<Vec<Id>, StoreError> {
        let mut found: Vec<Id> = self
            .metas
            .values()
            .filter(|meta| {
                meta.labels
                    .tags
                    .carried()
                    .any(|(carried, _)| carried == tag)
            })
            .map(|meta| meta.id)
            .collect();
        found.sort_unstable();
        Ok(found)
    }

    fn tags(&self) -> Result<Vec<Tagged>, StoreError> {
        let mut counts: std::collections::BTreeMap<(Tag, String), u64> =
            std::collections::BTreeMap::new();
        for meta in self.metas.values() {
            for (tag, _) in meta.labels.tags.carried() {
                *counts.entry((tag.clone(), meta.kind.clone())).or_default() += 1;
            }
        }
        Ok(counts
            .into_iter()
            .map(|((tag, kind), entries)| Tagged { tag, kind, entries })
            .collect())
    }
}
