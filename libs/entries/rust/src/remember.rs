use std::collections::BTreeSet;
use std::error::Error as StdError;
use std::fmt::{self, Write as _};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use bilbo_settings::fault::{self, Fault};
use bilbo_store::entries::{
    Capture, CaptureError, Captured, Entries, Generation, Head, Meta, RecordRange, Stamp,
    StoreError,
};
use bilbo_store::id::Id;
use bilbo_store::labels::{CaptureLabel, StoredLabels, Tag, Tags};
use bilbo_store::opaque;

use crate::exclude::{Rules, Verdict};
use crate::files::{At, Files, Node, at};
use crate::forget::{self, Forgotten};
use crate::kind::{Claim, Kind, Proposal};
use crate::tag::{self, Change};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    Pass,
    ByHand,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub target: PathBuf,
    pub kind: Option<String>,
    pub tags: Tagging,
    pub run: Run,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tagging {
    pub tags: BTreeSet<Tag>,
    pub cap: usize,
}

pub struct Plan<'k> {
    /// Canonical, or a file that is gone in a canonical folder.
    pub target: PathBuf,
    /// The kind that runs; `None` when no kind claimed files.
    pub kind: Option<&'k dyn Kind>,
    /// The entries it claimed.
    pub claims: Vec<Claim>,
    /// What the walk could not read.
    pub refused: Vec<(PathBuf, String)>,
    pub tags: Tagging,
    pub run: Run,
    pub labelled: Option<&'k forget::Labelled<'k>>,
    pub rules: &'k Rules,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    New(Id),
    Appended(Id),
    NewGeneration(Id),
    Unchanged(Id),
    Refused(String),
    Excluded(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub id: Id,
    pub from: CaptureLabel,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Met {
    Own { id: Id, bytes: u64 },
    Again { id: Id, bytes: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub outcome: Outcome,
    pub moved: Option<Moved>,
    pub carried: Option<Id>,
    pub withdrew: Option<Generation>,
    pub forgotten: Option<Met>,
    pub held_by: Option<CaptureLabel>,
    pub tagged: bool,
    pub recorded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub target: PathBuf,
    pub kind: Option<String>,
    /// 0 means nothing to keep.
    pub claimed: u64,
    pub items: Vec<Item>,
    pub records: u64,
    pub raw_bytes: u64,
    pub stored_bytes: u64,
    pub tagged: u64,
    pub left_in_recall: u64,
}

impl Output {
    #[must_use]
    pub fn unkept(plan: &Plan<'_>) -> Output {
        Output {
            target: plan.target.clone(),
            kind: plan.kind.map(|kind| kind.name().to_string()),
            claimed: 0,
            items: plan
                .refused
                .iter()
                .map(|(path, reason)| Item {
                    path: path.clone(),
                    // What a path rule names was never to be read, so not reading it is no fault.
                    outcome: match plan.rules.path(path) {
                        Verdict::Excluded(why) => Outcome::Excluded(why),
                        _ => Outcome::Refused(reason.clone()),
                    },
                    moved: None,
                    carried: None,
                    withdrew: None,
                    forgotten: None,
                    held_by: None,
                    tagged: false,
                    recorded: false,
                })
                .collect(),
            records: 0,
            raw_bytes: 0,
            stored_bytes: 0,
            tagged: 0,
            left_in_recall: 0,
        }
    }

    #[must_use]
    pub fn tally(&self) -> Tally {
        let mut tally = Tally::default();
        for item in &self.items {
            match item.outcome {
                Outcome::New(_) => tally.new += 1,
                Outcome::Appended(_) => tally.appended += 1,
                Outcome::NewGeneration(_) => tally.new_generation += 1,
                Outcome::Unchanged(_) => tally.unchanged += 1,
                Outcome::Refused(_) => tally.refused += 1,
                Outcome::Excluded(_) => {}
            }
        }
        tally
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub new: u64,
    pub appended: u64,
    pub new_generation: u64,
    pub unchanged: u64,
    pub refused: u64,
}

#[derive(Debug)]
pub enum Error {
    UnknownKind {
        name: String,
        known: Vec<String>,
    },
    SeveralKinds {
        target: PathBuf,
        names: Vec<String>,
    },
    Target {
        path: PathBuf,
        fault: Fault,
    },
    Store(StoreError),
    Forget(forget::Error),
    /// A pass would forget all a follow keeps, and keep none of it.
    Contradiction {
        rule: PathBuf,
        follow: PathBuf,
    },
}

pub fn plan<'k>(
    request: &Request,
    kinds: &'k [Box<dyn Kind>],
    rules: &'k Rules,
    files: &dyn Files,
) -> Result<Plan<'k>, Error> {
    let named = match &request.kind {
        Some(name) => {
            let kind = kinds
                .iter()
                .find(|kind| kind.name() == name)
                .ok_or_else(|| Error::UnknownKind {
                    name: name.clone(),
                    known: kinds.iter().map(|kind| kind.name().to_string()).collect(),
                })?;
            Some(&**kind)
        }
        None => None,
    };
    match files.canonical(&request.target) {
        Ok(target) => claim_under(
            target,
            named,
            kinds,
            rules,
            files,
            &request.tags,
            request.run,
        ),
        Err(error) => {
            if error.kind() == io::ErrorKind::NotFound
                && let Some(plan) = claim_gone(
                    &request.target,
                    named,
                    kinds,
                    rules,
                    files,
                    &request.tags,
                    request.run,
                )?
            {
                return Ok(plan);
            }
            Err(Error::Target {
                path: request.target.clone(),
                fault: Fault::new(error),
            })
        }
    }
}

/// A file that is gone may still be an entry a kind claims through another of its files.
fn claim_gone<'k>(
    target: &Path,
    named: Option<&'k dyn Kind>,
    kinds: &'k [Box<dyn Kind>],
    rules: &'k Rules,
    files: &dyn Files,
    tags: &Tagging,
    run: Run,
) -> Result<Option<Plan<'k>>, Error> {
    let Some(name) = target.file_name() else {
        return Ok(None);
    };
    let dir = target
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let Ok(folder) = files.canonical(dir) else {
        return Ok(None);
    };
    let plan = claim_under(folder.join(name), named, kinds, rules, files, tags, run)?;
    Ok((!plan.claims.is_empty()).then_some(plan))
}

