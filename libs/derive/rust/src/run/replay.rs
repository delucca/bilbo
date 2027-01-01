use std::fmt;

use bilbo_entries::forget;
use bilbo_entries::tag as entry_tag;
use bilbo_store::entries::{Capture, Captured, Entries};
use bilbo_store::id::Id;
use bilbo_store::labels::{CaptureLabel, Tags};
use bilbo_store::opaque;

use super::Interrupted;
use crate::plan::{self, Error};

use crate::spool::{self, Block, Spool};
use crate::summary::asked::Asked as SummaryAsked;
use crate::summary::{self, block::Form};
use crate::tags::{self, asked::Asked as TagsAsked};
use crate::view::Format;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Replayed {
    pub captured: u64,
    pub notes: u64,
    pub tagged: u64,
    pub tagged_ids: Vec<Id>,
    pub summarised: u64,
    pub retired: u64,
    pub found: u64,
    pub notices: Vec<String>,
}

impl Replayed {
    #[must_use]
    pub fn written(&self) -> u64 {
        self.captured + self.tagged + self.summarised + self.retired + self.found
    }
}

/// What a replay goes by when it writes what was kept.
pub struct Keeping<'a> {
    pub format: &'a Format<'a>,
    /// The tags an entry may carry.
    pub cap: usize,
    pub excluded: &'a plan::Excluded<'a>,
}

impl fmt::Debug for Keeping<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keeping").finish_non_exhaustive()
    }
}

struct Waiting<'a> {
    pub spool: &'a mut dyn Spool,
    pub summary_spool: &'a mut dyn Spool,
    pub asked: &'a mut dyn TagsAsked,
    pub summarised: &'a mut dyn SummaryAsked,
}

pub fn replay(
    entries: &mut dyn Entries,
    spool: &mut dyn Spool,
    summary_spool: &mut dyn Spool,
    keeping: &Keeping<'_>,
    asked: &mut dyn TagsAsked,
    summarised: &mut dyn SummaryAsked,
) -> Result<Replayed, Box<Interrupted>> {
    let mut replayed = Replayed::default();
    let mut waiting = Waiting {
        spool,
        summary_spool,
        asked,
        summarised,
    };
    match replay_into(entries, &mut waiting, keeping, &mut replayed) {
        Ok(()) => Ok(replayed),
        Err(error) => Err(Box::new(Interrupted { error, replayed })),
    }
}

