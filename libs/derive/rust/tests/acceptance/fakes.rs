use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use bilbo_derive::instruction::{self, Instruction, Origin};
use bilbo_derive::keys::{self, Section};
use bilbo_derive::lanes::{Landed, Lanes, Which};
use bilbo_derive::log::Log;
use bilbo_derive::plan::{self, Asked, Plan, Ports, Rules};
use bilbo_derive::record::{self, Run};
use bilbo_derive::run::{self, Clock, Context, One, Replayed, Report, Sinks};
use bilbo_derive::scope::{Named, Scope, Standing};
use bilbo_derive::spool::{self, Block, Spool};
use bilbo_derive::summary::{
    self,
    asked::{Asked as SummaryAsked, Line as SummaryLine},
};
use bilbo_derive::tags::{
    self,
    asked::{Answered, Asked as TagsAsked, Line as AskedLine},
};
use bilbo_derive::tries::{Extent, MOST, Tries};
use bilbo_derive::view::{Counter, Format, Paragraph};
use bilbo_entries::exclude::Unsent;
use bilbo_entries::forget::Forgotten;
use bilbo_entries::reader::{Passage, Reader};
use bilbo_entries::tokens::{Estimate, Tokens};
use bilbo_llm::model::{Cause, Lane, Limits, Model, Outcome, Prompt, Stop, Usage, What};
use bilbo_store::entries::{
    Capture, CaptureError, Captured, Change, Cursor, Entries, Generation, Head, Kept, Mark, Meta,
    RecordRange, StoreError,
};
use bilbo_store::id::{Id, Short};
use bilbo_store::labels::{CaptureLabel, StoredLabels, Tag, Tags};
use bilbo_store::sealed::Sealed;
use serde_json::{Value, json};

pub const EPOCH_AT: u64 = 1_700_000_000;
pub const NOW: u64 = 2_000_000_000;

pub fn id(n: u8) -> Id {
    let mut bytes = [0; 16];
    bytes[15] = n;
    Id::from_bytes(bytes)
}

fn minted(n: usize) -> Id {
    let mut bytes = [0; 16];
    bytes[0] = 0x10;
    bytes[15] = u8::try_from(n).unwrap_or(u8::MAX);
    Id::from_bytes(bytes)
}

pub fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

struct Item {
    id: Id,
    kind: String,
    capture: Option<CaptureLabel>,
    belongs: Option<Id>,
    generations: Vec<Vec<Vec<u8>>>,
    tags: Tags,
}

#[derive(Default)]
pub struct Shelf {
    items: Vec<Item>,
    sealed: Vec<(Id, SystemTime)>,
    pub reads: RefCell<Vec<Id>>,
    pub ranges: RefCell<Vec<(Id, u32, u64, u64)>>,
    pub lookups: RefCell<Vec<String>>,
    pub touched: Rc<Cell<usize>>,
    pub captures: Vec<(String, String, Option<Id>, Vec<u8>)>,
    pub refuse_capture: bool,
    pub fail_capture_after: Option<usize>,
    pub unreadable: Vec<Id>,
    pub set_metas: Vec<Id>,
    pub asked: RefCell<Vec<String>>,
}

impl Shelf {
    pub fn put(&mut self, id: Id, kind: &str, records: &[&str]) {
        self.items.push(Item {
            id,
            kind: kind.to_owned(),
            capture: CaptureLabel::new(format!("file:/n/{id}")),
            belongs: None,
            generations: vec![records.iter().map(|text| line(text)).collect()],
            tags: Tags::default(),
        });
    }

    pub fn put_summary(&mut self, id: Id, parent: Id, records: &[String]) {
        self.items.push(Item {
            id,
            kind: summary::KIND.to_owned(),
            capture: Some(summary::label(parent)),
            belongs: None,
            generations: vec![records.iter().map(|text| line(text)).collect()],
            tags: Tags::default(),
        });
    }

    pub fn summary_item(&self, parent: Id) -> Id {
        let label = summary::label(parent);
        self.items
            .iter()
            .find(|item| item.capture.as_ref() == Some(&label))
            .expect("a summary entry")
            .id
    }

    pub fn append_summary(&mut self, parent: Id, record: &str) {
        let id = self.summary_item(parent);
        self.item_mut(id)
            .generations
            .last_mut()
            .expect("a generation")
            .push(line(record));
    }

    pub fn remove(&mut self, id: Id) {
        self.items.retain(|item| item.id != id);
    }

    pub fn rewrite(&mut self, id: Id, at: usize, record: &str) {
        let newest = self
            .item_mut(id)
            .generations
            .last_mut()
            .expect("a generation");
        newest[at] = line(record);
    }

    pub fn belong(&mut self, id: Id, to: Id) {
        self.item_mut(id).belongs = Some(to);
    }

    pub fn grow(&mut self, id: Id, records: &[&str]) {
        let item = self.item_mut(id);
        let newest = item.generations.last_mut().expect("a generation");
        newest.extend(records.iter().map(|text| line(text)));
    }

    pub fn regenerate(&mut self, id: Id, records: &[&str]) {
        self.item_mut(id)
            .generations
            .push(records.iter().map(|text| line(text)).collect());
    }

    pub fn put_notes(&mut self, id: Id, parent: Id, records: Vec<Vec<u8>>) {
        self.items.push(Item {
            id,
            kind: "paragraphs".to_owned(),
            capture: CaptureLabel::new(format!("derive:{parent}")),
            belongs: Some(parent),
            generations: vec![
                records
                    .into_iter()
                    .map(|record| with_line(&record))
                    .collect(),
            ],
            tags: Tags::default(),
        });
    }

    pub fn relabel(&mut self, id: Id, capture: &CaptureLabel) {
        self.item_mut(id).capture = Some(capture.clone());
    }

    pub fn forget_own(&mut self, id: Id) {
        let item = self.item_mut(id);
        let had = item.capture.take().expect("a capture label");
        item.capture = Some(
            Forgotten {
                id,
                held: Mark::of(b""),
                had,
            }
            .label(),
        );
    }

    pub fn put_forgotten(&mut self, id: Id, kind: &str, had: &CaptureLabel) {
        self.items.push(Item {
            id,
            kind: kind.to_owned(),
            capture: Some(
                Forgotten {
                    id,
                    held: Mark::of(b""),
                    had: had.clone(),
                }
                .label(),
            ),
            belongs: None,
            generations: vec![Vec::new()],
            tags: Tags::default(),
        });
    }

    pub fn seal(&mut self, id: Id, when: SystemTime) {
        self.sealed.retain(|(held, _)| *held != id);
        self.sealed.push((id, when));
    }

    pub fn unseal(&mut self, id: Id) {
        self.sealed.retain(|(held, _)| *held != id);
    }