fn claim_under<'k>(
    target: PathBuf,
    named: Option<&'k dyn Kind>,
    kinds: &'k [Box<dyn Kind>],
    rules: &'k Rules,
    files: &dyn Files,
    tags: &Tagging,
    run: Run,
) -> Result<Plan<'k>, Error> {
    if let Some(kind) = named {
        let claims = kind.claims(files, &target);
        return Ok(Plan {
            target,
            kind: Some(kind),
            claims: claims.entries,
            refused: claims.refused,
            tags: tags.clone(),
            run,
            labelled: None,
            rules,
        });
    }

    let mut claiming = Vec::new();
    let mut all_refused: Vec<(PathBuf, String)> = Vec::new();
    for kind in kinds {
        let claims = kind.claims(files, &target);
        for refusal in &claims.refused {
            if !all_refused.contains(refusal) {
                all_refused.push(refusal.clone());
            }
        }
        if !claims.entries.is_empty() {
            claiming.push((kind, claims));
        }
    }
    if claiming.len() > 1 {
        return Err(Error::SeveralKinds {
            target,
            names: claiming
                .iter()
                .map(|(kind, _)| kind.name().to_string())
                .collect(),
        });
    }
    let (kind, claimed, refused) = match claiming.pop() {
        Some((kind, claims)) => (Some(&**kind), claims.entries, claims.refused),
        None => (None, Vec::new(), all_refused),
    };
    Ok(Plan {
        target,
        kind,
        claims: claimed,
        refused,
        tags: tags.clone(),
        run,
        labelled: None,
        rules,
    })
}

/// At most what keeping an entry holds for each record beside its bytes: the end `split` gives and what `capture`
/// keeps while it packs them. A kind that bounds what it unpacks counts it for every record.
pub const RECORD_HELD: u64 = 64;

/// Git's racy-index rule: a stamp this fresh may hide a same-size write in the same tick, so none
/// is kept.
const RACY: Duration = Duration::from_secs(2);

fn racy(modified: SystemTime, taken: SystemTime) -> bool {
    !taken.duration_since(modified).is_ok_and(|age| age >= RACY)
}

enum Done {
    Kept {
        captured: Captured,
        adopted: u64,
        tagged: bool,
        recorded: bool,
    },
    Refused(String),
    Excluded(String),
}

pub fn keep(
    plan: &Plan<'_>,
    files: &dyn Files,
    entries: &mut dyn Entries,
) -> Result<Output, Error> {
    let mut output = Output::unkept(plan);
    keep_into(plan, files, entries, &mut output)?;
    Ok(output)
}

pub fn keep_into(
    plan: &Plan<'_>,
    files: &dyn Files,
    entries: &mut dyn Entries,
    output: &mut Output,
) -> Result<(), Error> {
    *output = Output::unkept(plan);
    let Some(kind) = plan.kind else {
        return Ok(());
    };
    output.claimed = u64::try_from(plan.claims.len()).unwrap_or(u64::MAX);
    let mut slot = None;
    for claim in &plan.claims {
        let named = plan.run == Run::ByHand
            && (plan.target == claim.label() || claim.files().contains(&plan.target));
        let (path, done, trail) = keep_file(kind, claim, plan, named, &mut slot, files, entries)?;
        output.stored_bytes += trail.moved.as_ref().map_or(0, |moved| moved.bytes);
        if let Some(Met::Again { bytes, .. }) = &trail.forgotten {
            output.stored_bytes += bytes;
        }
        let (mut was_tagged, mut recorded) = (false, false);
        let outcome = match done {
            Done::Refused(reason) => Outcome::Refused(reason),
            Done::Excluded(why) => {
                output.claimed = output.claimed.saturating_sub(1);
                Outcome::Excluded(why)
            }
            Done::Kept {
                captured,
                adopted,
                tagged,
                recorded: adopted_entry,
            } => {
                was_tagged = tagged;
                recorded = adopted_entry;
                output.stored_bytes += adopted;
                output.tagged += u64::from(tagged);
                let (outcome, kept) = match captured {
                    Captured::New(kept) => (Outcome::New(kept.id), Some(kept)),
                    Captured::Appended(kept) => (Outcome::Appended(kept.id), Some(kept)),
                    Captured::NewGeneration(kept) => (Outcome::NewGeneration(kept.id), Some(kept)),
                    Captured::Unchanged(id) => (Outcome::Unchanged(id), None),
                };
                if let Some(kept) = kept {
                    output.records += kept.records.count;
                    output.raw_bytes += kept.raw_bytes;
                    output.stored_bytes += kept.stored_bytes;
                }
                outcome
            }
        };
        output.items.push(Item {
            path,
            outcome,
            moved: trail.moved,
            carried: trail.carried,
            withdrew: None,
            forgotten: trail.forgotten,
            held_by: trail.held_by,
            tagged: was_tagged,
            recorded,
        });
    }
    Ok(())
}

#[derive(Default)]
struct Trail {
    moved: Option<Moved>,
    carried: Option<Id>,
    cap: Option<(PathBuf, String)>,
    forgotten: Option<Met>,
    held_by: Option<CaptureLabel>,
}

enum Step {
    Done(Done),
    Gone(Fault),
    NotAFile,
}

fn keep_file(
    kind: &dyn Kind,
    claim: &Claim,
    plan: &Plan<'_>,
    named: bool,
    slot: &mut Option<Vec<Forgotten>>,
    files: &dyn Files,
    entries: &mut dyn Entries,
) -> Result<(PathBuf, Done, Trail), Error> {
    let label_path = claim.label().to_path_buf();
    let mut trail = Trail::default();
    if let Verdict::Excluded(why) = plan.rules.claim(claim) {
        return Ok((label_path, Done::Excluded(why), trail));
    }
    let Some(label) = CaptureLabel::file(claim.label()) else {
        return Ok((
            label_path,
            Done::Refused("its path is not UTF-8".into()),
            trail,
        ));
    };
    let head = entries.by_capture(&label)?;
    if head.is_none() {
        listed(slot, entries)?;
    }
    let mut entry = Held {
        label: &label,
        head: head.as_ref(),
        tags: &plan.tags,
        forgotten: slot,
        named,
        labelled: plan.labelled,
        rules: plan.rules,
    };
    let mut last = None;
    let mut not_a_file = false;
    for _ in 0..2 {
        for file in claim.files() {
            match look(kind, claim, file, &mut entry, files, entries, &mut trail)? {
                Step::Done(done) => {
                    if matches!(done, Done::Refused(_))
                        && trail.moved.is_none()
                        && let Some((path, reason)) = trail.cap.take()
                    {
                        return Ok((path, Done::Refused(reason), trail));
                    }
                    return Ok((file.clone(), done, trail));
                }
                Step::Gone(error) => last = Some(error),
                Step::NotAFile => not_a_file = true,
            }
        }
        if not_a_file {
            break;
        }
    }
    if let Some((path, reason)) = trail.cap.take() {
        return Ok((path, Done::Refused(reason), trail));
    }
    let reason = match last {
        Some(fault) if !not_a_file => format!("cannot read: {fault}"),
        _ => "it is not a regular file".to_owned(),
    };
    Ok((label_path, Done::Refused(reason), trail))
}

