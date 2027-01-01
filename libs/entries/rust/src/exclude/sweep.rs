//! A pass forgets what a rule now names, before it keeps anything.

use std::collections::BTreeMap;
use std::path::PathBuf;

use bilbo_store::entries::{Entries, Generation, StoreError};
use bilbo_store::id::Id;
use bilbo_store::labels::{CaptureLabel, Labels};

use super::{Rules, Verdict, entry, path_of};
use crate::files::{At, Files, at};
use crate::follows::Planned;
use crate::forget::{self, Forgotten, Labelled};
use crate::kind::Kind;
use crate::read::refs::Target;
use crate::remember::Error;

/// An entry the sweep forgot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub path: PathBuf,
    /// The words of the rule.
    pub why: String,
    pub id: Id,
    pub held: Option<Generation>,
    /// Entries that went with it.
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
    let mut targets = Vec::new();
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
            targets.push(Target::Entry(id));
        }
    }
    if targets.is_empty() {
        return Ok(swept);
    }
    let listed = targets.len();
    let output = forget::forget(&forget::Request { targets, listed }, labelled, store)
        .map_err(Error::Forget)?;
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
    let settled = Forgotten::read(id, label).is_some()
        && entries
            .by_capture(label)?
            .as_ref()
            .is_some_and(forget::emptied);
    let verdict = match path_of(id, label) {
        Some(path) if settled => rules.path(&path),
        _ => entry(rules, kinds, files, entries, id, label)?,
    };
    Ok(match verdict {
        Verdict::Excluded(why) => Some(Some(why)),
        _ if settled && !rules.fields.is_empty() => Some(None),
        _ => None,
    })
}