    pub fn by_capture_head(&self, parent: Id) -> Option<(Generation, u64)> {
        plan::held(self, parent)
            .expect("a head")
            .map(|head| (head.generation, head.records))
    }

    pub fn notes_item(&self, parent: Id) -> Id {
        let label = CaptureLabel::new(format!("derive:{parent}"));
        self.items
            .iter()
            .find(|item| item.capture == label)
            .expect("a notes entry")
            .id
    }

    pub fn regenerate_notes(&mut self, parent: Id, records: &[Vec<u8>]) {
        let id = self.notes_item(parent);
        self.item_mut(id)
            .generations
            .push(records.iter().map(|record| with_line(record)).collect());
    }

    pub fn append_notes(&mut self, parent: Id, records: &[Vec<u8>]) {
        let id = self.notes_item(parent);
        let newest = self
            .item_mut(id)
            .generations
            .last_mut()
            .expect("a generation");
        newest.extend(records.iter().map(|record| with_line(record)));
    }

    pub fn rewrite_notes(&mut self, parent: Id, at: usize, record: &[u8]) {
        let id = self.notes_item(parent);
        let newest = self
            .item_mut(id)
            .generations
            .last_mut()
            .expect("a generation");
        newest[at] = with_line(record);
    }

    pub fn tags_of(&self, id: Id) -> Tags {
        self.items
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.tags.clone())
            .unwrap_or_default()
    }

    pub fn put_tags(&mut self, id: Id, tags: Tags) {
        self.item_mut(id).tags = tags;
    }

    pub fn ids(&self) -> Vec<Id> {
        self.items.iter().map(|item| item.id).collect()
    }

    pub fn notes_of(&self, parent: Id) -> Option<&Vec<Vec<Vec<u8>>>> {
        let label = CaptureLabel::new(format!("derive:{parent}"));
        self.items
            .iter()
            .find(|item| item.capture == label)
            .map(|item| &item.generations)
    }

    pub fn reads_of(&self, id: Id) -> usize {
        self.reads
            .borrow()
            .iter()
            .filter(|held| **held == id)
            .count()
    }

    fn item_mut(&mut self, id: Id) -> &mut Item {
        self.items
            .iter_mut()
            .find(|item| item.id == id)
            .expect("an entry")
    }

    fn touch(&self) {
        self.touched.set(self.touched.get() + 1);
    }
}

fn line(text: &str) -> Vec<u8> {
    format!("{text}\n").into_bytes()
}

fn with_line(record: &[u8]) -> Vec<u8> {
    let mut bytes = record.to_vec();
    bytes.push(b'\n');
    bytes
}

impl Entries for Shelf {
    fn capture(&mut self, input: &Capture<'_>) -> Result<Captured, CaptureError> {
        if self.refuse_capture
            || self
                .fail_capture_after
                .is_some_and(|made| self.captures.len() >= made)
        {
            return Err(CaptureError::TooLarge);
        }
        self.touch();
        self.captures.push((
            input.label.to_string(),
            input.kind.to_owned(),
            input.id_label,
            input.bytes.to_vec(),
        ));
        let mut records = Vec::new();
        let mut start = 0;
        for &end in input.ends {
            records.push(input.bytes[start..end].to_vec());
            start = end;
        }
        let found = self
            .items
            .iter()
            .position(|item| item.capture.as_ref() == Some(input.label));
        let Some(position) = found else {
            let made = minted(self.items.len());
            self.items.push(Item {
                id: made,
                kind: input.kind.to_owned(),
                capture: Some(input.label.clone()),
                belongs: input.id_label,
                generations: vec![records.clone()],
                tags: Tags::default(),
            });
            return Ok(Captured::New(kept(made, 1, 1, records.len())));
        };
        let item = &mut self.items[position];
        let newest = item.generations.last_mut().expect("a generation");
        let stored: Vec<u8> = newest.concat();
        let made = item.id;
        if input.bytes.starts_with(&stored) && !newest.is_empty() {
            if input.bytes.len() == stored.len() {
                return Ok(Captured::Unchanged(made));
            }
            let first = newest.len() + 1;
            let added = records.split_off(newest.len());
            let count = added.len();
            newest.extend(added);
            let generation = item.generations.len();
            return Ok(Captured::Appended(kept(made, generation, first, count)));
        }
        if newest.is_empty() {
            *newest = records.clone();
            let generation = item.generations.len();
            return Ok(Captured::Appended(kept(made, generation, 1, records.len())));
        }
        item.generations.push(records.clone());
        let generation = item.generations.len();
        Ok(Captured::NewGeneration(kept(
            made,
            generation,
            1,
            records.len(),
        )))
    }

    fn set_meta(&mut self, id: Id, meta: &Meta) -> Result<u64, StoreError> {
        self.touch();
        self.set_metas.push(id);
        self.item_mut(id).tags = meta.labels.tags.clone();
        Ok(0)
    }

    fn read(
        &self,
        id: Id,
        generation: Generation,
        records: RecordRange,
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        self.touch();
        self.reads.borrow_mut().push(id);
        self.ranges
            .borrow_mut()
            .push((id, generation.0, records.first, records.count));
        let item = self
            .items
            .iter()
            .find(|item| item.id == id)
            .ok_or_else(|| StoreError::Missing(format!("no entry {id}")))?;
        let held = &item.generations[generation.0 as usize - 1];
        let from = records.first as usize - 1;
        Ok(held[from..from + records.count as usize].to_vec())
    }

    fn meta(&self, id: Id) -> Result<Option<Meta>, StoreError> {
        self.touch();
        if self.unreadable.contains(&id) {
            return Err(StoreError::Missing(format!("no meta for {id}")));
        }
        Ok(self
            .items
            .iter()
            .find(|item| item.id == id)
            .map(|item| Meta {
                id,
                kind: item.kind.clone(),
                labels: StoredLabels {
                    capture: item.capture.clone(),
                    id: item.belongs,
                    tags: item.tags.clone(),
                },
                captured: SystemTime::UNIX_EPOCH,
            }))
    }

    fn changes(&self, _since: &Cursor) -> Result<(Vec<Change>, Cursor), StoreError> {
        self.touch();
        Ok((Vec::new(), Cursor::start()))
    }

    fn by_capture(&self, label: &CaptureLabel) -> Result<Option<Head>, StoreError> {
        self.touch();
        self.lookups.borrow_mut().push(label.to_string());
        Ok(self
            .items
            .iter()
            .find(|item| item.capture.as_ref() == Some(label))
            .map(|item| Head {
                id: item.id,
                generation: Generation(item.generations.len() as u32),
                records: item.generations.last().map_or(0, Vec::len) as u64,
                mark: item
                    .generations
                    .last()
                    .map_or(Mark { end: 0, hash: 0 }, |records| marked(records)),
                stamp: None,
            }))
    }

