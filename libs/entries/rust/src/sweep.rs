//! A pass forgets what a rule now names, before it keeps anything.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use bilbo_store::entries::{Entries, Generation, Meta, StoreError};
use bilbo_store::id::Id;
use bilbo_store::labels::{CaptureLabel, Labels};

use crate::exclude::{Rules, Verdict, content, entry, last_text, path_of, proposed};
use crate::files::{At, Files, at};
use crate::follows::Planned;
use crate::forget::{self, Labelled};
use crate::kind::Kind;
use crate::read::refs::Target;
use crate::remember::{Error, gives_way, stamped, unread_forgotten};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub path: PathBuf,
    pub why: String,
    pub id: Id,
    pub held: Option<Generation>,
    pub with: u64,
    /// Whether a file is still at `path`.
    pub file: bool,
}

#[derive(Debug, Default)]
pub struct Swept {
    pub left: Vec<Left>,
    /// Entries the store could not give, which no rule was asked of.
    pub unread: Vec<(Id, StoreError)>,
}

struct Found {
    label: CaptureLabel,
    why: Option<String>,
}

/// A rule that names a follow's folder, or one above it.
fn contradiction(rules: &Rules, planned: &[Planned<'_>]) -> Option<Error> {
    planned.iter().find_map(|planned| {
        let (follow, target) = match planned {
            Planned::Missing(follow) | Planned::Failed(follow, _) => (follow, None),
            Planned::Ready(follow, plan) => (follow, Some(plan.target.as_path())),
        };
        std::iter::once(follow.path.as_path())
            .chain(target)
            .find_map(|path| rules.over(path))
            .map(|rule| Error::Contradiction {
                rule: rule.to_path_buf(),
                follow: follow.path.clone(),
            })
    })
}

pub fn sweep<S: Entries + Labels>(
    rules: &Rules,
    kinds: &[Box<dyn Kind>],
    planned: &[Planned<'_>],
    files: &dyn Files,
    labelled: &Labelled<'_>,
    store: &mut S,
) -> Result<Swept, Error> {
    let mut swept = Swept::default();
    if rules.is_empty() {
        return Ok(swept);
    }
    if let Some(error) = contradiction(rules, planned) {
        return Err(error);
    }
    let mut found: BTreeMap<Id, Found> = BTreeMap::new();
    for (id, label) in store.captures_with("file:")? {
        match first_look(rules, kinds, files, store, id, &label) {
            Ok(Some(why)) => {
                found.insert(id, Found { label, why });
            }
            Ok(None) => {}
            Err(error) => swept.unread.push((id, error)),
        }
    }
    if found.is_empty() {
        return Ok(swept);
    }
    let ids: Vec<Id> = found.keys().copied().collect();
    let mut named = Vec::new();
    for id in forget::unsettled(&ids, labelled, store)? {
        let Some(one) = found.get_mut(&id) else {
            continue;
        };
        // Forgotten already, and something of it is left: its text says whether a rule names it.
        if one.why.is_none() {
            match entry(rules, kinds, files, store, id, &one.label) {
                Ok(Verdict::Excluded(why)) => one.why = Some(why),
                Ok(_) => {}
                Err(error) => swept.unread.push((id, error)),
            }
        }
        if one.why.is_some() {
            named.push((id, one.label.clone()));
        }
    }
    let spared = spared(
        rules,
        kinds,
        &named,
        planned,
        files,
        store,
        &mut swept.unread,
    )?;
    let targets: Vec<Target> = named
        .into_iter()
        .filter(|(id, _)| !spared.contains(id))
        .map(|(id, _)| Target::Entry(id))
        .collect();
    if targets.is_empty() {
        return Ok(swept);
    }
    let listed = targets.len();
    let output = forget::forget(&forget::Request { targets, listed }, labelled, store)?;
    for named in output.named {
        let forget::Named { gone, with } = named;
        if !gone.forgot && with.is_empty() {
            continue;
        }
        let Some(path) = gone.had.path() else {
            continue;
        };
        swept.left.push(Left {
            why: found
                .get(&gone.id)
                .and_then(|one| one.why.clone())
                .unwrap_or_default(),
            id: gone.id,
            held: gone.held,
            with: with.len() as u64,
            file: matches!(at(files, path), At::File | At::Unseen),
            path: path.to_path_buf(),
        });
    }
    Ok(swept)
}

/// Of the entries a rule names by the file at their label, those this pass must not forget: that
/// file is another note's when the walk can move the entry to a file that holds its `id`. One the
/// store cannot give is left too.
fn spared(
    rules: &Rules,
    kinds: &[Box<dyn Kind>],
    named: &[(Id, CaptureLabel)],
    planned: &[Planned<'_>],
    files: &dyn Files,
    entries: &dyn Entries,
    unread: &mut Vec<(Id, StoreError)>,
) -> Result<BTreeSet<Id>, Error> {
    let mut spared = BTreeSet::new();
    let mut movable = BTreeMap::new();
    for (id, label) in named {
        match own_id(kinds, entries, *id, label) {
            Ok(Some(meta)) => {
                movable.insert(*id, meta);
            }
            Ok(None) => {}
            Err(error) => {
                unread.push((*id, error));
                spared.insert(*id);
            }
        }
    }
    if movable.is_empty() {
        return Ok(spared);
    }
    let carriers = carried(rules, &movable, planned, files, entries)?;
    spared.extend(movable.iter().filter_map(|(id, meta)| {
        carriers
            .get(id)?
            .iter()
            .any(|(kind, file)| gives_way(*kind, meta, file, files))
            .then_some(*id)
    }));
    Ok(spared)
}

/// The meta of an entry whose kept text gives its own `id`, so a file that holds it can take it. A
/// session's never does, so no session file is read for one.
fn own_id(
    kinds: &[Box<dyn Kind>],
    entries: &dyn Entries,
    id: Id,
    label: &CaptureLabel,
) -> Result<Option<Meta>, StoreError> {
    let Some(path) = label.path() else {
        return Ok(None);
    };
    let Some(meta) = entries.meta(id)? else {
        return Ok(None);
    };
    let Some(kind) = kinds.iter().find(|kind| kind.name() == meta.kind) else {
        return Ok(None);
    };
    let text = last_text(entries, id)?;
    Ok(text
        .is_some_and(|text| proposed(&**kind, path, &text) == Some(id))
        .then_some(meta))
}

/// The claimed files no rule excludes, under the `id` each one gives.
type Carriers<'k> = BTreeMap<Id, Vec<(&'k dyn Kind, PathBuf)>>;

fn carried<'k>(
    rules: &Rules,
    movable: &BTreeMap<Id, Meta>,
    planned: &[Planned<'k>],
    files: &dyn Files,
    entries: &dyn Entries,
) -> Result<Carriers<'k>, Error> {
    let mut carriers = Carriers::new();
    let mut forgotten = None;
    for planned in planned {
        let Planned::Ready(_, plan) = planned else {
            continue;
        };
        let Some(kind) = plan
            .kind
            .filter(|kind| movable.values().any(|meta| meta.kind == kind.name()))
        else {
            continue;
        };
        for claim in &plan.claims {
            if rules.claim(claim) != Verdict::Clear {
                continue;
            }
            let Some(label) = CaptureLabel::file(claim.label()) else {
                continue;
            };
            let Some(file) = claim
                .files()
                .iter()
                .find(|file| at(files, file) == At::File)
            else {
                continue;
            };
            // A file the walk would pass over by its stamp is as it was, and has taken no note. Under
            // a field rule the walk reads it all the same: two notes of one size and time can swap.
            let head = entries.by_capture(&label)?;
            let stamp = files.stamp(file).ok();
            if (!rules.reads(kind) && stamped(head.as_ref(), stamp).is_some())
                || (head.is_none()
                    && unread_forgotten(&mut forgotten, &label, stamp, entries)?.is_some())
            {
                continue;
            }
            let Some(Ok(bytes)) = content(kind, files, file) else {
                continue;
            };
            if matches!(rules.document(kind, &bytes), Verdict::Excluded(_)) {
                continue;
            }
            if let Some(id) = proposed(kind, file, &bytes)
                && movable.contains_key(&id)
            {
                carriers.entry(id).or_default().push((kind, file.clone()));
            }
        }
    }
    Ok(carriers)
}

/// `None`: no rule names the entry. `Some(None)`: it is forgotten already and is not read again,
/// but something of it may be left.
fn first_look(
    rules: &Rules,
    kinds: &[Box<dyn Kind>],
    files: &dyn Files,
    entries: &dyn Entries,
    id: Id,
    label: &CaptureLabel,
) -> Result<Option<Option<String>>, StoreError> {
    let settled = forget::settled(entries, id, label)?;
    let verdict = match path_of(id, label) {
        Some(path) if settled => rules.path(&path),
        _ => entry(rules, kinds, files, entries, id, label)?,
    };
    Ok(match verdict {
        Verdict::Excluded(why) => Some(Some(why)),
        _ if settled && rules.has_fields() => Some(None),
        _ => None,
    })
}