struct Held<'a> {
    label: &'a CaptureLabel,
    head: Option<&'a Head>,
    tags: &'a Tagging,
    forgotten: &'a mut Option<Vec<Forgotten>>,
    named: bool,
    labelled: Option<&'a forget::Labelled<'a>>,
    rules: &'a Rules,
}

fn unchanged(entry: &Held<'_>, id: Id, entries: &mut dyn Entries) -> Result<Step, Error> {
    Ok(match declared(entry.tags, id, entries)? {
        Ok((tagged, bytes)) => Step::Done(Done::Kept {
            captured: Captured::Unchanged(id),
            adopted: bytes,
            tagged,
            recorded: false,
        }),
        Err(reason) => refused(reason),
    })
}

fn look(
    kind: &dyn Kind,
    claim: &Claim,
    file: &Path,
    entry: &mut Held<'_>,
    files: &dyn Files,
    entries: &mut dyn Entries,
    trail: &mut Trail,
) -> Result<Step, Error> {
    match files.node(file) {
        Ok(Node::File) => {}
        Ok(_) => return Ok(Step::NotAFile),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Step::Gone(Fault::new(error)));
        }
        Err(error) => {
            return Ok(refused(format!("cannot read: {}", fault::words(&error))));
        }
    }
    let stamp = match files.stamp(file) {
        Ok(stamp) => Some(stamp),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Step::Gone(Fault::new(error)));
        }
        Err(_) => None,
    };
    let taken = files.now();
    let mut first = match fits(entry.tags, entry.head.map(|head| head.id), entries)? {
        Ok(first) => first,
        Err(reason) => {
            if entry.head.is_some() {
                return Ok(refused(reason));
            }
            if trail.cap.is_none() {
                trail.cap = Some((file.to_path_buf(), reason));
            }
            Tags::default()
        }
    };
    if entry.head.is_none()
        && !entry.named
        && let Some(id) = unread_forgotten(entry.forgotten, entry.label, stamp, entries)?
    {
        return Ok(Step::Done(Done::Kept {
            captured: Captured::Unchanged(id),
            adopted: 0,
            tagged: false,
            recorded: false,
        }));
    }
    let same = stamped(entry.head, stamp);
    // A rule written since the file was kept can name a file its stamp would skip.
    if let Some(head) = same
        && !entry.rules.reads(kind)
    {
        return unchanged(entry, head.id, entries);
    }
    let bytes = match files.read(file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Step::Gone(Fault::new(error)));
        }
        Err(error) => {
            return Ok(refused(format!("cannot read: {}", fault::words(&error))));
        }
    };
    let bytes = match kind.unpack(file, bytes) {
        Ok(bytes) => bytes,
        Err(refusal) => return Ok(refused(refusal.to_string())),
    };
    let ends = match kind.split(&bytes) {
        Ok(ends) => ends,
        Err(refusal) => return Ok(refused(refusal.to_string())),
    };
    let Some(records) = bytes.get(..ends.last().copied().unwrap_or(0)) else {
        return Ok(refused("its records do not cover it".into()));
    };
    match entry.rules.document(kind, &bytes) {
        Verdict::Clear => {}
        Verdict::Excluded(why) => return Ok(Step::Done(Done::Excluded(why))),
        Verdict::Untold(why) => {
            // A note renamed and not judged must not be taken for gone at its old path.
            trail.carried = kind.propose(claim, records, &|_| None).id;
            let mut reason = format!("exclude cannot be judged: {why}");
            if let Some(head) = entry.head {
                let _ = write!(
                    reason,
                    "; to take the kept entry out now, run bilbo forget {}",
                    head.id
                );
            }
            return Ok(refused(reason));
        }
    }
    if let Some(head) = same {
        return unchanged(entry, head.id, entries);
    }
    let mut head = entry.head.copied();
    let proposal = if head.is_some() {
        Proposal {
            id: kind.propose(claim, records, &|_| None).id,
            id_label: None,
        }
    } else {
        let entries: &dyn Entries = entries;
        kind.propose(claim, records, &|other| kept(entries, other))
    };
    if kind.keeps_identity()
        && let Some(head) = head
        && let Some(id) = proposal.id
        && head.id != id
    {
        trail.carried = Some(id);
        return Ok(refused(format!(
            "this path was kept as entry {}, and the file now holds another one: give the new one a file of its own",
            head.id
        )));
    }
    let holder = match proposal.id {
        Some(id) if head.is_none_or(|head| head.id != id) => entries.meta(id)?,
        _ => None,
    };
    if head.is_none() {
        let read = Read {
            records,
            ends: &ends,
            holder: holder.as_ref(),
            stamp: stamp.filter(|stamp| !racy(stamp.modified, taken)),
        };
        match passed_over(kind, file, entry, &read, files, entries, trail)? {
            Some(Meet::Over(step)) => return Ok(step),
            Some(Meet::Back(forgotten)) => match back(&forgotten, entry, entries, trail)? {
                Ok((kept, tags)) => {
                    head = Some(kept);
                    first = tags;
                }
                Err(reason) => return Ok(refused(reason)),
            },
            None => {}
        }
    }
    if let Some(id) = proposal.id
        && head.is_none_or(|head| head.id != id)
        && let Some(holder) = holder
    {
        let by = holder.labels.capture.clone();
        if let Some(head) = head {
            trail.carried = Some(id);
            trail.held_by.clone_from(&by);
            return Ok(refused(format!(
                "{}, but this path was kept as entry {}",
                CaptureError::IdHeld { id, by },
                head.id
            )));
        }
        match moved(kind, holder, entry.label, file, files, entries, trail)? {
            Ok(kept) => head = Some(kept),
            Err(line) => return Ok(refused(line)),
        }
        first = match fits(entry.tags, head.map(|head| head.id), entries)? {
            Ok(first) => first,
            Err(reason) => return Ok(refused(reason)),
        };
    }
    if let Some((_, reason)) = &trail.cap {
        return Ok(refused(reason.clone()));
    }
    let input = Capture {
        label: entry.label,
        kind: kind.name(),
        id: if head.is_some() { None } else { proposal.id },
        id_label: if head.is_some() {
            None
        } else {
            proposal.id_label
        },
        stamp: stamp.filter(|stamp| !racy(stamp.modified, taken)),
        bytes: records,
        ends: &ends,
        tags: &first,
    };
    match entries.capture(&input) {
        Ok(captured) => {
            let (adopted, tagged, recorded) = match head {
                Some(head) => {
                    let adopted = adopt(kind, claim, records, head.id, entries)?;
                    match declared(entry.tags, head.id, entries)? {
                        Ok((tagged, bytes)) => (adopted + bytes, tagged, adopted > 0),
                        Err(reason) => return Ok(refused(reason)),
                    }
                }
                None => (
                    0,
                    matches!(captured, Captured::New(_)) && !entry.tags.tags.is_empty(),
                    false,
                ),
            };
            Ok(Step::Done(Done::Kept {
                captured,
                adopted,
                tagged,
                recorded,
            }))
        }
        Err(CaptureError::Store(error)) => Err(error.into()),
        Err(
            error @ (CaptureError::IdHeld { .. }
            | CaptureError::Records(_)
            | CaptureError::TooLarge),
        ) => {
            if let CaptureError::IdHeld { by, .. } = &error {
                trail.held_by.clone_from(by);
            }
            Ok(refused(error.to_string()))
        }
    }
}