    fn extent(
        &self,
        id: Id,
        generation: Option<Generation>,
    ) -> Result<Option<(Generation, u64)>, StoreError> {
        self.touch();
        let Some(item) = self.items.iter().find(|item| item.id == id) else {
            return Ok(None);
        };
        let number = generation.map_or(item.generations.len(), |held| held.0 as usize);
        Ok(item
            .generations
            .get(number.wrapping_sub(1))
            .map(|held| (Generation(number as u32), held.len() as u64)))
    }

    fn captures_with(&self, part: &str) -> Result<Vec<(Id, CaptureLabel)>, StoreError> {
        self.asked.borrow_mut().push(part.to_owned());
        let mut found: Vec<(Id, CaptureLabel)> = self
            .items
            .iter()
            .filter_map(|item| {
                let label = item.capture.clone()?;
                label
                    .as_str()
                    .to_ascii_lowercase()
                    .contains(&part.to_ascii_lowercase())
                    .then_some((item.id, label))
            })
            .collect();
        found.sort_by_key(|(id, _)| *id);
        Ok(found)
    }

    fn by_shorts(&self, _shorts: &[Short]) -> Result<Vec<Id>, StoreError> {
        Ok(Vec::new())
    }
}

fn marked(records: &[Vec<u8>]) -> Mark {
    let mut hash: u128 = 0x6c62_272e_07bb_0142;
    let mut end = 0;
    for byte in records.iter().flatten() {
        hash = hash
            .wrapping_mul(0x0100_0000_01b3)
            .wrapping_add(u128::from(*byte) + 1);
        end += 1;
    }
    Mark { end, hash }
}

fn kept(id: Id, generation: usize, first: usize, count: usize) -> Kept {
    Kept {
        id,
        generation: Generation(generation as u32),
        records: RecordRange {
            first: first as u64,
            count: count as u64,
        },
        raw_bytes: 0,
        stored_bytes: 0,
    }
}

impl Sealed for Shelf {
    fn sealed_at(&self, id: Id) -> Result<Option<SystemTime>, StoreError> {
        self.touch();
        Ok(self
            .sealed
            .iter()
            .find(|(held, _)| *held == id)
            .map(|(_, when)| *when))
    }
}

pub struct Plain {
    pub kind: &'static str,
    pub appends_only: bool,
    pub silent: &'static str,
    pub preface: Option<&'static str>,
}

impl Reader for Plain {
    fn kind(&self) -> &'static str {
        self.kind
    }

    fn passages(&self, records: &[&[u8]]) -> Vec<Passage> {
        records
            .iter()
            .enumerate()
            .filter_map(|(index, record)| {
                let text = String::from_utf8_lossy(record).trim_end().to_owned();
                if !self.silent.is_empty() && text.starts_with(self.silent) {
                    return None;
                }
                let number = index as u64 + 1;
                Some(Passage {
                    range: RecordRange {
                        first: number,
                        count: 1,
                    },
                    pieces: Vec::new(),
                    ends: vec![text.len()],
                    text,
                    at: Some(at(EPOCH_AT + number)),
                    outline: None,
                })
            })
            .collect()
    }

    fn appends_only(&self) -> bool {
        self.appends_only
    }

    fn preface(&self, _records: &[&[u8]]) -> Option<String> {
        self.preface.map(str::to_owned)
    }
}

pub fn readers() -> Vec<Box<dyn Reader>> {
    vec![
        Box::new(Plain {
            kind: "plain",
            appends_only: true,
            silent: "",
            preface: None,
        }),
        Box::new(Plain {
            kind: "folded",
            appends_only: true,
            silent: "-",
            preface: None,
        }),
        Box::new(Plain {
            kind: "rewrite",
            appends_only: false,
            silent: "",
            preface: None,
        }),
        Box::new(Plain {
            kind: "headed",
            appends_only: true,
            silent: "",
            preface: Some("A header line."),
        }),
    ]
}

pub fn write_paragraph(paragraph: &Paragraph) -> Vec<u8> {
    let when = paragraph.at.map(|time| {
        time.duration_since(SystemTime::UNIX_EPOCH)
            .expect("after")
            .as_secs()
    });
    json!({
        "text": paragraph.text,
        "at": when,
        "from": [paragraph.source.first, paragraph.source.last],
        "of": paragraph.source.parent.to_string(),
        "gen": paragraph.source.generation.0,
    })
    .to_string()
    .into_bytes()
}

pub fn read_paragraph(bytes: &[u8]) -> Option<Paragraph> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let [first, last] = value.get("from")?.as_array()?.as_slice() else {
        return None;
    };
    Some(Paragraph {
        text: value.get("text")?.as_str()?.to_owned(),
        at: value.get("at")?.as_u64().map(at),
        source: Extent {
            parent: Id::parse(value.get("of")?.as_str()?)?,
            generation: Generation(u32::try_from(value.get("gen")?.as_u64()?).ok()?),
            first: first.as_u64()?,
            last: last.as_u64()?,
        },
    })
}

pub fn format() -> Format<'static> {
    Format {
        kind: "paragraphs",
        write: &write_paragraph,
        read: &read_paragraph,
    }
}

#[derive(Default)]
pub struct Table {
    pub names: Vec<(String, Vec<Id>)>,
    pub several: Vec<(String, Vec<Id>)>,
    pub standing: Option<Standing>,
}

impl Scope for Table {
    fn named(&self, values: &[String]) -> Result<Named, StoreError> {
        let mut named = Named::default();
        for value in values {
            if let Some((_, ids)) = self.names.iter().find(|(name, _)| name == value) {
                named.entries.extend(ids);
            }
            if let Some((_, ids)) = self.several.iter().find(|(name, _)| name == value) {
                named.several.extend(ids);
            }
        }
        named.entries.sort();
        named.entries.dedup();
        named.several.sort();
        named.several.dedup();
        Ok(named)
    }

    fn standing(&self) -> Result<Standing, StoreError> {
        Ok(self
            .standing
            .clone()
            .unwrap_or_else(|| Standing::NotCurrent(Vec::new())))
    }
}

pub type Trace = Rc<RefCell<Vec<String>>>;

fn named(extent: &Extent) -> String {
    format!("{} {}-{}", extent.parent, extent.first, extent.last)
}

fn trace(seen: &Option<Trace>, word: &str) {
    if let Some(seen) = seen {
        seen.borrow_mut().push(word.to_owned());
    }
}

#[derive(Default)]
pub struct Held {
    pub charges: Vec<(Extent, u8)>,
    pub mark: Option<Id>,
    pub seen: Option<Trace>,
}