fn replay_into(
    entries: &mut dyn Entries,
    waiting: &mut Waiting<'_>,
    keeping: &Keeping<'_>,
    replayed: &mut Replayed,
) -> Result<(), Error> {
    let Keeping {
        format,
        cap,
        excluded,
    } = *keeping;
    let mut blocks: Vec<(String, Block)> = Vec::new();
    let mut tagged: Vec<(String, tags::block::Block)> = Vec::new();
    let mut unreadable: Vec<String> = Vec::new();
    for (name, bytes) in waiting.spool.list()? {
        match spool::read(&bytes) {
            Ok(block) => blocks.push((name, block)),
            Err(_) => match tags::block::read(&bytes) {
                Ok(block) => tagged.push((name, block)),
                Err(_) => unreadable.push(name),
            },
        }
    }
    let mut summaries: Vec<(String, summary::block::Block)> = Vec::new();
    let mut unreadable_summaries: Vec<String> = Vec::new();
    for (name, bytes) in waiting.summary_spool.list()? {
        match summary::block::read(&bytes) {
            Ok(block) => summaries.push((name, block)),
            Err(_) => unreadable_summaries.push(name),
        }
    }
    let mut parents: Vec<Id> = Vec::new();
    for parent in blocks
        .iter()
        .map(|(_, block)| block.parent)
        .chain(tagged.iter().map(|(_, block)| block.entry))
        .chain(summaries.iter().map(|(_, block)| block.entry))
    {
        if !parents.contains(&parent) {
            parents.push(parent);
        }
    }
    let mut had: Option<Vec<forget::Forgotten>> = None;
    for parent in parents {
        let held_parent = plan::Parent::of(&*entries, parent)?;
        let mine: Vec<&(String, Block)> = blocks
            .iter()
            .filter(|(_, block)| block.parent == parent)
            .collect();
        let mut ours: Vec<&(String, tags::block::Block)> = tagged
            .iter()
            .filter(|(_, block)| block.entry == parent)
            .collect();
        let mut kept: Vec<&(String, summary::block::Block)> = summaries
            .iter()
            .filter(|(_, block)| block.entry == parent)
            .collect();
        let forgotten = held_parent.as_ref().is_some_and(|held| held.forgotten);
        let left_out = !forgotten && held_parent.is_some() && excluded(&*entries, parent)?;
        // Why nothing kept for this parent is written.
        let gone = match (forgotten, left_out) {
            (true, _) => Some("it was forgotten"),
            (_, true) => Some("exclude leaves it out"),
            _ => None,
        };
        let mut from = 0;
        while from < mine.len() {
            let start = &mine[from].1;
            let same = |block: &Block| {
                block.generation_before == start.generation_before
                    && block.records_before == start.records_before
                    && block.opens == start.opens
            };
            let to = mine[from..]
                .iter()
                .position(|(_, block)| !same(block))
                .map_or(mine.len(), |at| from + at);
            let group = &mine[from..to];
            let mut live: Vec<&(String, Block)> = group.to_vec();
            if let Some(why) = gone {
                replayed
                    .notices
                    .push(format!("dropped a run kept for {parent}: {why}"));
                live.clear();
            } else if held_parent.is_some() && given_up(entries, &mut had, &plan::label(parent))? {
                replayed.notices.push(format!(
                    "dropped a run kept for {parent}: its notes were forgotten"
                ));
                live.clear();
            } else if let Some(current) = &held_parent {
                let before = live.len();
                live.retain(|(_, block)| block.generation == current.generation);
                for _ in live.len()..before {
                    replayed.notices.push(format!(
                        "dropped a run kept for {parent}: the entry changed since it was asked"
                    ));
                }
            }
            let outcome = if live.is_empty() {
                Group::Held
            } else {
                replay_group(entries, format, &live)?
            };
            match outcome {
                Group::Captured(notes) => {
                    replayed.captured += 1;
                    replayed.notes += notes;
                }
                Group::Held => {}
                Group::Moved => {
                    replayed.notices.push(format!(
                        "dropped a run kept for {parent}: the store holds other notes for it now"
                    ));
                    for (name, _) in std::mem::take(&mut ours) {
                        waiting.spool.remove(name)?;
                        replayed.notices.push(format!(
                            "dropped the tags kept for {parent}: its notes changed since they were asked"
                        ));
                    }
                    for (name, _) in std::mem::take(&mut kept) {
                        waiting.summary_spool.remove(name)?;
                        replayed.notices.push(format!(
                            "dropped the summary kept for {parent}: its notes changed since it was asked"
                        ));
                    }
                }
            }
            for (name, _) in group {
                waiting.spool.remove(name)?;
            }
            from = to;
        }
        for (name, block) in ours {
            if let Some(why) = gone {
                replayed
                    .notices
                    .push(format!("dropped the tags kept for {parent}: {why}"));
            } else {
                replay_tags(entries, format, &mut *waiting.asked, cap, block, replayed)?;
            }
            waiting.spool.remove(name)?;
        }
        for (name, block) in kept {
            if let Some(why) = gone {
                replayed
                    .notices
                    .push(format!("dropped the summary kept for {parent}: {why}"));
            } else if held_parent.is_some() && given_up(entries, &mut had, &summary::label(parent))?
            {
                replayed.notices.push(format!(
                    "dropped the summary kept for {parent}: its summary was forgotten"
                ));
            } else {
                replay_summary(entries, format, &mut *waiting.summarised, block, replayed)?;
            }
            waiting.summary_spool.remove(name)?;
        }
    }
    for name in unreadable {
        waiting.spool.remove(&name)?;
        replayed
            .notices
            .push(format!("dropped a spool file bilbo cannot read: {name}"));
    }
    for name in unreadable_summaries {
        waiting.summary_spool.remove(&name)?;
        replayed
            .notices
            .push(format!("dropped a spool file bilbo cannot read: {name}"));
    }
    Ok(())
}

fn given_up(
    entries: &dyn Entries,
    had: &mut Option<Vec<forget::Forgotten>>,
    label: &CaptureLabel,
) -> Result<bool, Error> {
    let former = match had {
        Some(former) => former,
        None => had.insert(forget::held(entries)?),
    };
    Ok(forget::given_up_by_lookup(entries, former, label)?)
}

