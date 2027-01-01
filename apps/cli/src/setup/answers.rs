use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use bilbo_derive::keys::{ALL, ENABLED};
use bilbo_entries::exclude::Rule;
use bilbo_entries::follows::Follow;
use bilbo_llm::keys::PROVIDER;
use bilbo_llm::model::Way;
use bilbo_settings::edit::{self, Declared, Value};
use bilbo_settings::error::Error;
use bilbo_settings::key::{Key, Origin};

use bilbo_setup::secret::{Saved as Kept, Unconfirmed};

use super::landing::{Keep, Keyed, Landing, Made, Refusal, Saved, Stop, Stopped};
use super::plan::{self, Hands};
use super::screen::{InForce, State};
use crate::console::outcome::Failure;
use crate::console::settings::{self, FOLLOW, Group, KindKey, SETUP_NOTES, Settings};

const LIST: &str = FOLLOW.about.name;
const INLINE: &str = "it declares follow as an inline array";

pub struct Read {
    pub present: bool,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spelled {
    pub given: PathBuf,
    pub canonical: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ToolNow {
    pub word: &'static str,
    pub switch: &'static Key<bool>,
    pub enabled: bool,
    pub origin: Origin,
}

#[derive(Debug, Clone)]
pub struct SessionNow {
    pub word: &'static str,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct NotesNow {
    pub key: &'static str,
    pub destination: Option<PathBuf>,
    pub write: bool,
}

#[derive(Debug, Clone)]
pub struct CommandWay {
    pub key: &'static str,
    pub value: Vec<String>,
    pub set: bool,
    pub show: fn(&Vec<String>) -> String,
}

#[derive(Debug, Clone)]
pub struct ToolWay {
    pub key: &'static str,
    pub program: String,
    pub set: bool,
    pub found: Option<String>,
    pub show: fn(&String) -> String,
}

#[derive(Debug, Clone)]
pub struct Offer {
    pub provider: &'static str,
    pub way: Way,
    pub via_key: &'static str,
    pub via: String,
    pub via_now: bool,
    pub via_set: bool,
    pub model: String,
    pub command: Option<CommandWay>,
    pub tool: Option<ToolWay>,
}

#[derive(Debug, Clone)]
pub struct AiNow {
    pub enabled_key: &'static str,
    pub enabled: bool,
    pub provider_key: &'static str,
    pub provider: String,
    pub offers: Vec<Offer>,
}

#[derive(Debug, Clone)]
pub struct Now {
    pub ask: bool,
    pub session: String,
    pub markdown: String,
    pub tools: Vec<ToolNow>,
    pub follow: Origin,
    pub sessions: Vec<SessionNow>,
    pub list: Vec<Follow>,
    pub notes: NotesNow,
    pub ai: AiNow,
}

#[derive(Debug, Clone)]
pub struct Offered {
    pub offers: Vec<Offer>,
    pub way: Option<&'static str>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Planned {
    pub owed: bool,
    pub list: Vec<Follow>,
    pub removals: Vec<usize>,
    pub additions: Vec<Follow>,
    pub notes: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ai {
    pub enabled: bool,
    pub offer: Option<usize>,
    pub program: Option<String>,
    pub all: Option<Vec<String>>,
    pub command: Option<Vec<String>>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Answers {
    pub switches: Vec<(&'static str, bool)>,
    pub follow: Planned,
    pub notes: Option<Spelled>,
    pub ai: Option<Ai>,
}

pub type Verify<'a> = dyn Fn(&Settings) -> Result<(), Failure> + 'a;

pub type Ruled<'a> = dyn Fn(&[Rule], &Path) -> Option<String> + 'a;
pub type Vars<'a> = dyn Fn(&str) -> Option<OsString> + 'a;
pub type Reread<'a> = dyn Fn(&Path) -> io::Result<Vec<u8>> + 'a;
pub type Replace<'a> = dyn Fn(&Path, &[u8]) -> io::Result<Option<String>> + 'a;

#[derive(Clone, Copy)]
pub struct Keeping<'a> {
    pub keep: &'a dyn Fn() -> Kept,
    pub place: &'a str,
}

#[derive(Clone, Copy)]
pub struct Request<'a> {
    pub keep: Option<Keeping<'a>>,
    pub now: &'a Now,
    pub answers: &'a Answers,
    pub config: &'a Path,
    pub read: &'a Read,
    pub table: &'a dyn Fn(&Follow) -> String,
    pub ruled: &'a Ruled<'a>,
    pub verify: &'a Verify<'a>,
    pub replace: &'a Replace<'a>,
    pub reread: &'a Reread<'a>,
    pub run: &'a Vars<'a>,
    pub unit: &'a Vars<'a>,
    pub kinds: &'a [&'static KindKey],
    pub groups: &'a [&'static Group],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saving {
    Locking,
    Held,
    Read,
    Kept,
    Writing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub bytes: Option<Vec<u8>>,
    pub planned: Vec<Follow>,
    pub followed: Option<PathBuf>,
    pub lines: Vec<String>,
    pub toml: Vec<bool>,
}

struct Intent {
    keys: Vec<(&'static str, String)>,
    removals: Vec<usize>,
    additions: Vec<Follow>,
    planned: Vec<Follow>,
    touch: bool,
}

fn os_words(error: &io::Error) -> String {
    bilbo_settings::fault::words(error)
}

fn write(ask: bool, origin: &Origin, differs: bool) -> bool {
    if ask {
        differs
    } else {
        matches!(origin, Origin::Default)
    }
}

fn keys(
    now: &Now,
    switches: &[(&'static str, bool)],
    notes: Option<&Spelled>,
    ai: Option<&Ai>,
) -> Vec<(&'static str, String)> {
    let mut keys = Vec::new();
    for (key, taken) in switches {
        if let Some(tool) = now.tools.iter().find(|tool| tool.switch.about.name == *key)
            && write(now.ask, &tool.origin, tool.enabled != *taken)
        {
            keys.push((*key, (tool.switch.show)(taken)));
        }
    }
    if let Some(chosen) = notes {
        let spelling = if chosen.canonical.to_str().is_some() {
            &chosen.canonical
        } else {
            &chosen.given
        };
        keys.push((now.notes.key, (SETUP_NOTES.show)(&Some(spelling.clone()))));
    }
    if let Some(ai) = ai {
        if !now.ask || now.ai.enabled != ai.enabled {
            keys.push((now.ai.enabled_key, (ENABLED.show)(&ai.enabled)));
        }
        if let Some(offer) = ai.offer.and_then(|index| now.ai.offers.get(index)) {
            if offer.provider != now.ai.provider {
                keys.push((
                    now.ai.provider_key,
                    (PROVIDER.show)(&offer.provider.to_owned()),
                ));
            }
            if !offer.via_now || (!now.ask && !offer.via_set) {
                keys.push((offer.via_key, offer.via.clone()));
            }
            if let (Some(program), Some(tool)) = (&ai.program, &offer.tool)
                && tool.program != *program
            {
                keys.push((tool.key, (tool.show)(program)));
            }
            if let (Some(command), Some(way)) = (&ai.command, &offer.command)
                && *command != way.value
            {
                keys.push((way.key, (way.show)(command)));
            }
        }
        if let Some(all) = &ai.all {
            keys.push((ALL.about.name, (ALL.show)(all)));
        }
    }
    keys
}

fn empties(intent: &Intent, declared: Declared) -> bool {
    intent.touch
        && intent.planned.is_empty()
        && match declared {
            Declared::No => true,
            Declared::Empty | Declared::Otherwise => false,
            Declared::Tables(count) => intent.removals.len() == count,
        }
}

fn details(
    request: &Request<'_>,
    intent: &Intent,
    declared: Declared,
    empty: bool,
) -> Vec<(String, bool)> {
    let now = request.now;
    let mut lines: Vec<(String, bool)> = intent
        .keys
        .iter()
        .map(|(key, value)| (format!("{key} = {value}"), true))
        .collect();
    if empty {
        lines.push((format!("{LIST} = {}", (FOLLOW.show)(&Vec::new())), true));
    }
    for at in intent
        .removals
        .iter()
        .filter(|_| !matches!(declared, Declared::No | Declared::Empty))
    {
        let held = &now.list[*at];
        let kind = held.kind.as_deref().unwrap_or("none");
        let path = held.path.display();
        lines.push((
            match declared {
                Declared::Otherwise => {
                    format!("take out of the follow array the item of {path}, kind {kind}")
                }
                _ => format!("take out the [[follow]] table of {path}, kind {kind}"),
            },
            false,
        ));
    }
    if !intent.additions.is_empty()
        || (matches!(declared, Declared::No | Declared::Empty) && intent.touch)
    {
        let follows: &[Follow] = if matches!(declared, Declared::No | Declared::Empty) {
            &intent.planned
        } else {
            &intent.additions
        };
        if matches!(declared, Declared::Otherwise) {
            lines.push(("add this table to its follow array:".to_owned(), false));
            lines.extend(
                follows
                    .iter()
                    .map(|follow| (settings::inline_follow(follow), true)),
            );
        } else if !follows.is_empty() {
            if declared == Declared::Empty {
                lines.push((
                    format!(
                        "take out the line {LIST} = {} first",
                        (FOLLOW.show)(&Vec::new())
                    ),
                    false,
                ));
            }
            lines.push(("add these lines to it:".to_owned(), false));
            let tables: Vec<String> = follows
                .iter()
                .map(|follow| (request.table)(follow))
                .collect();
            lines.push((tables.join("\n").trim_end().to_owned(), true));
        }
    }
    lines
}

pub fn build(request: &Request<'_>) -> Result<Built, Refusal> {
    let now = request.now;
    let Answers {
        switches,
        follow,
        notes,
        ai,
    } = request.answers;
    let undeclared = matches!(now.follow, Origin::Default);
    let planned: Vec<Follow> = if !follow.owed {
        now.list.clone()
    } else if undeclared {
        let rules = views(
            &request.read.bytes,
            request.config,
            request.run,
            request.unit,
            request.kinds,
            request.groups,
        )
        .map(|(seen, _)| seen.exclude.value)
        .unwrap_or_default();
        follow
            .list
            .iter()
            .filter(|held| {
                !now.list.contains(held) || (request.ruled)(&rules, &held.path).is_none()
            })
            .cloned()
            .collect()
    } else {
        let mut kept: Vec<Follow> = now
            .list
            .iter()
            .enumerate()
            .filter(|(at, _)| !follow.removals.contains(at))
            .map(|(_, held)| held.clone())
            .collect();
        kept.extend(follow.additions.iter().cloned());
        kept
    };
    let keys = keys(now, switches, notes.as_ref(), ai.as_ref());
    if keys.is_empty() && !follow.owed {
        return Ok(Built {
            bytes: None,
            planned,
            followed: None,
            lines: Vec::new(),
            toml: Vec::new(),
        });
    }
    let followed = follow.notes.clone().filter(|_| follow.owed);
    let intent = Intent {
        keys,
        removals: follow.removals.clone(),
        additions: follow.additions.clone(),
        planned,
        touch: follow.owed,
    };
    let refuse = |reason: String, declared: Declared| {
        let (details, toml) = details(request, &intent, declared, empties(&intent, declared))
            .into_iter()
            .unzip();
        Refusal {
            config: request.config.to_path_buf(),
            reason,
            details,
            toml,
        }
    };
    let mut bytes = request.read.bytes.clone();
    let read = edit::declares(&bytes, LIST);
    for (key, toml) in &intent.keys {
        let value =
            Value::literal(toml).ok_or_else(|| refuse(format!("{key}: not a value"), read))?;
        bytes = edit::set(request.config, &bytes, key, &value)
            .map_err(|failed| refuse(format!("{key}: {failed}"), read))?;
    }
    let declared = edit::declares(&bytes, LIST);
    let empty = empties(&intent, declared);
    if intent.touch {
        match declared {
            Declared::Otherwise => return Err(refuse(INLINE.to_owned(), declared)),
            Declared::No | Declared::Empty => {
                if !intent.planned.is_empty() {
                    if declared == Declared::Empty {
                        bytes = edit::without_empty_list(&bytes, LIST)
                            .map_err(|failed| refuse(format!("{LIST}: {failed}"), declared))?;
                    }
                    let tables: Vec<String> = intent
                        .planned
                        .iter()
                        .map(|follow| (request.table)(follow))
                        .collect();
                    bytes = edit::appended(&bytes, &tables.join("\n"));
                }
            }
            Declared::Tables(_) => {
                if !intent.removals.is_empty() {
                    bytes = edit::removed(&bytes, LIST, &intent.removals)
                        .map_err(|failed| refuse(format!("{LIST}: {failed}"), declared))?;
                }
                if !intent.additions.is_empty() {
                    let tables: Vec<String> = intent
                        .additions
                        .iter()
                        .map(|follow| (request.table)(follow))
                        .collect();
                    bytes = edit::appended(&bytes, &tables.join("\n"));
                }
            }
        }
        if empty {
            let value = Value::literal(&(FOLLOW.show)(&Vec::new()))
                .ok_or_else(|| refuse("not a value".to_owned(), declared))?;
            bytes = edit::set(request.config, &bytes, LIST, &value)
                .map_err(|failed| refuse(format!("{LIST}: {failed}"), declared))?;
        }
    }
    let (lines, toml) = details(request, &intent, declared, empty)
        .into_iter()
        .unzip();
    Ok(Built {
        bytes: Some(bytes),
        planned: intent.planned,
        followed,
        lines,
        toml,
    })
}

fn ai_of(s: &State, now: &Now, command: Option<Vec<String>>) -> Option<Ai> {
    let session = &s.now.session;
    let all = {
        let held = &s.now.model.all;
        (!held.contains(session)).then(|| {
            let mut list = held.clone();
            list.push(session.clone());
            list
        })
    };
    if s.model? {
        let mut ai = Ai {
            enabled: true,
            offer: None,
            program: None,
            all,
            command: None,
        };
        if s.now.model.extra().is_some() && s.way == 0 {
            return Some(ai);
        }
        let account = plan::account(s)?;
        ai.offer = now.ai.offers.iter().position(|offer| {
            offer.provider == account.word && offer.tool.is_none() == account.api
        });
        match plan::hands(s)? {
            Hands::Login => {
                let tool = ai.offer.and_then(|at| now.ai.offers[at].tool.as_ref());
                if let Some(tool) = tool
                    && !tool.set
                    && s.now.model.in_force != InForce::Login("anthropic")
                {
                    ai.program.clone_from(&tool.found);
                }
            }
            Hands::Typed => ai.command = command,
            Hands::Keep => {}
            Hands::Later { takes_out_command } => {
                ai.enabled = false;
                ai.command = takes_out_command.then(Vec::new);
            }
        }
        Some(ai)
    } else {
        Some(Ai {
            enabled: false,
            offer: None,
            program: None,
            all: None,
            command: None,
        })
    }
}

pub fn of(s: &State, now: &Now, command: Option<Vec<String>>) -> Answers {
    let tables = &s.now.tables;
    let switches = now
        .tools
        .iter()
        .filter(|tool| plan::written(s, tool.word))
        .map(|tool| (tool.switch.about.name, s.sel.contains(&tool.word)))
        .collect();
    let after = plan::follows(s);
    let present = |table: &crate::setup::screen::Table| {
        tables
            .iter()
            .any(|held| held.path == table.path && held.kind == table.kind)
    };
    let follow = Planned {
        owed: after.owed,
        removals: now
            .list
            .iter()
            .enumerate()
            .filter(|(at, _)| {
                tables.get(*at).is_some_and(|held| {
                    !after
                        .list
                        .iter()
                        .any(|kept| kept.path == held.path && kept.kind == held.kind)
                })
            })
            .map(|(at, _)| at)
            .collect(),
        additions: after
            .list
            .iter()
            .filter(|table| !present(table))
            .map(|table| Follow {
                path: table.path.clone(),
                kind: table.kind.clone(),
            })
            .collect(),
        list: after
            .list
            .iter()
            .map(|table| {
                tables
                    .iter()
                    .position(|held| held.path == table.path && held.kind == table.kind)
                    .and_then(|at| now.list.get(at).cloned())
                    .unwrap_or_else(|| Follow {
                        path: table.path.clone(),
                        kind: table.kind.clone(),
                    })
            })
            .collect(),
        notes: s.now.notes.clone().filter(|folder| {
            after.owed && after.list.iter().any(|t| &t.path == folder && !present(t))
        }),
    };
    let notes = s
        .now
        .notes
        .as_ref()
        .filter(|_| now.notes.write)
        .map(|canonical| Spelled {
            given: now
                .notes
                .destination
                .clone()
                .unwrap_or_else(|| canonical.clone()),
            canonical: canonical.clone(),
        });
    Answers {
        switches,
        follow,
        notes,
        ai: ai_of(s, now, command),
    }
}

pub fn views(
    bytes: &[u8],
    config: &Path,
    run: &Vars<'_>,
    unit: &Vars<'_>,
    kinds: &[&'static KindKey],
    groups: &[&'static Group],
) -> Result<(Settings, Settings), Error> {
    let read = |path: &Path| {
        if path == config {
            Ok(bytes.to_vec())
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
    };
    let seen = settings::load(run, &read, kinds, groups)?;
    let unseen = settings::load(unit, &read, kinds, groups)?;
    Ok((seen, unseen))
}

pub fn save(request: &Request<'_>) -> Result<Saved, Stopped> {
    match save_with(request, &mut |_| {}) {
        Landing::Written { saved, .. } => Ok(saved),
        Landing::Stopped { why, .. } => Err(why),
    }
}

pub fn save_with(request: &Request<'_>, hook: &mut dyn FnMut(Saving)) -> Landing {
    land(request, hook)
}

pub fn keep_of(kept: &Kept, place: &str) -> Keep {
    match kept {
        Kept::Kept => Keep::Kept,
        Kept::Failed(trouble) => Keep::NotSaved(trouble.to_string()),
        Kept::Unconfirmed(Unconfirmed::Read(trouble)) => Keep::Unconfirmed(trouble.to_string()),
        Kept::Unconfirmed(Unconfirmed::Another) => Keep::Unconfirmed(format!(
            "bilbo couldn't read back the same key from {place}"
        )),
    }
}

fn lines_of(built: &Result<Built, Refusal>) -> (Vec<String>, Vec<bool>) {
    match built {
        Ok(built) => (built.lines.clone(), built.toml.clone()),
        Err(refusal) => (refusal.details.clone(), refusal.toml.clone()),
    }
}

fn ready(request: &Request<'_>, built: &Built, bytes: &[u8]) -> Result<(), Stopped> {
    let config = request.config;
    let refuse = |reason: String| {
        Stopped::Refused(Refusal {
            config: config.to_path_buf(),
            reason,
            details: built.lines.clone(),
            toml: built.toml.clone(),
        })
    };
    let (seen, _) = views(
        bytes,
        config,
        request.run,
        request.unit,
        request.kinds,
        request.groups,
    )
    .map_err(|error| refuse(error.to_string()))?;
    if seen.follow.value != built.planned {
        return Err(refuse(format!("{LIST}: {}", edit::Failed::Changed)));
    }
    for follow in &built.planned {
        if !request.now.list.contains(follow)
            && let Some(reason) = (request.ruled)(&seen.exclude.value, &follow.path)
        {
            return Err(Stopped::Refused(Refusal {
                config: config.to_path_buf(),
                reason: format!("{reason}: take one of the two out of the config"),
                details: Vec::new(),
                toml: Vec::new(),
            }));
        }
    }
    (request.verify)(&seen).map_err(Stopped::Failed)
}

fn stopped(row: Stop, key: Keyed, why: Stopped) -> Landing {
    Landing::Stopped { row, key, why }
}

fn made_of(key: &Keyed) -> Made {
    match key {
        Keyed::Kept(keep) => Made::Typed(keep.clone()),
        Keyed::Untyped | Keyed::Unkept => Made::Untyped,
    }
}

fn land(request: &Request<'_>, hook: &mut dyn FnMut(Saving)) -> Landing {
    let config = request.config;
    let keeping = request.keep;
    let unkept = if keeping.is_some() {
        Keyed::Unkept
    } else {
        Keyed::Untyped
    };
    let first = build(request);
    let without = keeping.map(|_| Answers {
        ai: None,
        ..request.answers.clone()
    });
    let second = without.as_ref().map(|answers| {
        build(&Request {
            answers,
            keep: None,
            ..*request
        })
    });
    let before_key = second.as_ref().unwrap_or(&first);
    let refuse_at = |reason: String, (lines, toml): (Vec<String>, Vec<bool>)| {
        Stopped::Refused(Refusal {
            config: config.to_path_buf(),
            reason,
            details: lines,
            toml,
        })
    };
    if keeping.is_none() {
        match &first {
            Err(refusal) => {
                return stopped(Stop::Refused, unkept, Stopped::Refused(refusal.clone()));
            }
            Ok(Built { bytes: None, .. }) => {
                return Landing::Written {
                    made: Made::Untyped,
                    saved: Saved::Nothing,
                };
            }
            Ok(_) => {}
        }
    }
    let mut plain = vec![&first];
    plain.extend(second.as_ref());
    for built in plain.iter().filter_map(|built| built.as_ref().ok()) {
        if let Some(bytes) = &built.bytes
            && let Err(why) = ready(request, built, bytes)
        {
            let why = match why {
                Stopped::Refused(refusal) if !refusal.details.is_empty() => {
                    refuse_at(refusal.reason, lines_of(before_key))
                }
                other => other,
            };
            return stopped(Stop::BuildRefused, unkept, why);
        }
    }
    hook(Saving::Locking);
    let lock = match edit::lock_file(config) {
        Ok(lock) => lock,
        Err(error) => {
            return stopped(
                Stop::NoLock,
                unkept,
                refuse_at(os_words(&error), lines_of(before_key)),
            );
        }
    };
    if let Err(error) = lock.lock() {
        return stopped(
            Stop::NoLock,
            unkept,
            refuse_at(os_words(&error), lines_of(before_key)),
        );
    }
    hook(Saving::Held);
    let checked = edit::check(config);
    let read_failed = |error: io::Error| {
        stopped(
            Stop::Refused,
            unkept.clone(),
            refuse_at(os_words(&error), lines_of(before_key)),
        )
    };
    let (present, current) = match &checked {
        Ok(true) => match (request.reread)(config) {
            Ok(bytes) => (true, bytes),
            Err(error) => return read_failed(error),
        },
        Ok(false) => (false, Vec::new()),
        Err(_) => match (request.reread)(config) {
            Ok(bytes) => (true, bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (false, Vec::new()),
            Err(error) => return read_failed(error),
        },
    };
    if present != request.read.present || current != request.read.bytes {
        return stopped(Stop::Changed, unkept, Stopped::Changed);
    }
    hook(Saving::Read);
    let kept = keeping.map(|keeping| (keeping.keep)());
    if kept.is_some() {
        hook(Saving::Kept);
    }
    let place = keeping.map_or("", |keeping| keeping.place);
    let key = kept
        .as_ref()
        .map_or(Keyed::Untyped, |kept| Keyed::Kept(keep_of(kept, place)));
    let chosen = match (&kept, second) {
        (Some(Kept::Kept) | None, _) | (_, None) => first,
        (Some(_), Some(unkept)) => unkept,
    };
    let built = match chosen {
        Ok(built) => built,
        Err(refusal) => return stopped(Stop::Refused, key, Stopped::Refused(refusal)),
    };
    let Some(bytes) = built.bytes.clone() else {
        return Landing::Written {
            made: made_of(&key),
            saved: Saved::Nothing,
        };
    };
    if let Err(reason) = checked {
        return stopped(
            Stop::Refused,
            key,
            refuse_at(reason, (built.lines, built.toml)),
        );
    }
    hook(Saving::Writing);
    match (request.replace)(config, &bytes) {
        Ok(unsynced) => Landing::Written {
            made: made_of(&key),
            saved: Saved::Written {
                config: config.to_path_buf(),
                bytes,
                unsynced,
                followed: built.followed,
            },
        },
        Err(error) => stopped(
            Stop::WriteFailed,
            key,
            refuse_at(os_words(&error), (built.lines, built.toml)),
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use bilbo_entries::follows::Follow;
    use bilbo_llm::model::Way;
    use bilbo_settings::key::{Origin, quote};

    use super::{
        Ai, AiNow, Answers, CommandWay, NotesNow, Now, Offer, Planned, SessionNow, Spelled,
        ToolNow, ToolWay,
    };
    use super::{Built, Read, Refusal, Request, build, views};
    use crate::console::settings::{SETUP_AGY_ENABLED, SETUP_CLAUDE_ENABLED, SETUP_CODEX_ENABLED};
    use crate::setup::notes;

    const OWN: &str = "/home/me/.local/share/bilbo/notes";
    const CLAUDE: &str = "/home/me/.claude/projects";
    const CODEX: &str = "/home/me/.codex/sessions";

    fn path(text: &str) -> PathBuf {
        PathBuf::from(text)
    }

    fn spelled(text: &str) -> Spelled {
        Spelled {
            given: path(text),
            canonical: path(text),
        }
    }

    fn held(text: &str, kind: &str) -> Follow {
        Follow {
            path: path(text),
            kind: Some(kind.to_owned()),
        }
    }

    fn file(line: usize) -> Origin {
        Origin::File {
            path: path("/c.toml"),
            line,
        }
    }

    fn offer(provider: &'static str, way: Way, key: Option<&'static str>) -> Offer {
        Offer {
            provider,
            way,
            via_key: if provider == "anthropic" {
                "llm.anthropic.via"
            } else {
                "llm.openai.via"
            },
            via: quote(way.word()),
            via_now: way == Way::Api,
            via_set: false,
            model: "claude-sonnet-5-5".to_owned(),
            command: key.map(|key| CommandWay {
                key,
                value: Vec::new(),
                set: false,
                show: |command| {
                    let items: Vec<String> =
                        command.iter().map(|item| format!("'{item}'")).collect();
                    format!("[{}]", items.join(", "))
                },
            }),
            tool: (way == Way::Tool).then(|| ToolWay {
                key: "llm.anthropic.tool.program",
                program: "claude".to_owned(),
                set: false,
                found: Some("/home/me/.local/bin/claude".to_owned()),
                show: |program| format!("'{program}'"),
            }),
        }
    }

    fn now() -> Now {
        let tool = |word, switch| ToolNow {
            word,
            switch,
            enabled: true,
            origin: Origin::Default,
        };
        Now {
            ask: false,
            session: "session".to_owned(),
            markdown: "markdown".to_owned(),
            tools: vec![
                tool("claude", &SETUP_CLAUDE_ENABLED),
                tool("codex", &SETUP_CODEX_ENABLED),
                tool("agy", &SETUP_AGY_ENABLED),
            ],
            follow: Origin::Default,
            sessions: vec![
                SessionNow {
                    word: "claude",
                    path: path(CLAUDE),
                },
                SessionNow {
                    word: "codex",
                    path: path(CODEX),
                },
            ],
            list: vec![held(CLAUDE, "session"), held(CODEX, "session")],
            notes: NotesNow {
                key: "setup.notes",
                destination: Some(path(OWN)),
                write: false,
            },
            ai: AiNow {
                enabled_key: "derive.enabled",
                enabled: false,
                provider_key: "llm.provider",
                provider: String::new(),
                offers: vec![
                    offer("anthropic", Way::Tool, None),
                    offer("anthropic", Way::Api, Some("llm.anthropic.api.key_command")),
                    offer("openai", Way::Api, Some("llm.openai.api.key_command")),
                ],
            },
        }
    }

    fn followed(now: &mut Now) {
        now.follow = file(1);
        now.list.push(held(OWN, "markdown"));
    }

    fn follow_of(text: &str, kind: &str) -> Follow {
        Follow {
            path: path(text),
            kind: Some(kind.to_owned()),
        }
    }

    fn vault() -> Follow {
        follow_of("/home/me/vault", "markdown")
    }

    fn edit(now: &Now, removals: &[usize], additions: &[Follow]) -> Planned {
        let mut list: Vec<Follow> = now
            .list
            .iter()
            .enumerate()
            .filter(|(at, _)| !removals.contains(at))
            .map(|(_, held)| held.clone())
            .collect();
        list.extend(additions.iter().cloned());
        Planned {
            owed: true,
            list,
            removals: removals.to_vec(),
            additions: additions.to_vec(),
            notes: None,
        }
    }

    fn with_notes(mut planned: Planned, folder: &str) -> Planned {
        planned.notes = Some(path(folder));
        planned
    }

    fn asked() -> Answers {
        Answers::default()
    }

    fn built_at(config: &Path, read: &str, now: &Now, answers: &Answers) -> Result<Built, Refusal> {
        let read = Read {
            present: true,
            bytes: read.as_bytes().to_vec(),
        };
        build(&Request {
            keep: None,
            now,
            answers,
            config,
            read: &read,
            table: &crate::remember::save::table,
            ruled: &crate::remember::save::ruled,
            verify: &|_| Ok(()),
            replace: &bilbo_settings::edit::replace,
            reread: &bilbo_settings::edit::read_regular,
            run: &|_| None,
            unit: &|_| None,
            kinds: &[],
            groups: &[],
        })
    }

    fn built(read: &str, now: &Now, answers: &Answers) -> Result<Built, Refusal> {
        built_at(Path::new("/c.toml"), read, now, answers)
    }

    fn text(read: &str, now: &Now, answers: &Answers) -> String {
        let made = built(read, now, answers).expect("built");
        String::from_utf8(made.bytes.expect("bytes")).expect("utf8")
    }

    const OWN_TABLE: &str =
        "[[follow]]\npath = \"/home/me/.local/share/bilbo/notes\"\nkind = \"markdown\"\n";

    fn login() -> Ai {
        Ai {
            enabled: true,
            offer: Some(0),
            program: Some("/home/me/.local/bin/claude".to_owned()),
            all: Some(vec!["session".to_owned()]),
            command: None,
        }
    }

    #[test]
    fn the_keys_come_in_their_order_each_as_its_key_shows_it() {
        let mut now = now();
        followed(&mut now);
        let answers = Answers {
            switches: vec![
                ("setup.claude.enabled", true),
                ("setup.codex.enabled", true),
                ("setup.agy.enabled", false),
            ],
            notes: Some(spelled(OWN)),
            ai: Some(login()),
            ..asked()
        };
        assert_eq!(
            text("", &now, &answers),
            "[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = true\n\n[setup.agy]\nenabled = false\n\n[setup]\nnotes = \"/home/me/.local/share/bilbo/notes\"\n\n[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"tool\"\n\n[llm.anthropic.tool]\nprogram = '/home/me/.local/bin/claude'\n"
        );
        let api = Answers {
            ai: Some(Ai {
                enabled: true,
                offer: Some(1),
                program: None,
                all: None,
                command: Some(vec!["/bin/sh".to_owned(), "-c".to_owned(), "x".to_owned()]),
            }),
            ..asked()
        };
        assert!(
            text("", &now, &api).contains("key_command = ['/bin/sh', '-c', 'x']"),
            "the offer's own show renders the command"
        );
    }

    #[test]
    fn a_normal_run_adds_lines_and_replaces_no_value() {
        let read = "# mine\n[llm]\nprovider = 'anthropic' # why\n\n[derive]\n# names\nin = [\n  'garden', # one\n  \"shed\", # two\n]\n";
        let mut now = now();
        now.ai.provider = "anthropic".to_owned();
        let answers = Answers {
            switches: vec![("setup.claude.enabled", true)],
            ai: Some(Ai {
                enabled: true,
                offer: Some(1),
                program: None,
                all: None,
                command: None,
            }),
            ..asked()
        };
        let after = text(read, &now, &answers);
        assert_eq!(
            after,
            "# mine\n[llm]\nprovider = 'anthropic' # why\n\n[derive]\n# names\nin = [\n  'garden', # one\n  \"shed\", # two\n]\nenabled = true\n\n[setup.claude]\nenabled = true\n\n[llm.anthropic]\nvia = \"api\"\n"
        );
    }

    #[test]
    fn an_answer_equal_to_what_is_in_force_writes_nothing() {
        let read = "# mine\n[derive]\n# why\nall = [\n  'markdown', # one\n]\nenabled = true\n[llm]\nprovider = \"anthropic\"\n";
        let mut now = now();
        followed(&mut now);
        now.ask = true;
        now.ai.enabled = true;
        now.ai.provider = "anthropic".to_owned();
        now.ai.offers[1].via_now = true;
        let same = Ai {
            enabled: true,
            offer: Some(1),
            program: None,
            all: None,
            command: None,
        };
        let answers = Answers {
            ai: Some(same.clone()),
            ..asked()
        };
        assert_eq!(built(read, &now, &answers).expect("built").bytes, None);
        let more = Answers {
            ai: Some(Ai {
                all: Some(vec!["markdown".to_owned(), "session".to_owned()]),
                ..same
            }),
            ..asked()
        };
        let after = text(read, &now, &more);
        assert_eq!(
            after,
            read.replace("[\n  'markdown', # one\n]", "[\"markdown\", \"session\"]")
        );
    }

    #[test]
    fn the_login_writes_its_program_only_while_the_key_is_undecided() {
        let mut now = now();
        followed(&mut now);
        let answers = Answers {
            ai: Some(login()),
            ..asked()
        };
        let after = text("[derive]\nin = []\n", &now, &answers);
        assert!(after.contains("program = '/home/me/.local/bin/claude'"));
        let mut set = now.clone();
        if let Some(tool) = &mut set.ai.offers[0].tool {
            tool.set = true;
        }
        let kept = Answers {
            ai: Some(Ai {
                program: None,
                ..login()
            }),
            ..asked()
        };
        for program in ["claude", "/opt/claude/bin/claude"] {
            let read = format!("[llm.anthropic.tool]\nprogram = \"{program}\" # mine\n");
            let after = text(&read, &set, &kept);
            assert!(after.starts_with(&read), "{after}");
        }
    }

    #[test]
    fn an_undeclared_list_gets_the_defaults_the_person_kept_then_the_additions() {
        let tables = |after: &str| after.matches("[[follow]]").count();
        let mut now = now();
        now.notes.destination = None;
        let both = Answers {
            follow: edit(&now, &[], &[vault()]),
            ..asked()
        };
        let after = text("", &now, &both);
        assert_eq!(
            after,
            "[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/home/me/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/home/me/vault\"\nkind = \"markdown\"\n"
        );
        let none = Answers {
            follow: edit(&now, &[0, 1], &[vault()]),
            ..asked()
        };
        let after = text("", &now, &none);
        assert_eq!(tables(&after), 1);
        assert!(after.contains("vault"));
        let mut own = now.clone();
        own.notes.destination = Some(path(OWN));
        let only = Answers {
            follow: with_notes(edit(&own, &[0, 1], &[follow_of(OWN, "markdown")]), OWN),
            ..asked()
        };
        let after = text("", &own, &only);
        assert_eq!(after, OWN_TABLE);
        let mut asking = own.clone();
        asking.ask = true;
        asking.notes.destination = None;
        let kept = asked();
        assert_eq!(built("", &asking, &kept).expect("built").bytes, None);
        asking.notes.destination = Some(path(OWN));
        let more = Answers {
            follow: with_notes(edit(&asking, &[], &[follow_of(OWN, "markdown")]), OWN),
            switches: vec![("setup.agy.enabled", false)],
            ..asked()
        };
        let after = text("", &asking, &more);
        assert_eq!(tables(&after), 3);
        let silent = asked();
        asking.notes.destination = None;
        assert_eq!(built("", &asking, &silent).expect("built").bytes, None);
    }

    #[test]
    fn a_declared_list_loses_its_tables_in_one_call_and_gains_the_additions_at_its_end() {
        let read = "# top\n[store]\nseal_at = 1\n\n[[follow]]\npath = \"/home/me/shed\"\nkind = \"markdown\"\n\n[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n\n# the codex one\n[[follow]]\npath = \"/home/me/.codex/sessions\"\nkind = \"session\"\n";
        let mut now = now();
        now.ask = true;
        now.follow = file(5);
        now.list = vec![
            held("/home/me/shed", "markdown"),
            held(CLAUDE, "session"),
            held(CODEX, "session"),
        ];
        now.notes.destination = None;
        let answers = Answers {
            follow: edit(&now, &[2], &[vault()]),
            ..asked()
        };
        assert_eq!(
            text(read, &now, &answers),
            "# top\n[store]\nseal_at = 1\n\n[[follow]]\npath = \"/home/me/shed\"\nkind = \"markdown\"\n\n[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n\n# the codex one\n\n[[follow]]\npath = \"/home/me/vault\"\nkind = \"markdown\"\n"
        );
        {
            let read_apart = "# top\n[store]\nseal_at = 1\n\n[[follow]]\npath = \"/home/me/shed\"\nkind = \"markdown\"\n\n[[follow]]\npath = '/home/me/claude-link'\nkind = 'session'\n\n# the codex one\n[[follow]]\npath = \"/home/me/.codex/sessions\"\nkind = \"session\"\n";
            let mut apart = now.clone();
            apart.list[1] = held("/home/me/claude-link", "session");
            let answers = Answers {
                follow: edit(&apart, &[1, 2], &[]),
                ..asked()
            };
            assert_eq!(
                text(read_apart, &apart, &answers),
                "# top\n[store]\nseal_at = 1\n\n[[follow]]\npath = \"/home/me/shed\"\nkind = \"markdown\"\n\n# the codex one\n"
            );
        }
    }

    #[test]
    fn an_addition_goes_into_a_file_that_opens_with_a_table_behind_a_byte_order_mark() {
        let read = "\u{feff}[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n";
        let mut now = now();
        now.follow = file(1);
        now.list = vec![held(CLAUDE, "session")];
        now.notes.destination = None;
        let answers = Answers {
            switches: vec![("setup.agy.enabled", false)],
            follow: edit(&now, &[], &[vault()]),
            ..asked()
        };
        let after = text(read, &now, &answers);
        assert!(after.starts_with("\u{feff}[[follow]]"));
        assert!(after.contains("[setup.agy]\nenabled = false\n"));
        assert!(after.ends_with("[[follow]]\npath = \"/home/me/vault\"\nkind = \"markdown\"\n"));
    }

    #[test]
    fn an_inline_follow_is_refused_and_every_byte_of_it_stays() {
        let read = "follow = [\n  { path = \"/home/me/.claude/projects\", kind = \"session\" }, # mine\n  { path = \"/home/me/.codex/sessions\", kind = \"session\" },\n]\n";
        let mut now = now();
        now.follow = file(1);
        now.ask = true;
        now.notes.destination = None;
        let added = Answers {
            follow: edit(&now, &[], &[vault()]),
            ..asked()
        };
        let refusal = built(read, &now, &added).expect_err("refused");
        assert_eq!(refusal.reason, "it declares follow as an inline array");
        assert_eq!(
            refusal.details,
            [
                "add this table to its follow array:",
                "{ path = \"/home/me/vault\", kind = \"markdown\" }"
            ]
        );
        let removed = Answers {
            follow: edit(&now, &[1], &[]),
            ..asked()
        };
        let refusal = built(read, &now, &removed).expect_err("refused");
        assert_eq!(
            refusal.details,
            ["take out of the follow array the item of /home/me/.codex/sessions, kind session"]
        );
        let none = Answers {
            switches: vec![("setup.agy.enabled", false)],
            ..asked()
        };
        let after = text(read, &now, &none);
        assert!(after.starts_with(read));
    }

    #[test]
    fn an_empty_follow_is_declared_only_when_it_must_be() {
        let mut now = now();
        now.notes.destination = None;
        let none = Answers {
            follow: edit(&now, &[0, 1], &[]),
            ..asked()
        };
        assert!(text("", &now, &none).contains("follow = []"));
        let mut only = now.clone();
        only.follow = file(1);
        only.list = vec![held(CLAUDE, "session")];
        only.ask = true;
        let read = "[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n";
        let last = Answers {
            follow: edit(&only, &[0], &[]),
            ..asked()
        };
        let after = text(read, &only, &last);
        assert!(after.contains("follow = []"));
        assert!(!after.contains("[[follow]]"));
        let mut empty = now.clone();
        empty.follow = file(1);
        empty.list = Vec::new();
        let array = "follow = [\n  # nothing yet\n]\n";
        let answers = Answers {
            switches: vec![("setup.agy.enabled", false)],
            ..asked()
        };
        let after = text(array, &empty, &answers);
        assert!(after.starts_with(array), "{after}");
    }

    #[test]
    fn an_empty_list_setup_wrote_is_filled_again() {
        let read = "# a\nfollow = []\n# b\n";
        let mut now = now();
        now.ask = true;
        now.follow = file(2);
        now.list = Vec::new();
        now.notes.destination = None;
        let folder = Answers {
            follow: edit(&now, &[], &[vault()]),
            ..asked()
        };
        let after = text(read, &now, &folder);
        assert_eq!(
            after,
            "# a\n# b\n\n[[follow]]\npath = \"/home/me/vault\"\nkind = \"markdown\"\n"
        );
        assert_eq!(
            bilbo_settings::edit::declares(after.as_bytes(), super::LIST),
            bilbo_settings::edit::Declared::Tables(1)
        );
        let tool = Answers {
            follow: edit(&now, &[], &[follow_of(CLAUDE, "session")]),
            ..asked()
        };
        let after = text(read, &now, &tool);
        assert_eq!(
            after,
            "# a\n# b\n\n[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n"
        );
        let nothing = Answers {
            switches: vec![("setup.agy.enabled", false)],
            ..asked()
        };
        assert!(text(read, &now, &nothing).contains("follow = []"));

        let written = "setup.notes = \"\"\nfollow = []\n";
        let config = Path::new("/c.toml");
        let kinds = crate::kind_keys();
        let groups = crate::provider_keys();
        let vars = |asked: &str| match asked {
            "BILBO_CONFIG" => Some(OsString::from("/c.toml")),
            "HOME" => Some(OsString::from("/home/me")),
            _ => None,
        };
        for (answers, table) in [
            (
                &folder,
                "[[follow]]\npath = \"/home/me/vault\"\nkind = \"markdown\"\n",
            ),
            (
                &tool,
                "[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n",
            ),
        ] {
            let after = text(written, &now, answers);
            assert_eq!(after, format!("setup.notes = \"\"\n\n{table}"), "{after}");
            let (seen, unseen) = views(after.as_bytes(), config, &vars, &vars, &kinds, &groups)
                .expect("the bytes load");
            assert_eq!(seen.follow.value.len(), 1);
            assert_eq!(unseen.follow.value, seen.follow.value);
        }
        let loaded = |after: &str| {
            views(after.as_bytes(), config, &vars, &vars, &kinds, &groups)
                .expect("the bytes load")
                .0
                .follow
                .value
        };
        assert_eq!(
            loaded(&text(read, &now, &folder)),
            [held("/home/me/vault", "markdown")]
        );
        assert_eq!(loaded(&text(read, &now, &tool)), [held(CLAUDE, "session")]);
        for refused in [
            "follow = [] # none\n",
            "follow = [{ path = \"/x\", kind = \"markdown\" }]\n",
        ] {
            let mut held = now.clone();
            held.list = Vec::new();
            let again = Answers {
                follow: edit(&held, &[], &[vault()]),
                ..asked()
            };
            assert!(built(refused, &held, &again).is_err(), "{refused}");
        }
    }

    #[test]
    fn the_notes_folders_follow_rides_with_any_save() {
        let read = "[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/home/me/.codex/sessions\"\nkind = \"session\"\n";
        let mut now = now();
        now.follow = file(1);
        let other = "/home/me/other-notes";
        let answers = Answers {
            switches: vec![("setup.agy.enabled", false)],
            follow: with_notes(edit(&now, &[1], &[follow_of(other, "markdown")]), other),
            ..asked()
        };
        let after = text(read, &now, &answers);
        assert!(
            after.ends_with("[[follow]]\npath = \"/home/me/other-notes\"\nkind = \"markdown\"\n"),
            "{after}"
        );
        assert!(!after.contains(".codex/sessions"), "{after}");
        let none = Answers {
            switches: vec![("setup.agy.enabled", false)],
            follow: edit(&now, &[1], &[]),
            ..asked()
        };
        let after = text(read, &now, &none);
        assert!(!after.contains("bilbo/notes"));

        let mut asking = now.clone();
        asking.ask = true;
        let alone = Answers {
            follow: with_notes(edit(&asking, &[], &[follow_of(OWN, "markdown")]), OWN),
            ..asked()
        };
        let made = built(read, &asking, &alone).expect("built");
        assert!(made.bytes.is_some(), "the follow alone is a reason to save");
        assert_eq!(made.followed, Some(path(OWN)));
        let made = built(read, &asking, &asked()).expect("built");
        assert_eq!(made.bytes, None);
        let inline = "follow = [{ path = \"/home/me/.claude/projects\", kind = \"session\" }]\n";
        let made = built(inline, &asking, &asked()).expect("no refusal");
        assert_eq!(made.bytes, None);
    }

    #[test]
    fn the_new_bytes_must_load_for_the_run_and_for_the_unit() {
        let config = Path::new("/c.toml");
        let kinds = crate::kind_keys();
        let groups = crate::provider_keys();
        let named = |home: bool, enabled: Option<&'static str>| {
            move |asked: &str| match asked {
                "BILBO_CONFIG" => Some(OsString::from("/c.toml")),
                "HOME" if home => Some(OsString::from("/home/me")),
                "BILBO_DERIVE_ENABLED" => enabled.map(OsString::from),
                _ => None,
            }
        };
        let (run, unit) = (named(true, None), named(false, None));
        let failed = views(b"", config, &run, &unit, &kinds, &groups).expect_err("the unit");
        let alone = crate::console::settings::load(&unit, &|_| Ok(Vec::new()), &kinds, &groups)
            .expect_err("the unit alone");
        assert_eq!(failed.to_string(), alone.to_string());

        let (run, unit) = (named(true, Some("true")), named(true, None));
        let (seen, unseen) = views(
            b"[derive]\nenabled = false\nin = [\"garden\"]\n",
            config,
            &run,
            &unit,
            &kinds,
            &groups,
        )
        .expect("both load");
        assert!(seen.derive.enabled.value);
        assert!(!unseen.derive.enabled.value);
        assert_eq!(seen.derive.named.value, ["garden"]);
        assert_eq!(unseen.derive.named.value, ["garden"]);
    }

    #[test]
    fn the_save_says_when_it_adds_the_notes_folders_follow() {
        let read = "[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/home/me/.codex/sessions\"\nkind = \"session\"\n";
        let mut now = now();
        now.follow = file(1);
        let adding = Answers {
            switches: vec![("setup.agy.enabled", false)],
            follow: with_notes(edit(&now, &[], &[follow_of(OWN, "markdown")]), OWN),
            ..asked()
        };
        let made = built(read, &now, &adding).expect("built");
        assert!(made.bytes.is_some());
        assert_eq!(made.followed, Some(path(OWN)));

        let switch = Answers {
            switches: vec![("setup.agy.enabled", false)],
            ..asked()
        };
        let made = built(read, &now, &switch).expect("built");
        assert!(made.bytes.is_some());
        assert_eq!(made.followed, None);

        let nothing = Answers {
            switches: vec![("setup.agy.enabled", true)],
            ..asked()
        };
        let mut asking = now.clone();
        asking.ask = true;
        let made = built(read, &asking, &nothing).expect("built");
        assert!(made.bytes.is_none());
        assert_eq!(made.followed, None);
    }

    #[test]
    fn a_refusal_gives_the_lines_to_set_by_hand() {
        let read = "[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/home/me/.codex/sessions\"\nkind = \"session\"\n";
        let mut now = now();
        now.follow = file(1);
        now.ask = true;
        now.notes.destination = None;
        let answers = Answers {
            follow: edit(&now, &[1], &[vault()]),
            switches: vec![("setup.agy.enabled", false)],
            ..asked()
        };
        assert_eq!(
            built(read, &now, &answers).expect("built").lines,
            [
                "setup.agy.enabled = false",
                "take out the [[follow]] table of /home/me/.codex/sessions, kind session",
                "add these lines to it:",
                "[[follow]]\npath = \"/home/me/vault\"\nkind = \"markdown\"",
            ]
        );
        {
            use crate::console::view::View;
            let long_path = format!("/home/me/{}", "a".repeat(50));
            let answers = Answers {
                follow: edit(&now, &[1], &[follow_of(&long_path, "markdown")]),
                switches: vec![("setup.agy.enabled", false)],
                ..asked()
            };
            let made = built(read, &now, &answers).expect("built");
            let mut lines = made.lines.clone();
            lines.push(crate::setup::texts::BY_HAND_NOT_SAVED.to_owned());
            let said = crate::setup::texts::refused(
                std::path::Path::new("/c/config.toml"),
                "it is locked",
                &lines,
                &made.toml,
            );
            let narrow = View {
                columns: 40,
                ..View::HUMAN
            };
            let shown = said.human_lines(&narrow);
            let whole = format!("path = \"{long_path}\"");
            assert!(shown.contains(&format!("   {whole}")), "{shown:?}");
            let ask = shown
                .iter()
                .find(|line| line.contains("bilbo setup --ask"))
                .expect("the retry line");
            let before = ask.split("\x1b[36m").next().unwrap_or_default();
            assert_eq!(
                before.matches("\x1b[2m").count(),
                before.matches("\x1b[22m").count(),
                "{ask:?}"
            );
            assert!(ask.contains("\x1b[36mbilbo setup --ask\x1b[39m"), "{ask:?}");
            let roomy = said.human_lines(&View::HUMAN);
            assert!(
                roomy
                    .iter()
                    .any(|line| line.contains("\x1b[22m\x1b[36mbilbo setup --ask\x1b[39m\x1b[2m")),
                "{roomy:?}"
            );
            let plain = said.plain_lines();
            assert_eq!(
                plain,
                [
                    "bilbo: cannot save the answers in /c/config.toml: it is locked; set them by hand:".to_owned(),
                    "bilbo: setup.agy.enabled = false".to_owned(),
                    "bilbo: take out the [[follow]] table of /home/me/.codex/sessions, kind session".to_owned(),
                    "bilbo: add these lines to it:".to_owned(),
                    "bilbo: [[follow]]".to_owned(),
                    format!("bilbo: {whole}"),
                    "bilbo: kind = \"markdown\"".to_owned(),
                    format!("bilbo: {}", crate::setup::texts::BY_HAND_NOT_SAVED),
                ]
            );
            assert!(plain.contains(&format!("bilbo: {whole}")));
            assert_eq!(
                plain.last().map(String::as_str),
                Some(format!("bilbo: {}", crate::setup::texts::BY_HAND_NOT_SAVED).as_str())
            );
        }
        let mut fresh = now.clone();
        fresh.follow = Origin::Default;
        let ends_empty = Answers {
            follow: edit(&fresh, &[0, 1], &[]),
            ..asked()
        };
        assert_eq!(
            built("", &fresh, &ends_empty).expect("built").lines,
            ["follow = []"]
        );
        let mut none_held = now.clone();
        none_held.list = Vec::new();
        let vault = Answers {
            follow: edit(&none_held, &[], &[vault()]),
            ..asked()
        };
        assert_eq!(
            built("follow = []\n", &none_held, &vault)
                .expect("built")
                .lines,
            [
                "take out the line follow = [] first",
                "add these lines to it:",
                "[[follow]]\npath = \"/home/me/vault\"\nkind = \"markdown\"",
            ]
        );
        let inline = "follow = [{ path = \"/home/me/.claude/projects\", kind = \"session\" }]\n";
        let refusal = built(inline, &now, &answers).expect_err("refused");
        assert_eq!(
            refusal.details,
            [
                "setup.agy.enabled = false",
                "take out of the follow array the item of /home/me/.codex/sessions, kind session",
                "add this table to its follow array:",
                "{ path = \"/home/me/vault\", kind = \"markdown\" }",
            ]
        );
    }

    use crate::setup::machine::{Flags, Machine, go};
    use crate::setup::screen::{self as sc, Command, InForce, State};

    fn world(m: &sc::Now) -> Now {
        let mut base = now();
        base.ask = m.ask;
        base.sessions = m
            .tools
            .iter()
            .filter_map(|tool| {
                tool.sessions.clone().map(|path| SessionNow {
                    word: tool.word,
                    path,
                })
            })
            .collect();
        base.list = if m.declares {
            m.tables
                .iter()
                .map(|table| Follow {
                    path: table.path.clone(),
                    kind: table.kind.clone(),
                })
                .collect()
        } else {
            base.sessions
                .iter()
                .map(|session| held(&session.path.to_string_lossy(), "session"))
                .collect()
        };
        base.follow = if m.declares { file(1) } else { Origin::Default };
        base.notes.destination = m.notes.clone();
        base.notes.write = true;
        base
    }

    fn walked(parts: &[&str], tweak: impl FnOnce(&mut sc::Now)) -> (State, Now) {
        let machine = Machine::new(Flags::default());
        let mut shown = machine.now(false);
        tweak(&mut shown);
        if shown.tables.is_empty() && !shown.declares {
            shown.tables = shown
                .tools
                .iter()
                .filter_map(|tool| tool.sessions.clone())
                .map(|path| sc::Table {
                    path,
                    kind: Some("session".to_owned()),
                    folder: true,
                    guarded: false,
                })
                .collect();
        }
        let around = world(&shown);
        (go(&machine, shown, parts), around)
    }

    fn written(parts: &[&str], tweak: impl FnOnce(&mut sc::Now)) -> (Answers, String) {
        let (state, around) = walked(parts, tweak);
        let command = Some(vec!["/bin/sh".to_owned(), "-c".to_owned(), "x".to_owned()]);
        let answers = super::of(&state, &around, command);
        let bytes = text("", &around, &answers);
        (answers, bytes)
    }

    const NO: [&str; 4] = ["enter", "n", "n", "enter"];
    const API: [&str; 8] = [
        "enter",
        "n",
        "y",
        "down",
        "enter",
        "sk-test-PLUM-7391",
        "enter",
        "enter",
    ];

    fn read_text(
        read: &str,
        parts: &[&str],
        tweak: impl FnOnce(&mut sc::Now),
        adjust: impl FnOnce(&mut Now),
    ) -> (Answers, Now, Result<Built, Refusal>) {
        let (mut state, mut around) = walked(parts, tweak);
        adjust(&mut around);
        if around.notes.destination.is_none() {
            let mut shown = (*state.now).clone();
            shown.notes = None;
            state.now = std::sync::Arc::new(shown);
        }
        let answers = super::of(&state, &around, Some(vec!["/bin/sh".to_owned()]));
        let built = built(read, &around, &answers);
        (answers, around, built)
    }

    fn started(read: &str) -> impl Fn(&mut Now) + '_ {
        move |around| {
            let vars = |name: &str| match name {
                "BILBO_CONFIG" => Some(OsString::from("/c.toml")),
                "HOME" => Some(OsString::from("/Users/you")),
                _ => None,
            };
            let (seen, _) = views(
                read.as_bytes(),
                Path::new("/c.toml"),
                &vars,
                &vars,
                &crate::kind_keys(),
                &crate::provider_keys(),
            )
            .expect("the start file loads");
            let real = crate::offers(&seen, &vars).expect("offers");
            around.ai.enabled = seen.derive.enabled.value;
            around.ai.provider = seen.llm.provider.value.clone();
            for (mine, held) in around.ai.offers.iter_mut().zip(real.offers) {
                mine.via_now = held.via_now;
                mine.via_set = held.via_set;
                if let (Some(mine), Some(held)) = (&mut mine.command, &held.command) {
                    mine.value = held.value.clone();
                    mine.set = held.set;
                }
                if let (Some(mine), Some(held)) = (&mut mine.tool, &held.tool) {
                    mine.set = held.set;
                }
            }
        }
    }

    fn whole(
        read: &str,
        parts: &[&str],
        tweak: impl FnOnce(&mut sc::Now),
        adjust: impl FnOnce(&mut Now),
    ) -> String {
        let start = started(read);
        let (_, _, built) = read_text(read, parts, tweak, |around| {
            start(around);
            adjust(around);
        });
        String::from_utf8(built.expect("built").bytes.expect("a save")).expect("utf8")
    }

    #[test]
    fn each_answer_writes_its_keys() {
        let (answers, _) = written(&NO, |_| {});
        assert_eq!(
            answers.switches,
            [
                ("setup.claude.enabled", true),
                ("setup.codex.enabled", true),
                ("setup.agy.enabled", true)
            ]
        );
        let row = |bytes: String, want: &str| assert_eq!(bytes, want, "{bytes:?}");
        row(
            whole("", &NO, |_| {}, |_| {}),
            "[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = true\n\n[setup.agy]\nenabled = true\n\n[setup]\nnotes = \"/Users/you/.local/share/bilbo/notes\"\n\n[derive]\nenabled = false\n\n[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.local/share/bilbo/notes\"\nkind = \"markdown\"\n",
        );
        row(
            whole("", &["enter", "n", "y", "enter", "enter"], |_| {}, |_| {}),
            "[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = true\n\n[setup.agy]\nenabled = true\n\n[setup]\nnotes = \"/Users/you/.local/share/bilbo/notes\"\n\n[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"tool\"\n\n[llm.anthropic.tool]\nprogram = '/home/me/.local/bin/claude'\n\n[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.local/share/bilbo/notes\"\nkind = \"markdown\"\n",
        );
        row(
            whole("", &API, |_| {}, |_| {}),
            "[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = true\n\n[setup.agy]\nenabled = true\n\n[setup]\nnotes = \"/Users/you/.local/share/bilbo/notes\"\n\n[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"api\"\n\n[llm.anthropic.api]\nkey_command = ['/bin/sh']\n\n[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.local/share/bilbo/notes\"\nkind = \"markdown\"\n",
        );
        let mut empty = API.to_vec();
        empty.remove(5);
        let own = "[llm.anthropic.api]\nkey_command = ['x']\n";
        row(
            whole(
                own,
                &empty,
                |shown| shown.model.providers[0].command = Command::Own,
                |_| {},
            ),
            "[llm.anthropic.api]\nkey_command = ['x']\n\n[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = true\n\n[setup.agy]\nenabled = true\n\n[setup]\nnotes = \"/Users/you/.local/share/bilbo/notes\"\n\n[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"api\"\n\n[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.local/share/bilbo/notes\"\nkind = \"markdown\"\n",
        );
        row(
            whole("", &empty, |_| {}, |_| {}),
            "[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = true\n\n[setup.agy]\nenabled = true\n\n[setup]\nnotes = \"/Users/you/.local/share/bilbo/notes\"\n\n[derive]\nenabled = false\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"api\"\n\n[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.local/share/bilbo/notes\"\nkind = \"markdown\"\n",
        );
        let by_tool = "[derive]\nenabled = false\n\n[llm]\nprovider = \"openai\"\n\n[llm.openai]\nvia = \"tool\"\n";
        row(
            whole(
                by_tool,
                &["enter", "n", "y", "enter", "enter"],
                |shown| {
                    shown.model.in_force = InForce::Login("openai");
                    shown.model.enabled = false;
                },
                |_| {},
            ),
            "[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"openai\"\n\n[llm.openai]\nvia = \"tool\"\n\n[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = true\n\n[setup.agy]\nenabled = true\n\n[setup]\nnotes = \"/Users/you/.local/share/bilbo/notes\"\n\n[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.local/share/bilbo/notes\"\nkind = \"markdown\"\n",
        );
        let (answers, _) = written(
            &[" ", "down", " ", "down", " ", "enter", "n", "enter"],
            |_| {},
        );
        assert!(answers.ai.is_none());
    }

    #[test]
    fn one_decision_of_the_follow_list_is_read_by_the_questions_the_box_and_the_save() {
        let two = "[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n";
        let sessions_line = "Keep a copy of your Claude Code and Codex sessions on this machine";
        let notes_table = "[[follow]]\npath = \"/Users/you/Notes\"\nkind = \"markdown\"\n";
        let claude = "session:/Users/you/.claude/projects".to_owned();
        let codex = "session:/Users/you/.codex/sessions".to_owned();
        let notes = "markdown:/Users/you/Notes".to_owned();
        let agy_off = "[setup.agy]\nenabled = false\n";
        let none_kept = "Collect no new sessions";
        let expected =
            |declared: bool, name: &str| -> (bool, Vec<String>, &str, bool, Option<String>) {
                let defaults = vec![claude.clone(), codex.clone()];
                match (declared, name) {
                    (false, "agy unchecked") => (
                        false,
                        defaults,
                        sessions_line,
                        true,
                        Some(agy_off.to_owned()),
                    ),
                    (false, "~/Notes checked") => (
                        true,
                        vec![notes.clone()],
                        none_kept,
                        false,
                        Some(notes_table.to_owned()),
                    ),
                    (false, _) => (false, defaults, sessions_line, true, None),
                    (true, "agy unchecked") => (
                        false,
                        defaults,
                        sessions_line,
                        true,
                        Some(format!("{two}\n{agy_off}")),
                    ),
                    (true, "~/Notes checked") => (
                        true,
                        vec![claude.clone(), codex.clone(), notes.clone()],
                        sessions_line,
                        true,
                        Some(format!("{two}\n{notes_table}")),
                    ),
                    (true, _) => (false, defaults, sessions_line, true, None),
                }
            };
        let walks: [(&str, &[&str]); 4] = [
            ("agy unchecked", &[" ", "enter", "enter"]),
            ("~/Notes left unchecked", &["enter", "y", "enter"]),
            ("~/Notes checked", &["enter", "y", "down", " ", "enter"]),
            ("nothing changed", &["enter", "enter"]),
        ];
        for declared in [false, true] {
            for (name, parts) in walks {
                let tweak = |shown: &mut sc::Now| {
                    shown.ask = true;
                    shown.notes = None;
                    for tool in &mut shown.tools {
                        tool.found = tool.word == "agy";
                        if tool.found {
                            tool.sessions = None;
                        }
                    }
                    if declared {
                        shown.declares = true;
                        shown.tables = shown
                            .tools
                            .iter()
                            .filter_map(|tool| tool.sessions.clone())
                            .map(|path| sc::Table {
                                path,
                                kind: Some("session".to_owned()),
                                folder: true,
                                guarded: false,
                            })
                            .collect();
                    }
                };
                let read = if declared { two } else { "" };
                let (state, mut around) = walked(parts, tweak);
                around.notes.write = false;
                let answers = super::of(&state, &around, None);
                let followed = crate::setup::plan::follows(&state);
                let boxed = crate::setup::plan::lines(&state);
                let bytes = built(read, &around, &answers)
                    .expect("built")
                    .bytes
                    .map(|bytes| String::from_utf8(bytes).expect("utf8"));
                let list: Vec<String> = followed
                    .list
                    .iter()
                    .map(|table| {
                        format!(
                            "{}:{}",
                            table.kind.as_deref().unwrap_or("-"),
                            table.path.display()
                        )
                    })
                    .collect();
                let (owed, kept, box_line, due, written) = expected(declared, name);
                let said = boxed
                    .iter()
                    .find(|line| line.starts_with("Keep a copy of your") || **line == none_kept)
                    .map(String::as_str);
                assert_eq!(
                    (followed.owed, &list, said, state.q == sc::Q::Model),
                    (owed, &kept, Some(box_line), due),
                    "{declared} {name}"
                );
                assert_eq!(bytes, written, "{declared} {name}");
            }
        }
    }

    #[test]
    fn unchecking_only_the_tool_with_no_sessions_leaves_the_follow_list_alone() {
        let only_agy = |shown: &mut sc::Now| {
            shown.ask = true;
            shown.notes = None;
            for tool in &mut shown.tools {
                tool.found = tool.word == "agy";
                if tool.found {
                    tool.sessions = None;
                }
            }
        };
        let (state, around) = walked(&[" ", "enter", "enter"], only_agy);
        let boxed = crate::setup::plan::lines(&state);
        assert!(
            boxed
                .iter()
                .any(|line| line.starts_with("Keep a copy of your Claude Code and Codex")),
            "{boxed:?}"
        );
        assert_eq!(state.q, sc::Q::Model);
        let command = Some(vec!["/bin/sh".to_owned(), "-c".to_owned(), "x".to_owned()]);
        let answers = super::of(&state, &around, command);
        assert_eq!(
            text("", &around, &answers),
            "[setup.agy]\nenabled = false\n"
        );
    }

    #[test]
    fn a_first_save_writes_antigravitys_table_though_its_switch_is_set() {
        let read = "[setup.agy]\nenabled = true\n";
        let tweak = |shown: &mut sc::Now| {
            shown.notes = None;
            for tool in &mut shown.tools {
                if tool.word == "agy" {
                    tool.switch = sc::Decided::Set;
                }
            }
        };
        let quiet = |around: &mut Now| {
            around.notes.write = false;
            around.notes.destination = None;
        };
        let (state, _) = walked(&NO, tweak);
        let listed: Vec<&str> = state.listed().iter().map(|tool| tool.word).collect();
        assert_eq!(listed, ["claude", "codex"]);
        let bytes = whole(read, &NO, tweak, quiet);
        assert!(bytes.starts_with(read), "{bytes:?}");
        assert_eq!(bytes.matches("[setup.agy]").count(), 1, "{bytes:?}");
        assert!(
            bytes.ends_with(
                "\n\n[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n"
            ),
            "{bytes:?}"
        );
    }

    #[test]
    fn unchecking_antigravity_takes_its_table_out_and_writes_its_switch() {
        let read = "[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n";
        let tweak = |shown: &mut sc::Now| {
            shown.ask = true;
            shown.notes = None;
            shown.declares = true;
            shown.tables = shown
                .tools
                .iter()
                .filter_map(|tool| tool.sessions.clone())
                .map(|path| sc::Table {
                    path,
                    kind: Some("session".to_owned()),
                    folder: true,
                    guarded: false,
                })
                .collect();
        };
        let parts = ["down", "down", " ", "enter", "enter", "enter", "enter"];
        let (_, _, built) = read_text(read, &parts, tweak, |around| {
            around.notes.write = false;
            around.notes.destination = None;
        });
        let bytes = String::from_utf8(built.expect("built").bytes.expect("a save")).expect("utf8");
        assert_eq!(
            bytes,
            "[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[setup.agy]\nenabled = false\n"
        );
    }

    #[test]
    fn a_plain_run_records_and_ask_writes_what_differs() {
        let (answers, _) = written(&NO, |_| {});
        assert_eq!(answers.switches.len(), 3);
        let quiet = |around: &mut Now| {
            around.notes.write = false;
            around.notes.destination = None;
        };
        let (answers, _, built) = read_text(
            "",
            &["enter", "enter", "enter", "enter"],
            |shown| shown.ask = true,
            quiet,
        );
        assert!(answers.switches.is_empty(), "{answers:?}");
        assert_eq!(built.expect("built").bytes, None);
        let (_, _, built) = read_text(
            "setup.notes = \"\"\n",
            &["enter", "enter"],
            |shown| {
                shown.ask = true;
                for tool in &mut shown.tools {
                    tool.found = false;
                }
            },
            quiet,
        );
        assert_eq!(built.expect("built").bytes, None);
        let (state, _) = walked(&["enter"], |shown| {
            shown.ask = true;
            shown.notes = None;
            for tool in &mut shown.tools {
                tool.found = false;
            }
        });
        let boxed = crate::setup::plan::lines(&state);
        let vars = |name: &str| match name {
            "BILBO_CONFIG" => Some(OsString::from("/c.toml")),
            "HOME" => Some(OsString::from("/Users/you")),
            _ => None,
        };
        let (seen, _) = views(
            b"setup.notes = \"\"\n",
            Path::new("/c.toml"),
            &vars,
            &vars,
            &crate::kind_keys(),
            &crate::provider_keys(),
        )
        .expect("the bytes load");
        let kept: Vec<String> = seen
            .follow
            .value
            .iter()
            .filter(|follow| follow.kind.as_deref() == Some("session"))
            .filter_map(|follow| {
                state
                    .now
                    .tools
                    .iter()
                    .find(|tool| tool.sessions.as_deref() == Some(follow.path.as_path()))
            })
            .map(|tool| crate::setup::texts::name_of(tool.word).to_owned())
            .collect();
        assert_eq!(kept.len(), 3, "{kept:?}");
        let line = format!(
            "Keep a copy of your {} sessions on this machine",
            crate::setup::texts::join_and(&kept)
        );
        assert!(boxed.contains(&line), "{boxed:?}");
        assert!(!boxed.iter().any(|line| line == "Collect no new sessions"));
        assert_eq!(state.q, sc::Q::Model);
        let (_, _, built) = read_text(
            "",
            &["enter", "enter"],
            |shown| {
                shown.ask = true;
                for tool in &mut shown.tools {
                    tool.found = false;
                }
            },
            |_| {},
        );
        let owed =
            String::from_utf8(built.expect("built").bytes.expect("the owed follow")).expect("utf8");
        assert_eq!(
            owed,
            "[setup]\nnotes = \"/Users/you/.local/share/bilbo/notes\"\n\n[[follow]]\npath = \"/Users/you/.local/share/bilbo/notes\"\nkind = \"markdown\"\n"
        );
        let declares = |shown: &mut sc::Now| {
            shown.ask = true;
            shown.declares = true;
        };
        let (answers, _, built) =
            read_text("", &["enter", "enter", "enter", "enter"], declares, quiet);
        assert!(answers.follow.additions.is_empty());
        assert_eq!(built.expect("built").bytes, None);
        let (answers, _, built) = read_text(
            "",
            &[" ", " ", "enter", "enter", "enter", "enter"],
            declares,
            quiet,
        );
        assert!(answers.switches.is_empty(), "{answers:?}");
        assert_eq!(built.expect("built").bytes, None);
    }

    #[test]
    fn the_list_is_written_as_the_inputs_say() {
        let (_, bytes) = written(&["down", " ", "enter", "n", "n", "enter"], |_| {});
        assert!(
            bytes.contains("path = \"/Users/you/.claude/projects\""),
            "{bytes}"
        );
        assert!(!bytes.contains(".codex/sessions"), "{bytes}");
        assert!(
            bytes.contains("path = \"/Users/you/.local/share/bilbo/notes\""),
            "{bytes}"
        );
        let read = "# mine\n[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n";
        let declares = |shown: &mut sc::Now| {
            shown.declares = true;
            shown.tables = ["/Users/you/.claude/projects", "/Users/you/.codex/sessions"]
                .iter()
                .map(|path| sc::Table {
                    path: path.into(),
                    kind: Some("session".to_owned()),
                    folder: true,
                    guarded: false,
                })
                .collect();
        };
        let (_, around, built) = read_text(
            read,
            &["down", " ", "enter", "n", "enter"],
            declares,
            |_| {},
        );
        let after = String::from_utf8(built.expect("built").bytes.expect("bytes")).expect("utf8");
        assert!(
            after.starts_with(
                "# mine\n[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n"
            ),
            "{after}"
        );
        assert!(!after.contains(".codex/sessions"), "{after}");
        assert_eq!(around.list.len(), 2);
    }

    struct Held {
        spelt: &'static str,
        canonical: &'static str,
        kind: Option<&'static str>,
        folder: bool,
        guarded: bool,
    }

    fn held_at(spelt: &'static str, canonical: &'static str, kind: Option<&'static str>) -> Held {
        Held {
            spelt,
            canonical,
            kind,
            folder: true,
            guarded: false,
        }
    }

    fn start_of(tables: &[Held]) -> String {
        tables
            .iter()
            .map(|table| match table.kind {
                Some(kind) => format!(
                    "[[follow]]\npath = \"{}\"\nkind = \"{kind}\"\n\n",
                    table.spelt
                ),
                None => format!("[[follow]]\npath = \"{}\"\n\n", table.spelt),
            })
            .collect()
    }

    fn walk_tables(tables: &[Held], parts: &[&str], quiet: bool) -> (String, Option<String>) {
        let read = start_of(tables);
        let declares = |shown: &mut sc::Now| {
            shown.ask = true;
            shown.declares = true;
            shown.tables = tables
                .iter()
                .map(|table| sc::Table {
                    path: table.canonical.into(),
                    kind: table.kind.map(str::to_owned),
                    folder: table.folder,
                    guarded: table.guarded,
                })
                .collect();
        };
        let adjust = |around: &mut Now| {
            around.list = tables
                .iter()
                .map(|table| Follow {
                    path: table.spelt.into(),
                    kind: table.kind.map(str::to_owned),
                })
                .collect();
            if quiet {
                around.notes.write = false;
                around.notes.destination = None;
            }
        };
        let (_, _, built) = read_text(&read, parts, declares, adjust);
        let bytes = built
            .expect("built")
            .bytes
            .map(|bytes| String::from_utf8(bytes).expect("utf8"));
        (read, bytes)
    }

    #[test]
    fn every_table_of_a_folder_goes_in_one_call() {
        let spelt = || {
            [
                held_at(
                    "/Users/you/.claude/projects",
                    "/Users/you/.claude/projects",
                    Some("session"),
                ),
                held_at(
                    "/Users/you/link/projects",
                    "/Users/you/.claude/projects",
                    Some("session"),
                ),
            ]
        };
        let (_, after) = walk_tables(&spelt(), &[" ", "enter", "n", "enter"], true);
        assert_eq!(
            after.as_deref(),
            Some("follow = []\n\n[setup.claude]\nenabled = false\n")
        );
        let (_, after) = walk_tables(&spelt(), &["enter", "n", "n", "enter"], true);
        assert_eq!(after, None);
        let both = || {
            [
                held_at("/Users/you/work", "/Users/you/work", Some("markdown")),
                held_at("/Users/you/spare", "/Users/you/work", Some("markdown")),
            ]
        };
        let (_, after) = walk_tables(&both(), &["enter", "y", " ", "enter", "n", "enter"], true);
        assert_eq!(after.as_deref(), Some("follow = []\n"));
        let mixed = || {
            [
                held_at("/Users/you/work", "/Users/you/work", Some("markdown")),
                held_at("/Users/you/spare", "/Users/you/work", None),
            ]
        };
        let (_, after) = walk_tables(&mixed(), &["enter", "y", " ", "enter", "n", "enter"], true);
        assert_eq!(
            after.as_deref(),
            Some("[[follow]]\npath = \"/Users/you/spare\"\n\n")
        );
        let aside = || {
            [
                Held {
                    folder: false,
                    ..held_at("/Users/you/one.md", "/Users/you/one.md", Some("markdown"))
                },
                Held {
                    guarded: true,
                    folder: false,
                    ..held_at(
                        "/Users/you/Documents/vault",
                        "/Users/you/Documents/vault",
                        Some("markdown"),
                    )
                },
            ]
        };
        let (read, after) = walk_tables(&aside(), &["enter", "n", "n", "enter"], true);
        assert_eq!(after, None, "the file's bytes stay: {read:?}");
    }

    fn notes_vars<'a>(
        home: &'a str,
        config: &'a Path,
        extra: &'a [(&'a str, &'a str)],
    ) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name: &str| match name {
            "BILBO_CONFIG" => Some(config.as_os_str().to_owned()),
            "HOME" => Some(OsString::from(home)),
            other => extra
                .iter()
                .find(|(key, _)| *key == other)
                .map(|(_, value)| OsString::from(value.replace("/Users/you", home))),
        }
    }

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn scratch_home(test: &str) -> Folder {
        let base = std::env::temp_dir().canonicalize().expect("a temp folder");
        let mut attempt = 0;
        loop {
            let dir = base.join(format!("answers-{test}-{}-{attempt}", std::process::id()));
            match std::fs::create_dir(&dir) {
                Ok(()) => return Folder(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => attempt += 1,
                Err(error) => panic!("a scratch folder: {error}"),
            }
        }
    }

    struct Reloaded {
        notes: Option<PathBuf>,
        follows: Vec<Follow>,
    }

    fn notes_run(
        read: &str,
        extra: &[(&str, &str)],
        flag: Option<&str>,
    ) -> (Option<String>, Option<PathBuf>, Reloaded) {
        let folder = scratch_home("notes");
        let home = folder.0.display().to_string();
        let written = bilbo_settings::folder::show(&folder.0);
        let in_toml = &written[1..written.len() - 1];
        let into = |text: &str| text.replace("/Users/you", &home);
        let back = |text: &str| {
            text.replace(in_toml, "/Users/you")
                .replace(&home, "/Users/you")
        };
        let back_path = |found: &Path| PathBuf::from(back(&found.to_string_lossy()));
        let read = read.replace("/Users/you", in_toml);
        let read = read.as_str();
        let flag = flag.map(into);
        let flag = flag.as_deref();
        let config_file = folder.0.join("config.toml");
        let config = config_file.as_path();
        let vars = notes_vars(&home, config, extra);
        let (seen, _) = views(
            read.as_bytes(),
            config,
            &vars,
            &vars,
            &crate::kind_keys(),
            &crate::provider_keys(),
        )
        .expect("the start file loads");
        let none = bilbo_settings::file::File::default();
        let source = bilbo_settings::key::Source {
            var: &vars,
            file: &none,
        };
        let given = flag.map(str::to_owned);
        let notes = super::super::flagged(
            &seen.setup.notes,
            &crate::console::settings::SETUP_NOTES,
            &source,
            "--notes",
            given.as_ref(),
        )
        .expect("the flag parses");
        let decision = notes::decide(
            &super::super::decided(&notes),
            &seen.follow.value,
            "markdown",
            config,
        );
        let folder = (decision.plan != notes::Plan::Skip).then(|| decision.folder.clone());
        let mut around = now();
        around.list = seen.follow.value.clone();
        around.follow = seen.follow.origin.clone();
        around.notes.destination = folder.clone();
        around.notes.write = super::super::notes_written(&seen.setup.notes, folder.as_deref());
        let adding = match (&folder, decision.plan == notes::Plan::Save) {
            (Some(folder), true) => {
                let added = Follow {
                    path: notes::canonical_of(folder),
                    kind: Some("markdown".to_owned()),
                };
                let mut list = seen.follow.value.clone();
                list.push(added.clone());
                Planned {
                    owed: true,
                    list,
                    removals: Vec::new(),
                    additions: vec![added.clone()],
                    notes: Some(added.path),
                }
            }
            _ => Planned::default(),
        };
        let answers = Answers {
            notes: folder
                .as_ref()
                .filter(|_| around.notes.write)
                .map(|folder| Spelled {
                    given: folder.clone(),
                    canonical: notes::canonical_of(folder),
                }),
            follow: adding,
            ..asked()
        };
        let read = Read {
            present: true,
            bytes: read.as_bytes().to_vec(),
        };
        let made = build(&Request {
            keep: None,
            now: &around,
            answers: &answers,
            config,
            read: &read,
            table: &crate::remember::save::table,
            ruled: &crate::remember::save::ruled,
            verify: &|_| Ok(()),
            replace: &bilbo_settings::edit::replace,
            reread: &bilbo_settings::edit::read_regular,
            run: &|_| None,
            unit: &|_| None,
            kinds: &[],
            groups: &[],
        })
        .expect("built");
        let bytes = made
            .bytes
            .as_ref()
            .map(|bytes| back(&String::from_utf8(bytes.clone()).expect("utf8")));
        let reloaded = views(
            made.bytes.as_deref().unwrap_or(read.bytes.as_slice()),
            config,
            &vars,
            &vars,
            &crate::kind_keys(),
            &crate::provider_keys(),
        )
        .expect("the new bytes load")
        .0;
        let reloaded = Reloaded {
            notes: reloaded.setup.notes.value.as_deref().map(back_path),
            follows: reloaded
                .follow
                .value
                .iter()
                .map(|follow| Follow {
                    path: back_path(&follow.path),
                    kind: follow.kind.clone(),
                })
                .collect(),
        };
        (bytes, made.followed.as_deref().map(back_path), reloaded)
    }

    fn follows_at(seen: &Reloaded, folder: &str) -> bool {
        seen.follows
            .iter()
            .any(|follow| follow.kind.as_deref() == Some("markdown") && follow.path == path(folder))
    }

    #[test]
    fn the_agents_folder_is_what_the_skill_will_read() {
        let own = "/Users/you/.local/share/bilbo/notes";
        let defaults = "[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n";
        let table =
            |folder: &str| format!("[[follow]]\npath = \"{folder}\"\nkind = \"markdown\"\n");
        let (bytes, followed, seen) = notes_run("", &[], None);
        assert_eq!(
            bytes.as_deref(),
            Some(&format!("[setup]\nnotes = \"{own}\"\n\n{defaults}{}", table(own))[..])
        );
        assert_eq!(followed, Some(path(own)));
        assert_eq!(seen.notes, Some(path(own)));
        assert!(follows_at(&seen, own));

        let mine = "/Users/you/mine";
        let (bytes, followed, seen) = notes_run("", &[], Some(mine));
        assert_eq!(
            bytes.as_deref(),
            Some(&format!("[setup]\nnotes = \"{mine}\"\n\n{defaults}{}", table(mine))[..])
        );
        assert_eq!(followed, Some(path(mine)));
        assert_eq!(seen.notes, Some(path(mine)));
        assert!(follows_at(&seen, mine));

        let set = "[setup]\nnotes = \"/Users/you/set\"\n";
        let flagged = "/Users/you/flagged";
        let (bytes, followed, seen) = notes_run(set, &[], Some(flagged));
        assert_eq!(
            bytes.as_deref(),
            Some(
                &format!(
                    "[setup]\nnotes = \"{flagged}\"\n\n{defaults}{}",
                    table(flagged)
                )[..]
            )
        );
        assert_eq!(followed, Some(path(flagged)));
        assert_eq!(seen.notes, Some(path(flagged)));
        assert!(follows_at(&seen, flagged));

        let by_variable = [("BILBO_SETUP_NOTES", "/Users/you/vars")];
        let (bytes, followed, seen) = notes_run("", &by_variable, None);
        assert_eq!(
            bytes.as_deref(),
            Some(&format!("{defaults}{}", table("/Users/you/vars"))[..])
        );
        assert_eq!(followed, Some(path("/Users/you/vars")));
        assert_eq!(seen.notes, Some(path("/Users/you/vars")));
        assert!(follows_at(&seen, "/Users/you/vars"));

        let vault = table("/Users/you/vault");
        let (bytes, followed, seen) = notes_run(&vault, &[], None);
        assert_eq!(
            bytes.as_deref(),
            Some(&format!("{vault}\n[setup]\nnotes = \"{own}\"\n\n{}", table(own))[..])
        );
        assert_eq!(followed, Some(path(own)));
        assert_eq!(seen.notes, Some(path(own)));
        assert!(follows_at(&seen, own) && follows_at(&seen, "/Users/you/vault"));

        {
            use std::os::unix::ffi::OsStringExt;
            let folder = scratch_home("link");
            let alias = folder.0.join("li\"nk");
            let config = folder.0.join("config.toml");
            let odd = PathBuf::from(OsString::from_vec(
                [folder.0.as_os_str().as_encoded_bytes(), b"/caf\xff"].concat(),
            ));
            let (state, mut around) = walked(&NO, |shown| {
                shown.notes = Some(odd.clone());
                shown.declares = true;
                shown.tables = vec![sc::Table {
                    path: odd.clone(),
                    kind: Some("markdown".to_owned()),
                    folder: true,
                    guarded: false,
                }];
            });
            around.notes.destination = Some(alias.clone());
            around.notes.write = true;
            around.list = vec![Follow {
                path: alias.clone(),
                kind: Some("markdown".to_owned()),
            }];
            around.follow = file(1);
            let converted = super::of(&state, &around, None);
            let spelled = converted.notes.clone().expect("the notes answer");
            assert_eq!(
                (spelled.given.clone(), spelled.canonical.clone()),
                (alias.clone(), odd)
            );
            let read = format!(
                "[[follow]]\npath = {}\nkind = \"markdown\"\n",
                bilbo_settings::folder::show(&alias)
            );
            let made = built_at(&config, &read, &around, &converted).expect("built");
            let after = String::from_utf8(made.bytes.expect("bytes")).expect("utf8");
            assert!(!after.contains('\u{fffd}'), "{after}");
            assert!(after.contains("li\\\"nk"), "{after}");
            let vars = notes_vars(folder.0.to_str().expect("UTF-8"), &config, &[]);
            let (seen, _) = views(
                after.as_bytes(),
                &config,
                &vars,
                &vars,
                &crate::kind_keys(),
                &crate::provider_keys(),
            )
            .expect("the bytes load");
            assert_eq!(seen.setup.notes.value, Some(alias.clone()));
            assert!(
                seen.follow.value.iter().any(
                    |follow| follow.path == alias && follow.kind.as_deref() == Some("markdown")
                )
            );
        }
    }

    #[test]
    fn later_writes_derive_off_and_keeps_the_scope() {
        let read = "# mine\n[llm.anthropic.api]\nkey_command = ['x'] # setup's\n";
        let own = |shown: &mut sc::Now| {
            shown.ask = true;
            shown.model.providers[0].command = Command::Setup;
        };
        let held = |around: &mut Now| {
            around.notes.destination = None;
            around.notes.write = false;
            around.ai.enabled = true;
            if let Some(way) = &mut around.ai.offers[1].command {
                way.value = vec!["x".to_owned()];
            }
        };
        let (answers, _, built) = read_text(
            read,
            &["enter", "n", "y", "down", "enter", "enter", "enter"],
            own,
            held,
        );
        let ai = answers.ai.expect("a model answer");
        assert!(!ai.enabled);
        assert_eq!(ai.command, Some(Vec::new()));
        let after = String::from_utf8(built.expect("built").bytes.expect("bytes")).expect("utf8");
        assert!(
            after.starts_with("# mine\n[llm.anthropic.api]\nkey_command = []"),
            "{after}"
        );
        assert!(after.contains("enabled = false"), "{after}");
        let theirs = |shown: &mut sc::Now| {
            shown.ask = true;
            shown.model.providers[0].command = Command::Own;
        };
        let (answers, _, _) = read_text(
            read,
            &["enter", "n", "y", "down", "enter", "enter", "enter"],
            theirs,
            held,
        );
        assert_eq!(answers.ai.expect("a model answer").command, None);
    }

    #[test]
    fn a_yes_adds_the_session_kind_and_leaves_the_rest() {
        let read = "[derive]\nin = [\"garden\"]\n";
        let named = |shown: &mut sc::Now| shown.model.names = vec!["garden".to_owned()];
        let (answers, _, built) =
            read_text(read, &["enter", "n", "y", "enter", "enter"], named, |_| {});
        assert_eq!(
            answers.ai.expect("a model answer").all,
            Some(vec!["session".to_owned()])
        );
        let after = String::from_utf8(built.expect("built").bytes.expect("bytes")).expect("utf8");
        assert!(
            after.starts_with("[derive]\nin = [\"garden\"]\n"),
            "{after}"
        );
        assert!(after.contains("all = [\"session\"]"), "{after}");
        let markdown = |shown: &mut sc::Now| shown.model.all = vec!["markdown".to_owned()];
        let (answers, _, _) =
            read_text("", &["enter", "n", "y", "enter", "enter"], markdown, |_| {});
        assert_eq!(
            answers.ai.expect("a model answer").all,
            Some(vec!["markdown".to_owned(), "session".to_owned()])
        );
        let sends = |shown: &mut sc::Now| {
            shown.ask = true;
            shown.model.enabled = true;
            shown.model.in_force = InForce::Login("anthropic");
        };
        let quiet = |around: &mut Now| {
            around.notes.write = false;
            around.notes.destination = None;
            around.ai.enabled = true;
            around.ai.provider = "anthropic".to_owned();
            around.ai.offers[0].via_now = true;
            if let Some(tool) = &mut around.ai.offers[0].tool {
                tool.set = true;
            }
        };
        let (_, _, built) = read_text("", &["enter", "n", "enter", "enter", "enter"], sends, quiet);
        let after =
            String::from_utf8(built.expect("built").bytes.expect("the kind")).expect("utf8");
        assert!(after.contains("all = [\"session\"]"), "{after}");
        assert!(!after.contains("provider"), "{after}");
    }

    #[test]
    fn the_second_build_holds_nothing_of_the_model_part() {
        let read = "[derive]\nenabled = true\n[llm]\nprovider = \"anthropic\"\n[llm.anthropic]\nvia = \"tool\"\n";
        let mut around = now();
        around.ai.enabled = true;
        around.ai.provider = "anthropic".to_owned();
        let answers = Answers {
            switches: vec![("setup.agy.enabled", false)],
            ai: None,
            ..asked()
        };
        let after = text(read, &around, &answers);
        assert!(after.starts_with(read), "{after}");
        assert!(after.contains("[setup.agy]\nenabled = false"), "{after}");
    }

    #[test]
    fn a_no_with_nothing_else_is_written_as_an_empty_list() {
        let none = |shown: &mut sc::Now| {
            shown.notes = None;
            for tool in &mut shown.tools {
                tool.found = false;
            }
        };
        let (_, _, built) = read_text("setup.notes = \"\"\n", &["n", "enter"], none, |around| {
            around.notes.destination = None;
            around.notes.write = false;
        });
        let after = String::from_utf8(built.expect("built").bytes.expect("bytes")).expect("utf8");
        assert_eq!(after, "setup.notes = \"\"\nfollow = []\n");
        let vars = |name: &str| match name {
            "BILBO_CONFIG" => Some(OsString::from("/c.toml")),
            "HOME" => Some(OsString::from("/Users/you")),
            _ => None,
        };
        let (seen, _) = views(
            after.as_bytes(),
            Path::new("/c.toml"),
            &vars,
            &vars,
            &crate::kind_keys(),
            &crate::provider_keys(),
        )
        .expect("the bytes load");
        assert!(!matches!(seen.follow.origin, Origin::Default));
        assert!(seen.follow.value.is_empty());
        let machine = Machine::new(Flags::default());
        let mut next = machine.now(false);
        next.declares = !matches!(seen.follow.origin, Origin::Default);
        next.tools.iter_mut().for_each(|tool| tool.found = false);
        let state = go(&machine, next, &[]);
        assert_ne!(state.q, sc::Q::Notes);
    }

    #[test]
    fn an_account_kept_as_it_is_writes_no_provider() {
        let in_force = |shown: &mut sc::Now| {
            shown.ask = true;
            shown.model.in_force = InForce::Login("openai");
        };
        let quiet = |around: &mut Now| {
            around.notes.write = false;
            around.notes.destination = None;
        };
        let (_, _, built) = read_text("", &["enter", "n", "y", "enter", "enter"], in_force, quiet);
        let after = String::from_utf8(built.expect("built").bytes.expect("bytes")).expect("utf8");
        assert_eq!(after, "[derive]\nenabled = true\nall = [\"session\"]\n");
    }

    #[test]
    fn the_login_pins_its_program_only_when_newly_chosen() {
        let login = ["enter", "n", "y", "enter", "enter"];
        let by_tool = "[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"tool\"\n";
        let in_force = |shown: &mut sc::Now| {
            shown.model.enabled = true;
            shown.model.all = vec!["session".to_owned()];
            shown.model.in_force = InForce::Login("anthropic");
        };
        let quiet = |around: &mut Now| {
            around.notes.write = false;
            around.notes.destination = None;
        };
        let start = started(by_tool);
        let (_, _, built) = read_text(
            by_tool,
            &login,
            |shown| {
                in_force(shown);
                shown.ask = true;
            },
            |around| {
                start(around);
                quiet(around);
            },
        );
        assert_eq!(built.expect("built").bytes, None);
        let plain = whole(by_tool, &login, in_force, quiet);
        assert_eq!(
            plain,
            "[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"tool\"\n\n[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = true\n\n[setup.agy]\nenabled = true\n\n[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n"
        );
        let by_key = "[derive]\nenabled = true\n\n[llm]\nprovider = \"openai\"\n";
        let up = ["enter", "n", "y", "up", "up", "enter", "enter"];
        let moved = whole(
            by_key,
            &up,
            |shown| shown.model.in_force = InForce::Api("openai"),
            quiet,
        );
        assert_eq!(
            moved,
            "[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = true\n\n[setup.agy]\nenabled = true\n\n[llm.anthropic]\nvia = \"tool\"\n\n[llm.anthropic.tool]\nprogram = '/home/me/.local/bin/claude'\n\n[[follow]]\npath = \"/Users/you/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/Users/you/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n"
        );
    }
}