impl Held {
    pub fn of(&self, extent: &Extent) -> u8 {
        self.charges
            .iter()
            .find(|(held, _)| held == extent)
            .map_or(0, |(_, charges)| *charges)
    }
}

impl Tries for Held {
    fn charges(&self, extent: &Extent) -> io::Result<u8> {
        Ok(self.of(extent))
    }

    fn charged(&self, parent: Id) -> io::Result<bool> {
        Ok(self.charges.iter().any(|(held, _)| held.parent == parent))
    }

    fn charge(&mut self, extent: &Extent) -> io::Result<()> {
        trace(&self.seen, &format!("tries:charge {}", named(extent)));
        match self.charges.iter_mut().find(|(held, _)| held == extent) {
            Some((_, charges)) => *charges += 1,
            None => self.charges.push((*extent, 1)),
        }
        Ok(())
    }

    fn forget(&mut self, extent: &Extent) -> io::Result<()> {
        trace(&self.seen, &format!("tries:forget {}", named(extent)));
        self.charges.retain(|(held, _)| held != extent);
        Ok(())
    }

    fn mark(&self) -> io::Result<Option<Id>> {
        Ok(self.mark)
    }

    fn set_mark(&mut self, entry: Option<Id>) -> io::Result<()> {
        trace(
            &self.seen,
            &format!(
                "tries:mark {}",
                entry.map_or("-".to_owned(), |entry| entry.to_string())
            ),
        );
        self.mark = entry;
        Ok(())
    }
}

#[derive(Default)]
pub struct Spooled {
    pub files: Vec<(String, Vec<u8>)>,
    pub made: usize,
    pub removals: usize,
    pub fail_removal: Option<usize>,
    pub fail_keep: Option<usize>,
    pub kept: usize,
    pub seen: Option<Trace>,
    pub word: &'static str,
}

impl Spool for Spooled {
    fn keep(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.seen.is_some() {
            let first = bytes
                .split(|byte| *byte == b'\n')
                .next()
                .unwrap_or_default();
            let text = String::from_utf8_lossy(first);
            let mut fields = text.split('\t');
            let (magic, entry) = (fields.next().unwrap_or(""), fields.next().unwrap_or(""));
            trace(&self.seen, &format!("{}:keep {magic} {entry}", self.word));
        }
        let kept = self.kept;
        self.kept += 1;
        if self.fail_keep == Some(kept) {
            return Err(io::Error::other("a keep that fails"));
        }
        self.made += 1;
        self.files
            .push((format!("s{:04}", self.made), bytes.to_vec()));
        Ok(())
    }

    fn list(&self) -> io::Result<Vec<(String, Vec<u8>)>> {
        Ok(self.files.clone())
    }

    fn remove(&mut self, name: &str) -> io::Result<()> {
        self.removals += 1;
        if self.fail_removal == Some(self.removals) {
            return Err(io::Error::other("a removal that fails"));
        }
        self.files.retain(|(held, _)| held != name);
        Ok(())
    }
}

impl Spooled {
    pub fn blocks(&self) -> Vec<Block> {
        self.files
            .iter()
            .filter_map(|(_, bytes)| spool::read(bytes).ok())
            .collect()
    }
}

pub struct Memo {
    pub lines: Vec<AskedLine>,
    pub asks: Cell<usize>,
    pub answers: usize,
    pub fail_answer: Option<usize>,
    pub seen: Option<Trace>,
}

impl Memo {
    pub fn charges_of(&self, entry: Id) -> u8 {
        self.lines
            .iter()
            .find_map(|line| match line {
                AskedLine::Charged {
                    entry: held,
                    charges,
                    ..
                } if *held == entry => Some(*charges),
                _ => None,
            })
            .unwrap_or(0)
    }
}

impl Default for Memo {
    fn default() -> Memo {
        Memo {
            lines: Vec::new(),
            asks: Cell::new(0),
            answers: 0,
            fail_answer: None,
            seen: None,
        }
    }
}

fn of(line: &AskedLine) -> Id {
    match line {
        AskedLine::Answered(answered) => answered.entry,
        AskedLine::Passed { entry, .. } | AskedLine::Charged { entry, .. } => *entry,
    }
}

impl TagsAsked for Memo {
    fn answered(&self, entry: Id) -> io::Result<Option<Answered>> {
        self.asks.set(self.asks.get() + 1);
        Ok(self.lines.iter().find_map(|line| match line {
            AskedLine::Answered(answered) if answered.entry == entry => Some(answered.clone()),
            _ => None,
        }))
    }

    fn passed(&self, entry: Id) -> io::Result<Option<u64>> {
        self.asks.set(self.asks.get() + 1);
        Ok(self.lines.iter().find_map(|line| match line {
            AskedLine::Passed {
                entry: held,
                asking,
            } if *held == entry => Some(*asking),
            _ => None,
        }))
    }

    fn charges(&self, entry: Id, asking: u64) -> io::Result<u8> {
        self.asks.set(self.asks.get() + 1);
        Ok(self
            .lines
            .iter()
            .find_map(|line| match line {
                AskedLine::Charged {
                    entry: held,
                    asking: charged,
                    charges,
                } if *held == entry && *charged == asking => Some(*charges),
                _ => None,
            })
            .unwrap_or(0))
    }

    fn charge(&mut self, entry: Id, asking: u64) -> io::Result<()> {
        trace(&self.seen, &format!("tags:charge {entry} {asking}"));
        let before = self.charges(entry, asking)?;
        self.lines.retain(
            |line| !matches!(line, AskedLine::Charged { entry: held, .. } if *held == entry),
        );
        self.lines.push(AskedLine::Charged {
            entry,
            asking,
            charges: before + 1,
        });
        Ok(())
    }

    fn answer(&mut self, answered: &Answered, asking: u64) -> io::Result<()> {
        trace(
            &self.seen,
            &format!("tags:answer {} {asking}", answered.entry),
        );
        self.answers += 1;
        if self.fail_answer == Some(self.answers) {
            return Err(io::Error::other("an answer that fails"));
        }
        let entry = answered.entry;
        self.lines.retain(|line| match line {
            AskedLine::Answered(_) | AskedLine::Charged { .. } => of(line) != entry,
            AskedLine::Passed { asking: passed, .. } => of(line) != entry || *passed != asking,
        });
        self.lines.push(AskedLine::Answered(answered.clone()));
        Ok(())
    }

    fn pass(&mut self, entry: Id, asking: u64) -> io::Result<()> {
        trace(&self.seen, &format!("tags:pass {entry} {asking}"));
        self.lines.retain(|line| match line {
            AskedLine::Passed { .. } | AskedLine::Charged { .. } => of(line) != entry,
            AskedLine::Answered(_) => true,
        });
        self.lines.push(AskedLine::Passed { entry, asking });
        Ok(())
    }
}