fn append_summary(entries: &mut dyn Entries, id: Id, line: &str) -> Result<(), Error> {
    let label = summary::label(id);
    let mut records = match entries.by_capture(&label)?.filter(|head| head.records > 0) {
        Some(head) => plan::records_of(&*entries, &head)?,
        None => Vec::new(),
    };
    records.push(opaque::filter(line.as_bytes()).into_owned());
    let mut bytes = Vec::new();
    let mut ends = Vec::new();
    for record in &records {
        bytes.extend_from_slice(record);
        bytes.push(b'\n');
        ends.push(bytes.len());
    }
    entries.capture(&Capture {
        label: &label,
        kind: summary::KIND,
        id: None,
        id_label: None,
        stamp: None,
        bytes: &bytes,
        ends: &ends,
        tags: &Tags::default(),
    })?;
    Ok(())
}

fn holds(record: &summary::record::Summary, block: &summary::block::Block) -> bool {
    record.text == block.text
        && record.instruction == block.instruction
        && record.provider == block.provider
        && record.model == block.model
        && record.answered == block.answered
        && record.made == block.made
        && record.entry == block.entry
        && record.generation == block.about.generation
        && record.records == block.about.records
        && record.content == block.about.content
        && record.notes.map(|notes| notes.digest) == block.about.notes
        && record.sent == block.sent
        && record.tokens_in == block.tokens_in
        && record.tokens_out == block.tokens_out
}

fn replay_summary(
    entries: &mut dyn Entries,
    format: &Format<'_>,
    summarised: &mut dyn SummaryAsked,
    block: &summary::block::Block,
    replayed: &mut Replayed,
) -> Result<(), Error> {
    let id = block.entry;
    let drop = |replayed: &mut Replayed, why: &str| {
        replayed
            .notices
            .push(format!("dropped the summary kept for {id}: {why}"));
    };
    let Some(meta) = entries.meta(id)? else {
        drop(replayed, "the store no longer holds it");
        return Ok(());
    };
    let head = match &meta.labels.capture {
        Some(label) => entries.by_capture(label)?.filter(|head| head.id == id),
        None => None,
    };
    let at = (
        block.about.generation,
        block.about.records,
        block.about.content,
    );
    if !head.is_some_and(|head| (head.generation, head.records, head.mark.hash) == at) {
        drop(replayed, "the entry changed since it was asked");
        return Ok(());
    }
    let mut notes = None;
    if let Some(digest) = block.about.notes {
        notes = plan::held(&*entries, id)?;
        let found = match &notes {
            Some(notes) => plan::digest_of(&*entries, notes, format)?,
            None => None,
        };
        if found != Some(digest) {
            drop(replayed, "its notes changed since it was asked");
            return Ok(());
        }
    }
    match block.form {
        Form::Pass => {
            summarised.pass(id, block.asking)?;
            return Ok(());
        }
        Form::Retirement => {
            if plan::held_summary(&*entries, id)?.is_some() {
                let line = summary::record::retirement(
                    id,
                    block.about.generation,
                    block.about.records,
                    block.about.content,
                    block.made,
                );
                append_summary(entries, id, &line)?;
                replayed.retired += 1;
            } else {
                replayed.found += 1;
            }
        }
        Form::Answer => {
            let held = plan::held_summary(&*entries, id)?;
            if held.as_ref().is_some_and(|record| holds(record, block)) {
                replayed.found += 1;
            } else {
                let notes_of = match (&notes, block.about.notes) {
                    (Some(notes), Some(digest)) => Some(summary::record::Notes {
                        generation: notes.generation,
                        records: notes.records,
                        digest,
                    }),
                    _ => None,
                };
                let line = summary::record::write(&summary::record::Summary {
                    text: block.text.clone(),
                    instruction: block.instruction.clone(),
                    provider: block.provider.clone(),
                    model: block.model.clone(),
                    answered: block.answered.clone(),
                    made: block.made,
                    entry: id,
                    generation: block.about.generation,
                    records: block.about.records,
                    content: block.about.content,
                    notes: notes_of,
                    sent: block.sent,
                    tokens_in: block.tokens_in,
                    tokens_out: block.tokens_out,
                });
                append_summary(entries, id, &line)?;
                replayed.summarised += 1;
            }
        }
    }
    summarised.settle(id)?;
    Ok(())
}