struct Read<'a> {
    records: &'a [u8],
    ends: &'a [usize],
    holder: Option<&'a Meta>,
    stamp: Option<Stamp>,
}

fn listed<'l>(
    slot: &'l mut Option<Vec<Forgotten>>,
    entries: &dyn Entries,
) -> Result<&'l mut Vec<Forgotten>, Error> {
    if slot.is_none() {
        *slot = Some(forget::held(entries)?);
    }
    Ok(slot.get_or_insert_default())
}

/// The entry of a file that is as it was when bilbo kept it.
pub(crate) fn stamped(head: Option<&Head>, stamp: Option<Stamp>) -> Option<&Head> {
    head.filter(|head| stamp.is_some() && head.stamp == stamp)
}

/// The forgotten entry whose file is as it was, so it is not read back.
pub(crate) fn unread_forgotten(
    slot: &mut Option<Vec<Forgotten>>,
    label: &CaptureLabel,
    stamp: Option<Stamp>,
    entries: &dyn Entries,
) -> Result<Option<Id>, Error> {
    let Some(stamp) = stamp else {
        return Ok(None);
    };
    for forgotten in listed(slot, entries)?
        .iter()
        .filter(|forgotten| forgotten.had == *label)
    {
        if entries
            .by_capture(&forgotten.label())?
            .is_some_and(|head| forget::emptied(&head) && head.stamp == Some(stamp))
        {
            return Ok(Some(forgotten.id));
        }
    }
    Ok(None)
}

enum Meet {
    Over(Step),
    Back(Forgotten),
}

fn back(
    forgotten: &Forgotten,
    entry: &mut Held<'_>,
    entries: &mut dyn Entries,
    trail: &mut Trail,
) -> Result<Result<(Head, Tags), String>, Error> {
    let first = match fits(entry.tags, Some(forgotten.id), entries)? {
        Ok(first) => first,
        Err(reason) => {
            trail.cap = None;
            return Ok(Err(reason));
        }
    };
    let id = forgotten.id;
    let Some(meta) = entries.meta(id)? else {
        return Err(StoreError::Missing(format!("no entry {id}")).into());
    };
    let bytes = restore(
        id,
        meta,
        entry.label,
        entry.forgotten,
        entry.labelled,
        entries,
    )?;
    trail.forgotten = Some(Met::Again { id, bytes });
    trail.cap = None;
    listed(entry.forgotten, entries)?.retain(|listed| listed.id != id);
    match entries.by_capture(entry.label)? {
        Some(head) => Ok(Ok((head, first))),
        None => Err(StoreError::Missing(format!("no entry {id} under {}", entry.label)).into()),
    }
}

fn restore(
    id: Id,
    meta: Meta,
    label: &CaptureLabel,
    forgotten: &mut Option<Vec<Forgotten>>,
    labelled: Option<&forget::Labelled<'_>>,
    entries: &mut dyn Entries,
) -> Result<u64, Error> {
    let names = match labelled {
        Some(labelled) => {
            let former = listed(forgotten, &*entries)?;
            forget::give_back(entries, former, id, labelled)?
        }
        None => 0,
    };
    Ok(names
        + entries.set_meta(
            id,
            &Meta {
                labels: StoredLabels {
                    capture: Some(label.clone()),
                    ..meta.labels.clone()
                },
                ..meta
            },
        )?)
}

fn passed_over(
    kind: &dyn Kind,
    file: &Path,
    entry: &mut Held<'_>,
    read: &Read<'_>,
    files: &dyn Files,
    entries: &mut dyn Entries,
    trail: &mut Trail,
) -> Result<Option<Meet>, Error> {
    let label = entry.label;
    let list = listed(entry.forgotten, entries)?;
    let mut same = None;
    if let Some(holder) = read.holder {
        let id = holder.id;
        if let Some(capture) = &holder.labels.capture
            && let Some(forgotten) = Forgotten::read(id, capture)
        {
            if holder.kind != kind.name() {
                trail.cap = None;
                trail.held_by = Some(capture.clone());
                return Ok(Some(Meet::Over(refused(
                    CaptureError::IdHeld {
                        id,
                        by: Some(capture.clone()),
                    }
                    .to_string(),
                ))));
            }
            same = Some(forgotten);
        }
    } else {
        for forgotten in list.iter().filter(|forgotten| forgotten.had == *label) {
            let Ok(end) = usize::try_from(forgotten.held.end) else {
                continue;
            };
            if end == 0
                || !read.ends.contains(&end)
                || !forgotten.held.begins(read.records)
                || entries
                    .meta(forgotten.id)?
                    .is_none_or(|meta| meta.kind != kind.name())
            {
                continue;
            }
            same = Some(forgotten.clone());
            break;
        }
    }
    let Some(mut forgotten) = same else {
        return Ok(None);
    };
    if entry.named {
        return Ok(Some(Meet::Back(forgotten)));
    }
    let mut bytes = 0;
    let displaced = read.holder.cloned();
    if forgotten.had != *label
        && let Some(meta) = displaced
    {
        let probe = Meta {
            labels: StoredLabels {
                capture: Some(forgotten.had.clone()),
                ..meta.labels.clone()
            },
            ..meta.clone()
        };
        if gives_way(kind, &probe, file, files) {
            forgotten.had = label.clone();
            bytes = entries.set_meta(
                forgotten.id,
                &Meta {
                    labels: StoredLabels {
                        capture: Some(forgotten.label()),
                        ..meta.labels
                    },
                    ..meta
                },
            )?;
            if let Some(listed) = list.iter_mut().find(|listed| listed.id == forgotten.id) {
                listed.had = label.clone();
            }
        }
    }
    if forgotten.had == *label
        && entries
            .by_capture(&forgotten.label())?
            .as_ref()
            .is_some_and(forget::emptied)
    {
        let own = forgotten.label();
        match entries.capture(&Capture {
            label: &own,
            kind: kind.name(),
            id: None,
            id_label: None,
            stamp: read.stamp,
            bytes: &[],
            ends: &[],
            tags: &Tags::default(),
        }) {
            Ok(_) => {}
            Err(CaptureError::Store(error)) => return Err(error.into()),
            Err(error) => {
                trail.cap = None;
                return Ok(Some(Meet::Over(refused(error.to_string()))));
            }
        }
    }
    trail.cap = None;
    trail.forgotten = Some(Met::Own {
        id: forgotten.id,
        bytes,
    });
    Ok(Some(Meet::Over(Step::Done(Done::Kept {
        captured: Captured::Unchanged(forgotten.id),
        adopted: bytes,
        tagged: false,
        recorded: false,
    }))))
}