pub struct Noted {
    pub lines: Vec<SummaryLine>,
    pub asks: Cell<usize>,
    pub writes: usize,
    pub fail_write: Option<usize>,
    pub fail_read: bool,
    pub seen: Option<Trace>,
}

impl Default for Noted {
    fn default() -> Noted {
        Noted {
            lines: Vec::new(),
            asks: Cell::new(0),
            writes: 0,
            fail_write: None,
            fail_read: false,
            seen: None,
        }
    }
}

fn entry_of(line: &SummaryLine) -> Id {
    match line {
        SummaryLine::Passed { entry, .. } | SummaryLine::Charged { entry, .. } => *entry,
    }
}

impl Noted {
    fn read(&self) -> io::Result<()> {
        self.asks.set(self.asks.get() + 1);
        if self.fail_read {
            return Err(io::Error::other("a read that fails"));
        }
        Ok(())
    }

    fn write(&mut self) -> io::Result<()> {
        self.writes += 1;
        if self.fail_write == Some(self.writes) {
            return Err(io::Error::other("a write that fails"));
        }
        Ok(())
    }
}

impl SummaryAsked for Noted {
    fn passed(&self, entry: Id) -> io::Result<Option<u64>> {
        self.read()?;
        Ok(self.lines.iter().find_map(|line| match line {
            SummaryLine::Passed {
                entry: held,
                asking,
            } if *held == entry => Some(*asking),
            _ => None,
        }))
    }

    fn charges(&self, entry: Id, asking: u64) -> io::Result<u8> {
        self.read()?;
        Ok(self
            .lines
            .iter()
            .find_map(|line| match line {
                SummaryLine::Charged {
                    entry: held,
                    asking: charged,
                    charges,
                } if *held == entry && *charged == asking => Some(*charges),
                _ => None,
            })
            .unwrap_or(0))
    }

    fn charge(&mut self, entry: Id, asking: u64) -> io::Result<()> {
        let before = SummaryAsked::charges(self, entry, asking)?;
        self.write()?;
        self.lines.retain(
            |line| !matches!(line, SummaryLine::Charged { entry: held, .. } if *held == entry),
        );
        self.lines.push(SummaryLine::Charged {
            entry,
            asking,
            charges: before.saturating_add(1).min(MOST),
        });
        if let Some(seen) = &self.seen {
            seen.borrow_mut().push(format!("charge:{entry}"));
        }
        Ok(())
    }

    fn pass(&mut self, entry: Id, asking: u64) -> io::Result<()> {
        trace(&self.seen, &format!("summary:pass {entry} {asking}"));
        self.write()?;
        self.lines.retain(|line| entry_of(line) != entry);
        self.lines.push(SummaryLine::Passed { entry, asking });
        Ok(())
    }

    fn settle(&mut self, entry: Id) -> io::Result<()> {
        trace(&self.seen, &format!("summary:settle {entry}"));
        self.write()?;
        self.lines.retain(|line| entry_of(line) != entry);
        Ok(())
    }
}

#[derive(Default)]
pub struct Lines(pub Vec<String>, pub Option<Trace>);

impl Log for Lines {
    fn append(&mut self, line: &str) {
        let mut fields = line.split('\t');
        let form = fields.next().unwrap_or("");
        let verdict = fields.nth(1).unwrap_or("");
        let entry = fields.nth(1).unwrap_or("");
        trace(&self.1, &format!("log:{form} {verdict} {entry}"));
        self.0.push(line.to_owned());
    }
}

pub struct Watch {
    pub now: Cell<SystemTime>,
    pub slept: RefCell<Vec<Duration>>,
    pub seen: RefCell<Option<Trace>>,
}

impl Clock for Watch {
    fn now(&self) -> SystemTime {
        self.now.get()
    }

    fn sleep(&self, wait: Duration) {
        trace(&self.seen.borrow(), &format!("sleep:{}", wait.as_secs()));
        self.slept.borrow_mut().push(wait);
        self.now.set(self.now.get() + wait);
    }
}

pub type Rule = Box<dyn FnMut(&Prompt, usize) -> Outcome>;

pub struct Script {
    pub model: String,
    pub queue: VecDeque<Outcome>,
    pub rule: Option<Rule>,
    pub prompts: Vec<Prompt>,
    pub limits: Vec<Limits>,
    pub prepared: usize,
    pub refuse_prepare: Option<String>,
    pub refuse_bound: Option<String>,
    pub name: &'static str,
    pub seen: Option<Trace>,
}

impl Script {
    pub fn new() -> Script {
        Script {
            model: "model-a".to_owned(),
            queue: VecDeque::new(),
            rule: None,
            prompts: Vec::new(),
            limits: Vec::new(),
            prepared: 0,
            refuse_prepare: None,
            refuse_bound: None,
            name: "writer",
            seen: None,
        }
    }

    pub fn record(&self, what: &str) {
        if let Some(seen) = &self.seen {
            seen.borrow_mut().push(format!("{what}:{}", self.name));
        }
    }

    pub fn then(mut self, outcome: Outcome) -> Script {
        self.queue.push_back(outcome);
        self
    }

    pub fn always(mut self, rule: impl FnMut(&Prompt, usize) -> Outcome + 'static) -> Script {
        self.rule = Some(Box::new(rule));
        self
    }
}

impl Model for Script {
    fn prepare(&mut self) -> Result<(), String> {
        self.prepared += 1;
        self.record("prepare");
        self.refuse_prepare.clone().map_or(Ok(()), Err)
    }

    fn bound(&self) -> Result<(), String> {
        self.record("bound");
        self.refuse_bound.clone().map_or(Ok(()), Err)
    }

    fn lane(&self, _work: &Path, _stop: &Stop) -> Result<Box<dyn Lane>, String> {
        Err("a script makes no lane".to_owned())
    }

    fn call(&mut self, prompt: &Prompt, limits: &Limits) -> Outcome {
        self.record("call");
        self.prompts.push(prompt.clone());
        self.limits.push(*limits);
        let called = self.prompts.len();
        if let Some(outcome) = self.queue.pop_front() {
            return outcome;
        }
        match self.rule.as_mut() {
            Some(rule) => rule(prompt, called),
            None => panic!("the writer was called more often than the test scripted"),
        }
    }

    fn id(&self) -> &str {
        &self.model
    }

    fn describe(&self) -> Vec<String> {
        vec!["a scripted writer".to_owned()]
    }
}

pub struct Flight<'a> {
    pub room: usize,
    pub writer: &'a mut Script,
    pub tagger: Option<&'a mut Script>,
    pub order: VecDeque<usize>,
    pub elapse: VecDeque<bool>,
    pub whys: Vec<(u64, &'static str)>,
    pub most: Vec<usize>,
    pub waited: Vec<Duration>,
    pub clock: Option<Rc<Watch>>,
    pub pace: Vec<(u64, Duration)>,
    out: Vec<(u64, Outcome)>,
}