fn replay_tags(
    entries: &mut dyn Entries,
    format: &Format<'_>,
    asked: &mut dyn TagsAsked,
    cap: usize,
    block: &tags::block::Block,
    replayed: &mut Replayed,
) -> Result<(), Error> {
    let id = block.entry;
    let drop = |replayed: &mut Replayed, why: &str| {
        replayed
            .notices
            .push(format!("dropped the tags kept for {id}: {why}"));
    };
    let Some(parent) = plan::Parent::of(&*entries, id)? else {
        drop(replayed, "the store no longer holds it");
        return Ok(());
    };
    if (parent.generation, parent.records) != (block.about.generation, block.about.records) {
        drop(replayed, "the entry changed since they were asked");
        return Ok(());
    }
    let head = plan::held(&*entries, id)?;
    let digest = match &head {
        Some(head) => plan::digest_of(&*entries, head, format)?,
        None => None,
    };
    let Some(head) = head.filter(|_| digest == Some(block.about.notes)) else {
        drop(replayed, "its notes changed since they were asked");
        return Ok(());
    };
    if block.passed {
        asked.pass(id, block.asking)?;
        return Ok(());
    }
    let declared = match entry_tag::declare(
        id,
        &entry_tag::Change::Model {
            picks: &block.picks,
            takes_back: block.takes_back,
        },
        cap,
        entries,
    ) {
        Ok(declared) => declared,
        Err(entry_tag::Error::Store(error)) => return Err(Error::Store(error)),
        Err(_) => {
            drop(replayed, "the store no longer holds it");
            return Ok(());
        }
    };
    if declared.wrote {
        replayed.tagged += 1;
        if !replayed.tagged_ids.contains(&id) {
            replayed.tagged_ids.push(id);
        }
    }
    if declared.applied.left_off > 0 {
        replayed.notices.push(format!(
            "left {} tags off {id}: tag.cap is {cap}",
            declared.applied.left_off
        ));
    }
    asked.answer(
        &tags::asked::Answered {
            entry: id,
            notes: (head.generation, head.records),
            instruction: block.instruction.clone(),
            provider: block.provider.clone(),
            model: block.model.clone(),
            names: block.names.clone(),
        },
        block.asking,
    )?;
    Ok(())
}

enum Group {
    Captured(u64),
    Held,
    Moved,
}

fn replay_group(
    entries: &mut dyn Entries,
    format: &Format<'_>,
    group: &[&(String, Block)],
) -> Result<Group, Error> {
    let first = &group[0].1;
    let ours: Vec<Vec<u8>> = group
        .iter()
        .flat_map(|(_, block)| block.records.iter().cloned())
        .collect();
    let label = plan::label(first.parent);
    let head = plan::held(&*entries, first.parent)?;
    let state = head.map(|head| (head.generation, head.records));
    let expected = first
        .generation_before
        .map(|generation| (generation, first.records_before));
    if state == expected {
        let mut kept = match &head {
            Some(head) if !first.opens => plan::records_of(entries, head)?,
            _ => Vec::new(),
        };
        kept.extend(ours.iter().cloned());
        let mut bytes = Vec::new();
        let mut ends = Vec::new();
        for record in &kept {
            bytes.extend_from_slice(record);
            bytes.push(b'\n');
            ends.push(bytes.len());
        }
        let captured = entries.capture(&Capture {
            label: &label,
            kind: format.kind,
            id: None,
            id_label: Some(first.parent),
            stamp: None,
            bytes: &bytes,
            ends: &ends,
            tags: &Tags::default(),
        })?;
        let written = match captured {
            Captured::Unchanged(_) => 0,
            Captured::New(kept) | Captured::Appended(kept) | Captured::NewGeneration(kept) => {
                usize::try_from(kept.records.count).unwrap_or(usize::MAX)
            }
        };
        let notes = kept
            .iter()
            .skip(kept.len().saturating_sub(written))
            .filter(|record| (format.read)(record).is_some())
            .count();
        return Ok(Group::Captured(u64::try_from(notes).unwrap_or(u64::MAX)));
    }
    let Some(head) = head else {
        return Ok(Group::Moved);
    };
    let stored = plan::records_of(entries, &head)?;
    let holds = match expected {
        None => stored.ends_with(&ours),
        Some((generation, _)) if first.opens => {
            head.generation != generation && stored.ends_with(&ours)
        }
        Some((generation, _)) => {
            let at = usize::try_from(first.records_before).unwrap_or(usize::MAX);
            head.generation == generation
                && stored.get(at..).is_some_and(|tail| tail.ends_with(&ours))
        }
    };
    Ok(if holds { Group::Held } else { Group::Moved })
}