fn moved(
    kind: &dyn Kind,
    holder: Meta,
    label: &CaptureLabel,
    file: &Path,
    files: &dyn Files,
    entries: &mut dyn Entries,
    trail: &mut Trail,
) -> Result<Result<Head, String>, Error> {
    let id = holder.id;
    let by = holder.labels.capture.clone();
    let from = by.clone().filter(|_| gives_way(kind, &holder, file, files));
    let Some(from) = from else {
        trail.held_by.clone_from(&by);
        return Ok(Err(CaptureError::IdHeld { id, by }.to_string()));
    };
    let bytes = entries.set_meta(
        id,
        &Meta {
            labels: StoredLabels {
                capture: Some(label.clone()),
                ..holder.labels.clone()
            },
            ..holder
        },
    )?;
    trail.moved = Some(Moved { id, from, bytes });
    trail.cap = None;
    match entries.by_capture(label)? {
        Some(head) => Ok(Ok(head)),
        None => Err(StoreError::Missing(format!("no entry {id} under {label}")).into()),
    }
}

pub(crate) fn gives_way(kind: &dyn Kind, holder: &Meta, file: &Path, files: &dyn Files) -> bool {
    if holder.kind != kind.name() {
        return false;
    }
    let Some(old) = holder.labels.capture.as_ref().and_then(CaptureLabel::path) else {
        return false;
    };
    match at(files, old) {
        At::Nothing | At::NoFile => true,
        At::Elsewhere(canonical) if canonical == file => true,
        At::Unseen => false,
        At::File | At::Elsewhere(_) => {
            let Ok(bytes) = files.read(old) else {
                return false;
            };
            let Ok(bytes) = kind.unpack(old, bytes) else {
                return false;
            };
            let proposed = |bytes: &[u8]| {
                kind.propose(&Claim::file(old.to_path_buf()), bytes, &|_| None)
                    .id
            };
            let Ok(ends) = kind.split(&bytes) else {
                return kind.keeps_identity() && proposed(&bytes).is_some_and(|id| id != holder.id);
            };
            bytes
                .get(..ends.last().copied().unwrap_or(0))
                .is_some_and(|records| proposed(records) != Some(holder.id))
        }
    }
}

fn refused(reason: String) -> Step {
    Step::Done(Done::Refused(reason))
}

fn full(tags: &Tagging) -> String {
    format!(
        "its entry would carry more than tag.cap tags ({})",
        tags.cap
    )
}

fn first_tags(tags: &Tagging) -> Result<Tags, String> {
    if tags.tags.is_empty() {
        return Ok(Tags::default());
    }
    let none = BTreeSet::new();
    let change = Change::Person {
        add: &tags.tags,
        remove: &none,
    };
    tag::apply(&Tags::default(), &change, tags.cap)
        .map(|applied| applied.tags)
        .map_err(|tag::Full| full(tags))
}

fn fits(
    tags: &Tagging,
    id: Option<Id>,
    entries: &dyn Entries,
) -> Result<Result<Tags, String>, Error> {
    let Some(id) = id else {
        return Ok(first_tags(tags));
    };
    if tags.tags.is_empty() {
        return Ok(Ok(Tags::default()));
    }
    let held = entries
        .meta(id)?
        .map(|meta| meta.labels.tags)
        .unwrap_or_default();
    let none = BTreeSet::new();
    let change = Change::Person {
        add: &tags.tags,
        remove: &none,
    };
    Ok(match tag::apply(&held, &change, tags.cap) {
        Ok(_) => Ok(Tags::default()),
        Err(tag::Full) => Err(full(tags)),
    })
}

fn declared(
    tags: &Tagging,
    id: Id,
    entries: &mut dyn Entries,
) -> Result<Result<(bool, u64), String>, Error> {
    if tags.tags.is_empty() {
        return Ok(Ok((false, 0)));
    }
    let none = BTreeSet::new();
    let change = Change::Person {
        add: &tags.tags,
        remove: &none,
    };
    match tag::declare(id, &change, tags.cap, entries) {
        Ok(declared) => Ok(Ok((declared.wrote, declared.bytes))),
        Err(tag::Error::Full(_)) => Ok(Err(full(tags))),
        Err(tag::Error::Gone(id)) => Err(StoreError::Missing(format!("no entry {id}")).into()),
        Err(tag::Error::Store(error)) => Err(error.into()),
    }
}

fn adopt(
    kind: &dyn Kind,
    claim: &Claim,
    records: &[u8],
    id: Id,
    entries: &mut dyn Entries,
) -> Result<u64, Error> {
    let Some(meta) = entries.meta(id)?.filter(|meta| meta.labels.id.is_none()) else {
        return Ok(0);
    };
    let found = {
        let entries: &dyn Entries = entries;
        kind.propose(claim, records, &|other| kept(entries, other))
            .id_label
            .filter(|found| *found != id)
    };
    let Some(found) = found else {
        return Ok(0);
    };
    Ok(entries.set_meta(
        id,
        &Meta {
            labels: StoredLabels {
                id: Some(found),
                ..meta.labels
            },
            ..meta
        },
    )?)
}