impl<'a> Flight<'a> {
    pub fn new(room: usize, writer: &'a mut Script) -> Flight<'a> {
        Flight {
            room,
            writer,
            tagger: None,
            order: VecDeque::new(),
            elapse: VecDeque::new(),
            whys: Vec::new(),
            most: Vec::new(),
            waited: Vec::new(),
            clock: None,
            pace: Vec::new(),
            out: Vec::new(),
        }
    }

    pub fn out_left(&self) -> usize {
        self.out.len()
    }

    fn script(&mut self, which: Which) -> &mut Script {
        match (which, self.tagger.as_mut()) {
            (Which::Tagger, Some(tagger)) => tagger,
            _ => &mut *self.writer,
        }
    }

    fn script_ref(&self, which: Which) -> &Script {
        match (which, self.tagger.as_ref()) {
            (Which::Tagger, Some(tagger)) => tagger,
            _ => &*self.writer,
        }
    }
}

impl Lanes for Flight<'_> {
    fn prepare(&mut self, which: Which) -> Result<(), String> {
        self.script(which).prepare()
    }

    fn bound(&self, which: Which) -> Result<(), String> {
        self.script_ref(which).bound()
    }

    fn id(&self, which: Which) -> &str {
        self.script_ref(which).id()
    }

    fn tagger(&self) -> bool {
        self.tagger.is_some()
    }

    fn room(&self) -> usize {
        self.room
    }

    fn start(&mut self, which: Which, ticket: u64, prompt: Prompt, limits: Limits) {
        let outcome = self.script(which).call(&prompt, &limits);
        self.out.push((ticket, outcome));
        self.most.push(self.out.len());
    }

    fn next(&mut self, wait: Option<Duration>) -> Option<Landed> {
        assert!(!self.out.is_empty(), "next was asked with nothing out");
        if let Some(wait) = wait {
            self.waited.push(wait);
            if self.elapse.pop_front() == Some(true) {
                return None;
            }
        }
        let at = self.order.pop_front().unwrap_or(0).min(self.out.len() - 1);
        let (ticket, outcome) = self.out.remove(at);
        if let (Some(clock), Some((_, by))) = (
            &self.clock,
            self.pace.iter().find(|(held, _)| *held == ticket),
        ) {
            clock.now.set(clock.now.get() + *by);
        }
        let why = self
            .whys
            .iter()
            .find(|(held, _)| *held == ticket)
            .map(|(_, why)| (*why).to_owned());
        Some(Landed {
            ticket,
            outcome,
            millis: 0,
            why,
        })
    }
}

pub fn usage(read: u64, written: u64) -> Usage {
    Usage {
        read: Some(read),
        written: Some(written),
    }
}

pub fn answer(text: &str) -> Outcome {
    Outcome::Answer {
        text: text.to_owned(),
        usage: usage(100, 10),
        model: Some("model-answered".to_owned()),
    }
}

pub fn no_note() -> Outcome {
    answer("I could not write notes.")
}

pub fn cut() -> Outcome {
    Outcome::Cut(usage(100, 50))
}

pub fn failed(what: What) -> Outcome {
    Outcome::Failed {
        cause: Cause::new(what),
        usage: Usage::default(),
    }
}

pub fn refused(category: Option<&str>) -> Outcome {
    Outcome::Refused {
        category: category.map(str::to_owned),
        usage: usage(100, 5),
    }
}

pub fn busy(wait: Option<Duration>) -> Outcome {
    Outcome::Busy {
        wait,
        cause: Cause::new(What::RateLimit),
    }
}

pub fn stopped() -> Outcome {
    Outcome::Stopped(Cause::new(What::Unauthorized))
}

pub struct World {
    pub shelf: Shelf,
    pub table: Table,
    pub held: Held,
    pub spooled: Spooled,
    pub summary_spool: Spooled,
    pub lines: Lines,
    pub watch: Rc<Watch>,
    pub section: Section,
    pub limits: Limits,
    pub instructions: Vec<Instruction>,
    pub bound: usize,
    pub redo: bool,
    pub readers: Vec<Box<dyn Reader>>,
    pub tokens: Box<dyn Tokens>,
    pub tags: Option<tags::keys::Section>,
    pub tags_id: String,
    pub tags_text: String,
    pub tags_model: String,
    pub provider: String,
    pub memo: Memo,
    pub noted: Noted,
    pub summary: Option<summary::keys::Section>,
    pub summary_id: String,
    pub summary_text: String,
    pub cap: usize,
    pub held_back: Vec<&'static str>,
    /// What exclude leaves out.
    pub excluded: Vec<Id>,
    /// What is said of each of `excluded`.
    pub unsent: Unsent,
    /// Each entry that was asked about.
    pub asked_of_excluded: RefCell<Vec<Id>>,
    pub format_reads: Rc<Cell<usize>>,
    next: u8,
}

#[derive(Clone, Copy)]
pub enum Planning {
    Whole,
    Cut,
}

pub fn summarising() -> World {
    let mut world = World::new();
    world.summary = Some(summary::keys::defaults());
    world
}

pub fn with_tags(world: &mut World) {
    let mut section = tags::keys::defaults();
    section.enabled.value = true;
    section.pick.value = [Tag::new("garden").expect("a tag")].into_iter().collect();
    world.tags = Some(section);
}

pub struct Done {
    pub report: Report,
    pub replayed: Replayed,
}

pub fn instruction_for(kind: &str) -> Instruction {
    let text = format!("Write notes about {kind}.\n");
    Instruction {
        kind: kind.to_owned(),
        id: instruction::id(&text),
        text,
        origin: Origin::Shipped,
    }
}

impl World {
    pub fn new() -> World {
        let mut section = keys::defaults();
        section.enabled.value = true;
        section.named.value = vec!["in".to_owned()];
        section.left_out.value = vec!["out".to_owned()];
        section.quiet.value = Duration::from_secs(30 * 60);
        let mut table = Table::default();
        table.names.push(("in".to_owned(), Vec::new()));
        table.names.push(("out".to_owned(), Vec::new()));
        World {
            shelf: Shelf::default(),
            table,
            held: Held::default(),
            spooled: Spooled::default(),
            summary_spool: Spooled::default(),
            lines: Lines::default(),
            watch: Rc::new(Watch {
                now: Cell::new(at(NOW)),
                slept: RefCell::new(Vec::new()),
                seen: RefCell::new(None),
            }),
            section,
            limits: Limits {
                answer_tokens: 16_000,
                timeout: Duration::from_secs(300),
                response: 4 << 20,
                poll: Duration::from_millis(5),
            },
            instructions: ["plain", "folded", "rewrite", "headed"]
                .into_iter()
                .map(instruction_for)
                .collect(),
            bound: 1 << 20,
            redo: false,
            readers: readers(),
            tokens: Box::new(Estimate),
            tags: None,
            tags_id: tags::instruction::id(),
            tags_text: tags::instruction::text().to_owned(),
            tags_model: "model-a".to_owned(),
            provider: "fake".to_owned(),
            memo: Memo::default(),
            noted: Noted::default(),
            summary: None,
            summary_id: summary::instruction::id(),
            summary_text: summary::instruction::text().to_owned(),
            cap: 32,
            held_back: Vec::new(),
            excluded: Vec::new(),
            unsent: Unsent::LeftOut,
            asked_of_excluded: RefCell::new(Vec::new()),
            format_reads: Rc::new(Cell::new(0)),
            next: 0,
        }
    }

    pub fn starting_at(offset: u8) -> World {
        World {
            next: offset,
            ..World::new()
        }
    }

    pub fn entry(&mut self, kind: &str, records: &[&str]) -> Id {
        self.next += 1;
        let made = id(self.next);
        self.shelf.put(made, kind, records);
        self.shelf.seal(made, at(NOW - 86_400));
        self.table.names[0].1.push(made);
        made
    }

    pub fn note_entry(&mut self, parent: Id, records: Vec<Vec<u8>>) -> Id {
        let made = minted(self.shelf.ids().len());
        self.shelf.put_notes(made, parent, records);
        made
    }

    pub fn name(&mut self, list: &str, ids: &[Id]) {
        let row = self
            .table
            .names
            .iter_mut()
            .find(|(name, _)| name == list)
            .expect("a list");
        row.1.extend(ids);
    }

    pub fn run_record(&self, parent: Id, first: u64, last: u64) -> Run {
        let generation = self
            .shelf
            .extent(parent, None)
            .expect("extent")
            .expect("generation")
            .0;
        let instruction = instruction_for("plain");
        Run {
            kind: "plain".to_owned(),
            instruction: instruction.id,
            provider: "fake".to_owned(),
            model: "model-a".to_owned(),
            answered: Some("model-answered".to_owned()),
            same: true,
            made: NOW - 1000,
            entry: parent,
            generation,
            first,
            last,
            total: last,
            sent: 10,
            tokens_in: Some(100),
            tokens_out: Some(10),
            written: 1,
            kept: 1,
            range: 0,
            names: 0,
            passes: 0,
            passed: false,
        }
    }

    pub fn paragraph(&self, parent: Id, first: u64, last: u64, text: &str) -> Paragraph {
        let generation = self
            .shelf
            .extent(parent, None)
            .expect("extent")
            .expect("generation")
            .0;
        Paragraph {
            text: text.to_owned(),
            at: Some(at(EPOCH_AT + first)),
            source: Extent {
                parent,
                generation,
                first,
                last,
            },
        }
    }

    pub fn notes(&mut self, parent: Id, covers: u64, edit: impl FnOnce(&mut Run)) -> Id {
        self.notes_saying(parent, covers, "Earlier paragraph.", edit)
    }

    pub fn notes_saying(
        &mut self,
        parent: Id,
        covers: u64,
        text: &str,
        edit: impl FnOnce(&mut Run),
    ) -> Id {
        let mut run = self.run_record(parent, 1, covers);
        edit(&mut run);
        let paragraph = self.paragraph(parent, 1, covers, text);
        let records = vec![
            write_paragraph(&paragraph),
            record::write(&run).into_bytes(),
        ];
        let made = minted(self.shelf.ids().len());
        self.shelf.put_notes(made, parent, records);
        made
    }

    pub fn summary_records(&self, parent: Id) -> Option<(Head, Vec<Vec<u8>>)> {
        let head = self
            .shelf
            .by_capture(&summary::label(parent))
            .expect("a lookup")?;
        let records = self
            .shelf
            .read(
                head.id,
                head.generation,
                RecordRange {
                    first: 1,
                    count: head.records,
                },
            )
            .expect("the records");
        Some((
            head,
            records
                .iter()
                .map(|record| record.strip_suffix(b"\n").unwrap_or(record).to_vec())
                .collect(),
        ))
    }

    pub fn head_of(&self, parent: Id) -> Head {
        let label = CaptureLabel::new(format!("file:/n/{parent}")).expect("a label");
        self.shelf
            .by_capture(&label)
            .expect("a lookup")
            .expect("a head")
    }

    pub fn summary_record(&self, parent: Id, notes: Option<summary::record::Notes>) -> String {
        let head = self.head_of(parent);
        summary::record::write(&summary::record::Summary {
            text: "The garden log.".to_owned(),
            instruction: self.summary_id.clone(),
            provider: self.provider.clone(),
            model: "model-a".to_owned(),
            answered: None,
            made: NOW - 100,
            entry: parent,
            generation: head.generation,
            records: head.records,
            content: head.mark.hash,
            notes,
            sent: 100,
            tokens_in: None,
            tokens_out: None,
        })
    }

    pub fn settle_summary(&mut self, parent: Id, notes: Option<summary::record::Notes>) -> Id {
        let record = self.summary_record(parent, notes);
        let made = minted(self.shelf.ids().len());
        self.shelf.put_summary(made, parent, &[record]);
        made
    }

    pub fn notes_of_session(&self, parent: Id) -> summary::record::Notes {
        let (generation, records) = self.shelf.by_capture_head(parent).expect("notes");
        summary::record::Notes {
            generation,
            records,
            digest: self.notes_digest(parent),
        }
    }

    pub fn notes_digest(&self, parent: Id) -> u64 {
        let head = plan::held(&self.shelf, parent)
            .expect("a head")
            .expect("notes");
        let held = self
            .shelf
            .read(
                head.id,
                head.generation,
                RecordRange {
                    first: 1,
                    count: head.records,
                },
            )
            .expect("the notes' records");
        let format = format();
        let mut digest = None;
        for record in &held {
            let bare = record
                .strip_suffix(
                    b"
",
                )
                .unwrap_or(record);
            if (format.read)(bare).is_some() {
                digest = Some(tags::asked::digest(digest, bare));
            }
        }
        digest.expect("a note")
    }