pub struct Written<'a> {
    pub kind: &'a str,
    pub label: &'a CaptureLabel,
    pub id: Id,
    pub record: &'a [u8],
    pub tags: &'a Tagging,
}

#[derive(Debug)]
pub enum WrittenAnswer {
    Kept {
        id: Id,
        records: u64,
        raw_bytes: u64,
        stored_bytes: u64,
        tagged: bool,
    },
    Refused(String),
    BeforeCapture(StoreError),
    AtCapture {
        id: Id,
        error: Attempt,
    },
}

#[derive(Debug)]
pub enum Attempt {
    Store(StoreError),
    NoNewEntry,
}

impl StdError for Attempt {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            Self::NoNewEntry => None,
        }
    }
}

impl fmt::Display for Attempt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => write!(f, "{error}"),
            Self::NoNewEntry => f.write_str("the store did not make a new entry for the note"),
        }
    }
}

pub fn keep_written(entries: &mut dyn Entries, written: &Written<'_>) -> WrittenAnswer {
    let first = match first_tags(written.tags) {
        Ok(first) => first,
        Err(reason) => return WrittenAnswer::Refused(reason),
    };
    if opaque::filter(written.record).as_ref() != written.record {
        return WrittenAnswer::Refused(
            "the store would keep only a placeholder for its text, which it takes for encoded data"
                .to_owned(),
        );
    }
    match entries.by_capture(written.label) {
        Ok(None) => {}
        Ok(Some(_)) => {
            return WrittenAnswer::Refused(format!(
                "its id {} is taken by another entry",
                written.id
            ));
        }
        Err(error) => return WrittenAnswer::BeforeCapture(error),
    }
    let input = Capture {
        label: written.label,
        kind: written.kind,
        id: Some(written.id),
        id_label: None,
        stamp: None,
        bytes: written.record,
        ends: &[written.record.len()],
        tags: &first,
    };
    match entries.capture(&input) {
        Ok(Captured::New(kept)) => WrittenAnswer::Kept {
            id: kept.id,
            records: kept.records.count,
            raw_bytes: kept.raw_bytes,
            stored_bytes: kept.stored_bytes,
            tagged: !written.tags.tags.is_empty(),
        },
        Ok(_) => WrittenAnswer::AtCapture {
            id: written.id,
            error: Attempt::NoNewEntry,
        },
        Err(CaptureError::Store(error)) => WrittenAnswer::AtCapture {
            id: written.id,
            error: Attempt::Store(error),
        },
        Err(error) => WrittenAnswer::Refused(error.to_string()),
    }
}

pub type Text<'a> = dyn Fn(Id, Option<&[u8]>) -> Vec<u8> + 'a;

pub struct Made<'a> {
    pub kind: &'a dyn Kind,
    pub label: &'a CaptureLabel,
    pub id: Id,
    pub tags: &'a Tagging,
    pub text: &'a Text<'a>,
    pub labelled: Option<&'a forget::Labelled<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    New,
    Appended,
    NewGeneration,
    Unchanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Before {
    pub generation: Generation,
    pub held_records: bool,
}

#[derive(Debug)]
pub enum MadeAnswer {
    Kept {
        id: Id,
        word: Word,
        before: Option<Before>,
        records: u64,
        raw_bytes: u64,
        stored_bytes: u64,
        tagged: bool,
        taken_back: bool,
    },
    Refused(String),
    BeforeCapture(Error),
    AtCapture {
        id: Id,
        error: StoreError,
    },
    AtTags {
        id: Id,
        error: Error,
    },
}

pub fn keep_made(entries: &mut dyn Entries, made: &Made<'_>) -> MadeAnswer {
    match make(entries, made) {
        Ok(answer) => answer,
        Err(error) => MadeAnswer::BeforeCapture(error),
    }
}

fn make(entries: &mut dyn Entries, made: &Made<'_>) -> Result<MadeAnswer, Error> {
    let mut slot = None;
    let mut taken_back = false;
    let mut existing = entries.by_capture(made.label)?.map(|head| (head.id, head));
    let mut forgotten = None;
    if existing.is_none() {
        let mut candidates = listed(&mut slot, &*entries)?
            .iter()
            .filter(|candidate| candidate.had == *made.label)
            .cloned()
            .collect::<Vec<_>>();
        candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.id));
        for candidate in candidates {
            let Some(meta) = entries.meta(candidate.id)? else {
                continue;
            };
            if meta.kind != made.kind.name() {
                continue;
            }
            let Some(head) = entries.by_capture(&candidate.label())? else {
                return Err(StoreError::Missing(format!("no entry {}", candidate.id)).into());
            };
            existing = Some((candidate.id, head));
            forgotten = Some(meta);
            break;
        }
    }
    let first = match fits(made.tags, existing.map(|(id, _)| id), entries)? {
        Ok(first) => first,
        Err(reason) => return Ok(MadeAnswer::Refused(reason)),
    };
    let earlier = match existing {
        Some((id, head)) if head.records > 0 => Some(
            entries
                .read(
                    id,
                    head.generation,
                    RecordRange {
                        first: 1,
                        count: head.records,
                    },
                )?
                .concat(),
        ),
        _ => None,
    };
    let id = existing.map_or(made.id, |(id, _)| id);
    let bytes = (made.text)(id, earlier.as_deref());
    let ends = match made.kind.split(&bytes) {
        Ok(ends) => ends,
        Err(refusal) => return Ok(MadeAnswer::Refused(refusal.to_string())),
    };
    let rising = ends
        .iter()
        .scan(0, |before, end| {
            let rises = *end > *before;
            *before = *end;
            Some(rises)
        })
        .all(|rises| rises);
    if ends.last() != Some(&bytes.len()) || !rising {
        return Ok(MadeAnswer::Refused(
            "its records do not cover it".to_owned(),
        ));
    }
    let mut start = 0;
    for (line, end) in ends.iter().enumerate() {
        let record = &bytes[start..*end];
        if opaque::filter(record).as_ref() != record {
            return Ok(MadeAnswer::Refused(format!(
                "the store would keep only a placeholder for line {} of its text, which it takes for encoded data",
                line + 1
            )));
        }
        start = *end;
    }
    let mut stored_bytes = 0;
    if let Some(meta) = forgotten {
        stored_bytes += restore(id, meta, made.label, &mut slot, made.labelled, entries)?;
        listed(&mut slot, &*entries)?.retain(|listed| listed.id != id);
        taken_back = true;
        let Some(head) = entries.by_capture(made.label)? else {
            return Err(StoreError::Missing(format!("no entry {id} under {}", made.label)).into());
        };
        existing = Some((id, head));
    }
    let input = Capture {
        label: made.label,
        kind: made.kind.name(),
        id: if existing.is_some() {
            None
        } else {
            Some(made.id)
        },
        id_label: None,
        stamp: None,
        bytes: &bytes,
        ends: &ends,
        tags: &first,
    };
    let captured = match entries.capture(&input) {
        Ok(captured) => captured,
        Err(CaptureError::Store(error)) => return Ok(MadeAnswer::AtCapture { id, error }),
        Err(error) => return Ok(MadeAnswer::Refused(error.to_string())),
    };
    let (word, kept) = match captured {
        Captured::New(kept) => (Word::New, Some(kept)),
        Captured::Appended(kept) => (Word::Appended, Some(kept)),
        Captured::NewGeneration(kept) => (Word::NewGeneration, Some(kept)),
        Captured::Unchanged(_) => (Word::Unchanged, None),
    };
    let mut tagged = existing.is_none() && !made.tags.tags.is_empty();
    if existing.is_some() {
        match declared(made.tags, id, entries) {
            Ok(Ok((wrote, bytes))) => {
                tagged = wrote;
                stored_bytes += bytes;
            }
            Ok(Err(reason)) => return Ok(MadeAnswer::Refused(reason)),
            Err(error) => return Ok(MadeAnswer::AtTags { id, error }),
        }
    }
    if let Some(kept) = kept {
        stored_bytes += kept.stored_bytes;
    }
    Ok(MadeAnswer::Kept {
        id,
        word,
        before: existing.map(|(_, head)| Before {
            generation: head.generation,
            held_records: head.records > 0,
        }),
        records: kept.map_or(0, |kept| kept.records.count),
        raw_bytes: kept.map_or(0, |kept| kept.raw_bytes),
        stored_bytes,
        tagged,
        taken_back,
    })
}