    pub fn tags_rules(&self) -> Option<tags::Rules<'_>> {
        self.tags
            .as_ref()
            .filter(|section| section.enabled.value && !section.pick.value.is_empty())
            .map(|section| tags::Rules {
                section,
                instruction: &self.tags_text,
                id: &self.tags_id,
                model: &self.tags_model,
                cap: self.cap,
            })
    }

    pub fn summary_rules(&self) -> Option<summary::Rules<'_>> {
        self.summary
            .as_ref()
            .filter(|section| section.enabled.value)
            .map(|section| summary::Rules {
                section,
                instruction: &self.summary_text,
                id: &self.summary_id,
            })
    }

    pub fn plan(&self, asked: Asked<'_>) -> Plan {
        let format = format();
        let readers: Vec<&dyn Reader> = self.readers.iter().map(|reader| &**reader).collect();
        let excluded = |_: &dyn Entries, id: Id| {
            self.asked_of_excluded.borrow_mut().push(id);
            Ok(self.excluded.contains(&id).then_some(self.unsent))
        };
        plan::plan(
            &Ports {
                entries: &self.shelf,
                sealed: &self.shelf,
                scope: &self.table,
                tries: &self.held,
                asked: &self.memo,
                summarised: &self.noted,
                excluded: &excluded,
            },
            &Rules {
                readers: &readers,
                instructions: &self.instructions,
                section: &self.section,
                format: &format,
                tokens: &*self.tokens,
                bound: self.bound,
                model: "model-a",
                provider: &self.provider,
                redo: self.redo,
                now: self.watch.now.get(),
                tags: self.tags_rules(),
                summary: self.summary_rules(),
                held_back: &self.held_back,
            },
            &self.shelf.ids(),
            asked,
        )
        .expect("a plan")
    }

    pub fn plan_as(&mut self, planning: Planning, calls: usize) -> Plan {
        self.section.calls.value = match planning {
            Planning::Whole => 100_000,
            Planning::Cut => calls,
        };
        let plan = self.plan(Asked::Every);
        self.section.calls.value = calls;
        plan
    }

    pub fn calls(&mut self, writer: &mut Script, plan: &Plan) -> Report {
        self.calls_with(writer, None, plan)
    }

    pub fn calls_with(
        &mut self,
        writer: &mut Script,
        tagger: Option<&mut Script>,
        plan: &Plan,
    ) -> Report {
        self.try_calls(writer, tagger, plan).expect("calls")
    }

    pub fn try_calls(
        &mut self,
        writer: &mut Script,
        tagger: Option<&mut Script>,
        plan: &Plan,
    ) -> Result<Report, Box<run::Halted>> {
        let watch = Rc::clone(&self.watch);
        let mut lanes = One::new(
            writer,
            tagger.map(|tagger| -> &mut dyn Model { tagger }),
            &*watch,
        );
        self.try_through(&mut lanes, plan)
    }

    pub fn fly(&mut self, flight: &mut Flight<'_>, plan: &Plan) -> Report {
        self.try_through(flight, plan).expect("calls")
    }

    pub fn try_through(
        &mut self,
        lanes: &mut dyn Lanes,
        plan: &Plan,
    ) -> Result<Report, Box<run::Halted>> {
        let reads = Rc::clone(&self.format_reads);
        let counting = move |bytes: &[u8]| {
            reads.set(reads.get() + 1);
            read_paragraph(bytes)
        };
        let format = Format {
            kind: "paragraphs",
            write: &write_paragraph,
            read: &counting,
        };
        let rules = self
            .tags
            .as_ref()
            .filter(|section| section.enabled.value && !section.pick.value.is_empty())
            .map(|section| tags::Rules {
                section,
                instruction: &self.tags_text,
                id: &self.tags_id,
                model: &self.tags_model,
                cap: self.cap,
            });
        let summary_rules = self
            .summary
            .as_ref()
            .filter(|section| section.enabled.value)
            .map(|section| summary::Rules {
                section,
                instruction: &self.summary_text,
                id: &self.summary_id,
            });
        let counter = Counter {
            tokens: &*self.tokens,
            bound: self.bound,
        };
        run::calls(
            &plan.due,
            Sinks {
                lanes,
                asked: &mut self.memo,
                spool: &mut self.spooled,
                summary_spool: &mut self.summary_spool,
                summarised: &mut self.noted,
                tries: &mut self.held,
                log: &mut self.lines,
                clock: &*self.watch,
            },
            &Context {
                section: &self.section,
                provider: &self.provider,
                limits: self.limits,
                format: &format,
                counter: &counter,
                tags: rules,
                summary: summary_rules,
                redo: self.redo,
            },
        )
    }

    pub fn traced(&mut self, writer: &mut Script) -> Trace {
        let seen: Trace = Rc::new(RefCell::new(Vec::new()));
        self.held.seen = Some(Rc::clone(&seen));
        self.spooled.seen = Some(Rc::clone(&seen));
        self.spooled.word = "spool";
        self.summary_spool.seen = Some(Rc::clone(&seen));
        self.summary_spool.word = "summaries";
        self.memo.seen = Some(Rc::clone(&seen));
        self.noted.seen = Some(Rc::clone(&seen));
        self.lines.1 = Some(Rc::clone(&seen));
        *self.watch.seen.borrow_mut() = Some(Rc::clone(&seen));
        writer.seen = Some(Rc::clone(&seen));
        seen
    }

    pub fn replay(&mut self) -> Replayed {
        self.try_replay().expect("replay")
    }

    pub fn try_replay(&mut self) -> Result<Replayed, Box<run::Interrupted>> {
        let format = format();
        let left_out = self.excluded.clone();
        let unsent = self.unsent;
        let excluded = move |_: &dyn Entries, id: Id| Ok(left_out.contains(&id).then_some(unsent));
        run::replay(
            &mut self.shelf,
            &mut self.spooled,
            &mut self.summary_spool,
            &run::Keeping {
                format: &format,
                cap: self.cap,
                excluded: &excluded,
            },
            &mut self.memo,
            &mut self.noted,
        )
    }

    pub fn derive(&mut self, writer: &mut Script) -> Done {
        let plan = self.plan(Asked::Every);
        let report = self.calls(writer, &plan);
        let replayed = self.replay();
        Done { report, replayed }
    }

    pub fn extent_of(&self, parent: Id, first: u64, last: u64) -> Extent {
        let generation = self
            .shelf
            .extent(parent, None)
            .expect("extent")
            .expect("generation")
            .0;
        Extent {
            parent,
            generation,
            first,
            last,
        }
    }
}

pub struct Longest(pub std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Tokens for Longest {
    fn ends(&self, text: &str) -> Vec<usize> {
        self.see(text);
        Estimate.ends(text)
    }

    fn count(&self, text: &str) -> usize {
        self.see(text);
        Estimate.count(text)
    }

    fn prefix(&self, text: &str, budget: usize) -> usize {
        self.see(text);
        Estimate.prefix(text, budget)
    }
}

impl Longest {
    fn see(&self, text: &str) {
        self.0
            .fetch_max(text.len(), std::sync::atomic::Ordering::Relaxed);
    }
}