/// A failed lookup gives no id: the capture that follows reads the same catalog and reports it.
fn kept(entries: &dyn Entries, path: &Path) -> Option<Id> {
    let label = CaptureLabel::file(path)?;
    entries
        .by_capture(&label)
        .ok()
        .flatten()
        .map(|head| head.id)
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKind { name, known } => {
                write!(f, "unknown kind '{name}'; kinds: {}", known.join(", "))
            }
            Self::SeveralKinds { target, names } => write!(
                f,
                "several kinds claim files under {}: {}; choose one with --kind",
                target.display(),
                list(names)
            ),
            Self::Target { path, fault } => {
                write!(f, "cannot read {}: {fault}", path.display())
            }
            Self::Store(error) => write!(f, "{error}"),
            Self::Forget(error) => write!(f, "{error}"),
            Self::Contradiction { rule, follow } => write!(
                f,
                "exclude names the path {}, which is or holds the followed {}: take one of the two out of the config",
                rule.display(),
                follow.display()
            ),
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Target { fault, .. } => Some(fault),
            Self::Store(error) => Some(error),
            Self::Forget(error) => Some(error),
            Self::UnknownKind { .. } | Self::SeveralKinds { .. } | Self::Contradiction { .. } => {
                None
            }
        }
    }
}

impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<forget::Error> for Error {
    fn from(error: forget::Error) -> Self {
        Self::Forget(error)
    }
}

fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use crate::exclude;
    use std::io;
    use std::path::{Path, PathBuf};

    use bilbo_settings::fault::Fault;
    use bilbo_store::entries::StoreError;

    use super::{Error, Output, Plan, Request, Tagging, plan};
    use crate::fake::Suffix;
    use crate::files::{Files, Memory};
    use crate::kind::{Claim, Claims, Kind, Proposal, Refusal};

    fn registry(kinds: Vec<Suffix>) -> Vec<Box<dyn Kind>> {
        kinds
            .into_iter()
            .map(|kind| Box::new(kind) as Box<dyn Kind>)
            .collect()
    }

    fn request(target: &str, kind: Option<&str>) -> Request {
        Request {
            target: PathBuf::from(target),
            kind: kind.map(str::to_string),
            tags: Tagging::default(),
            run: crate::remember::Run::ByHand,
        }
    }

    fn tree() -> Memory {
        Memory::new()
            .file("/t/a.one", "a")
            .file("/t/sub/b.one", "b")
            .file("/t/c.two", "c")
            .file("/t/d.txt", "d")
    }

    struct Resolving {
        files: Memory,
        from: PathBuf,
        to: PathBuf,
    }

    impl Resolving {
        fn new(files: Memory, from: &str, to: &str) -> Resolving {
            Resolving {
                files,
                from: PathBuf::from(from),
                to: PathBuf::from(to),
            }
        }
    }

    impl Files for Resolving {
        fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
            if path == self.from {
                Ok(self.to.clone())
            } else {
                self.files.canonical(path)
            }
        }
        fn node(&self, path: &Path) -> io::Result<crate::files::Node> {
            self.files.node(path)
        }
        fn list(&self, folder: &Path) -> io::Result<Vec<std::ffi::OsString>> {
            self.files.list(folder)
        }
        fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
            self.files.read(path)
        }
        fn stamp(&self, path: &Path) -> io::Result<bilbo_store::entries::Stamp> {
            self.files.stamp(path)
        }
    }

    fn labels(plan: &Plan<'_>) -> Vec<PathBuf> {
        plan.claims
            .iter()
            .map(|claim| claim.label().to_path_buf())
            .collect()
    }

    fn running<'a>(plan: &'a Plan<'_>) -> Option<&'a str> {
        plan.kind.map(Kind::name)
    }

    #[test]
    fn detection_runs_the_one_kind_that_claims_files() {
        let kinds = registry(vec![Suffix::new("one", ".one"), Suffix::new("two", ".two")]);
        let plan = plan(&request("/t/sub", None), &kinds, &exclude::NONE, &tree()).expect("plan");
        assert_eq!(running(&plan), Some("one"));
        assert_eq!(labels(&plan), vec![PathBuf::from("/t/sub/b.one")]);
        assert_eq!(plan.target, PathBuf::from("/t/sub"));
    }

    #[test]
    fn detection_with_no_claiming_kind_has_nothing_to_keep() {
        let mut one = Suffix::new("one", ".one");
        one.refused
            .push((PathBuf::from("/t/x"), "cannot read".into()));
        let mut two = Suffix::new("two", ".two");
        two.refused
            .push((PathBuf::from("/t/x"), "cannot read".into()));
        two.refused
            .push((PathBuf::from("/t/y"), "cannot read".into()));
        let kinds = registry(vec![one, two]);
        let plan = plan(&request("/t/d.txt", None), &kinds, &exclude::NONE, &tree()).expect("plan");
        assert!(plan.kind.is_none());
        assert!(plan.claims.is_empty());
        assert_eq!(
            plan.refused,
            vec![
                (PathBuf::from("/t/x"), "cannot read".to_string()),
                (PathBuf::from("/t/y"), "cannot read".to_string()),
            ]
        );
        let output = Output::unkept(&plan);
        assert_eq!(output.claimed, 0);
        assert_eq!(output.kind, None);
    }

    #[test]
    fn detection_with_several_claiming_kinds_names_them() {
        let kinds = registry(vec![
            Suffix::new("one", ".one"),
            Suffix::new("none", ".none"),
            Suffix::new("two", ".two"),
        ]);
        let error = plan(&request("/t", None), &kinds, &exclude::NONE, &tree())
            .err()
            .expect("several kinds claim files");
        assert_eq!(
            error.to_string(),
            "several kinds claim files under /t: one and two; choose one with --kind"
        );
    }

    #[test]
    fn only_the_running_kinds_refusals_are_kept_when_one_kind_claims() {
        let mut quiet = Suffix::new("two", ".two");
        quiet.refused = vec![(PathBuf::from("/t/locked"), "denied".to_owned())];
        let mut running_kind = Suffix::new("one", ".one");
        running_kind.refused = vec![(PathBuf::from("/t/other"), "unreadable".to_owned())];
        let kinds = registry(vec![running_kind, quiet]);
        let files = Memory::new().file("/t/a.one", "x");
        let plan = plan(&request("/t", None), &kinds, &exclude::NONE, &files).expect("plan");
        assert_eq!(running(&plan), Some("one"));
        assert_eq!(
            plan.refused,
            vec![(PathBuf::from("/t/other"), "unreadable".to_owned())]
        );

        let none = Memory::new().file("/t/a.txt", "x");
        let plan = self::plan(&request("/t", None), &kinds, &exclude::NONE, &none).expect("plan");
        assert_eq!(plan.refused.len(), 2);
    }

    #[test]
    fn a_named_kind_runs_alone_even_when_others_claim() {
        let kinds = registry(vec![Suffix::new("one", ".one"), Suffix::new("two", ".two")]);
        let plan =
            plan(&request("/t", Some("two")), &kinds, &exclude::NONE, &tree()).expect("plan");
        assert_eq!(running(&plan), Some("two"));
        assert_eq!(labels(&plan), vec![PathBuf::from("/t/c.two")]);

        let empty = self::plan(
            &request("/t/d.txt", Some("two")),
            &kinds,
            &exclude::NONE,
            &tree(),
        )
        .expect("plan");
        assert_eq!(running(&empty), Some("two"));
        assert!(empty.claims.is_empty());
    }

    #[test]
    fn an_unknown_kind_names_the_known_ones() {
        let kinds = registry(vec![Suffix::new("one", ".one"), Suffix::new("two", ".two")]);
        let error = plan(
            &request("/nowhere", Some("pdf")),
            &kinds,
            &exclude::NONE,
            &tree(),
        )
        .err()
        .expect("unknown kind");
        assert_eq!(error.to_string(), "unknown kind 'pdf'; kinds: one, two");
    }

    #[test]
    fn a_target_that_cannot_be_read_is_an_error() {
        let kinds = registry(vec![Suffix::new("one", ".one")]);
        let error = plan(&request("/nowhere", None), &kinds, &exclude::NONE, &tree())
            .err()
            .expect("missing target");
        assert!(matches!(&error, Error::Target { path, .. } if path == Path::new("/nowhere")));
    }

    #[test]
    fn kinds_see_the_canonical_target() {
        let kinds = registry(vec![Suffix::new("one", ".one")]);
        let plan = plan(
            &request("/link", None),
            &kinds,
            &exclude::NONE,
            &Resolving::new(tree(), "/link", "/t/sub"),
        )
        .expect("plan");
        assert_eq!(plan.target, PathBuf::from("/t/sub"));
        assert_eq!(labels(&plan), vec![PathBuf::from("/t/sub/b.one")]);
    }

    #[test]
    fn a_bare_name_that_is_gone_is_looked_for_in_the_current_folder() {
        struct Anything;
        impl Kind for Anything {
            fn name(&self) -> &'static str {
                "anything"
            }
            fn claims(&self, _: &dyn Files, target: &Path) -> Claims {
                Claims {
                    entries: vec![Claim::file(target.to_path_buf())],
                    refused: Vec::new(),
                }
            }
            fn split(&self, _: &[u8]) -> Result<Vec<usize>, Refusal> {
                Ok(Vec::new())
            }
            fn propose(
                &self,
                _: &Claim,
                _: &[u8],
                _: &dyn Fn(&Path) -> Option<bilbo_store::id::Id>,
            ) -> Proposal {
                Proposal::default()
            }
        }
        let kinds: Vec<Box<dyn Kind>> = vec![Box::new(Anything)];
        let plan = plan(
            &request("gone.one", None),
            &kinds,
            &exclude::NONE,
            &Resolving::new(tree(), ".", "/t"),
        )
        .expect("plan");
        assert_eq!(plan.target, PathBuf::from("/t/gone.one"));
        assert_eq!(labels(&plan), vec![PathBuf::from("/t/gone.one")]);
    }

    #[test]
    fn the_use_case_errors_say_what_went_wrong() {
        let names = |names: &[&str]| names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>();
        let several = |list: &[&str]| {
            Error::SeveralKinds {
                target: PathBuf::from("/t"),
                names: names(list),
            }
            .to_string()
        };
        assert_eq!(
            Error::UnknownKind {
                name: "pdf".into(),
                known: names(&["markdown", "jsonl"]),
            }
            .to_string(),
            "unknown kind 'pdf'; kinds: markdown, jsonl"
        );
        assert_eq!(
            several(&["a", "b"]),
            "several kinds claim files under /t: a and b; choose one with --kind"
        );
        assert_eq!(
            several(&["a", "b", "c"]),
            "several kinds claim files under /t: a, b and c; choose one with --kind"
        );
        assert_eq!(
            Error::Target {
                path: PathBuf::from("/t/x"),
                fault: Fault::new(io::Error::from_raw_os_error(2)),
            }
            .to_string(),
            "cannot read /t/x: no such file or folder"
        );
        assert_eq!(
            Error::from(StoreError::ReadOnly).to_string(),
            "the store is open read-only"
        );
    }
}
