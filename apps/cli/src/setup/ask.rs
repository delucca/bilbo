use std::collections::HashMap;
use std::io::BufRead;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use bilbo_derive::keys::{Item, item};
use bilbo_entries::follows::Follow;
use bilbo_llm::model::Way;
use bilbo_settings::folder;
use bilbo_settings::key::{Key, Origin};
use bilbo_setup::suggest::Suggestion;

use super::question::{self, Count, and_list};
use crate::console::answer::{Line, line};
use crate::console::env::Env;
use crate::console::message::{Message, sanitize, shell_word};
use crate::console::outcome::Failure;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spelled {
    pub given: PathBuf,
    pub canonical: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ToolNow {
    pub word: &'static str,
    pub switch: &'static Key<bool>,
    pub found: bool,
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
    pub origin: Origin,
    pub variable: bool,
    pub held: Option<PathBuf>,
    pub destination: Option<PathBuf>,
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
    pub text: String,
    pub provider: &'static str,
    pub way: Way,
    pub via_key: &'static str,
    pub via: String,
    pub via_now: bool,
    pub model_key: &'static str,
    pub model: String,
    pub now: bool,
    pub command: Option<CommandWay>,
    pub tool: Option<ToolWay>,
}

#[derive(Debug, Clone)]
pub struct AiNow {
    pub undecided: bool,
    pub variable: Option<(&'static str, &'static str)>,
    pub enabled_key: &'static str,
    pub enabled: bool,
    pub provider_key: &'static str,
    pub provider: String,
    pub names_key: &'static str,
    pub names: Vec<String>,
    pub names_set: bool,
    pub offers: Vec<Offer>,
    pub way: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct Now {
    pub ask: bool,
    pub root: PathBuf,
    pub shell: String,
    pub session: String,
    pub markdown: String,
    pub tools: [ToolNow; 3],
    pub follow: Origin,
    pub sessions: Vec<SessionNow>,
    pub list: Vec<Follow>,
    pub own: PathBuf,
    pub notes: NotesNow,
    pub ai: AiNow,
}

#[derive(Debug, Clone)]
pub struct Offered {
    pub offers: Vec<Offer>,
    pub way: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    Folder { canonical: PathBuf },
    Not,
    Unreadable(String),
}

pub trait Looks {
    fn count(&self, folder: &Path, kind: &str) -> Count;
    fn suggestions(&self, taken: &[PathBuf]) -> Vec<Suggestion>;
    fn canonical(&self, path: &Path) -> PathBuf;
    fn probe(&self, path: &Path) -> Result<Probe, Failure>;
    fn inside(&self, path: &Path) -> Result<bool, Failure>;
    fn refuses(&self, folder: &Path, list: &[Follow]) -> Option<String>;
    fn kept_out(&self, path: &Path) -> Option<PathBuf>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub taken: bool,
    pub places: Vec<usize>,
    pub canonical: PathBuf,
}

impl Session {
    pub fn removal(&self) -> bool {
        !self.taken && !self.places.is_empty()
    }

    pub fn addition(&self) -> bool {
        self.taken && self.places.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ai {
    pub enabled: bool,
    pub offer: Option<usize>,
    pub program: Option<String>,
    pub names: Option<Vec<String>>,
    pub command: Option<Vec<String>>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Answers {
    pub asked: bool,
    pub switches: Vec<(&'static str, bool)>,
    pub sessions: Vec<Session>,
    pub folders: Vec<Spelled>,
    pub notes: Option<Spelled>,
    pub ai: Option<Ai>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    Done(Box<Answers>),
    Ended,
}

enum Halt {
    Ended,
    Failed(Failure),
}

impl From<Failure> for Halt {
    fn from(failure: Failure) -> Halt {
        Halt::Failed(failure)
    }
}

type Step<T> = Result<T, Halt>;

enum Taking {
    Added(Spelled),
    Silent,
    Refused(Message),
}

struct Choice {
    spelled: Spelled,
    own: bool,
}

struct Entry {
    path: PathBuf,
    canonical: PathBuf,
    kind: Option<String>,
}

fn numbers(text: &str, most: usize) -> Result<Vec<usize>, String> {
    match picks(text, most) {
        (found, None) => Ok(found),
        (_, Some(part)) => Err(part),
    }
}

fn picks(text: &str, most: usize) -> (Vec<usize>, Option<String>) {
    if text == "0" {
        return (Vec::new(), None);
    }
    let parts: Vec<&str> = text
        .split([' ', ','])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        return (Vec::new(), Some(text.to_owned()));
    }
    let mut found = Vec::new();
    for part in parts {
        match part.parse::<usize>() {
            Ok(number) if (1..=most).contains(&number) => {
                if !found.contains(&number) {
                    found.push(number);
                }
            }
            _ => return (found, Some(part.to_owned())),
        }
    }
    (found, None)
}

fn all_numbers(text: &str) -> bool {
    let mut parts = text.split([' ', ',']).filter(|part| !part.is_empty());
    let first = parts.next();
    first.is_some()
        && std::iter::once(first.unwrap_or_default())
            .chain(parts)
            .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn one_number(text: &str, most: usize) -> Option<usize> {
    text.parse::<usize>()
        .ok()
        .filter(|number| (1..=most).contains(number))
}

fn control(path: &Path) -> Option<char> {
    String::from_utf8_lossy(path.as_os_str().as_bytes())
        .chars()
        .find(|found| found.is_control())
}

fn markdown_held(list: &[Entry], markdown: &str, canonical: &Path) -> bool {
    list.iter()
        .any(|held| held.canonical == canonical && held.kind.as_deref() == Some(markdown))
}

struct Run<'a> {
    env: &'a mut Env,
    input: &'a mut dyn BufRead,
    now: &'a Now,
    looks: &'a dyn Looks,
    answers: Answers,
    seen: HashMap<PathBuf, PathBuf>,
}

pub fn ask(
    env: &mut Env,
    input: &mut dyn BufRead,
    now: &Now,
    looks: &dyn Looks,
) -> Result<Asked, Failure> {
    let mut run = Run {
        env,
        input,
        now,
        looks,
        answers: Answers::default(),
        seen: HashMap::new(),
    };
    match run.all() {
        Ok(()) => Ok(Asked::Done(Box::new(run.answers))),
        Err(Halt::Ended) => Ok(Asked::Ended),
        Err(Halt::Failed(failure)) => Err(failure),
    }
}

impl Run<'_> {
    fn say(&mut self, message: &Message) {
        (self.env.notice)(message);
    }

    fn put(&mut self, message: &Message) -> Step<String> {
        self.answers.asked = true;
        loop {
            self.say(message);
            match line(self.input)? {
                Line::End => return Err(Halt::Ended),
                Line::NotText => self.say(&question::not_text()),
                Line::Text(text) => return Ok(text),
            }
        }
    }

    fn canon(&mut self, path: &Path) -> PathBuf {
        if let Some(found) = self.seen.get(path) {
            return found.clone();
        }
        let found = self.looks.canonical(path);
        self.seen.insert(path.to_path_buf(), found.clone());
        found
    }

    fn spelled(&mut self, path: &Path) -> Spelled {
        Spelled {
            given: path.to_path_buf(),
            canonical: self.canon(path),
        }
    }

    fn effective(&mut self) -> Vec<Entry> {
        let now = self.now;
        now.list
            .iter()
            .map(|held| Entry {
                path: held.path.clone(),
                canonical: self.canon(&held.path),
                kind: held.kind.clone(),
            })
            .collect()
    }

    fn list_after(&mut self) -> Vec<Entry> {
        let now = self.now;
        let left: Vec<usize> = self
            .answers
            .sessions
            .iter()
            .filter(|session| !session.taken)
            .flat_map(|session| session.places.clone())
            .collect();
        let mut list: Vec<Entry> = self
            .effective()
            .into_iter()
            .enumerate()
            .filter(|(at, _)| !left.contains(at))
            .map(|(_, entry)| entry)
            .collect();
        for (index, session) in self.answers.sessions.clone().iter().enumerate() {
            if session.addition() {
                list.push(Entry {
                    path: now.sessions[index].path.clone(),
                    canonical: session.canonical.clone(),
                    kind: Some(now.session.clone()),
                });
            }
        }
        list.extend(self.answers.folders.iter().map(|folder| Entry {
            path: folder.given.clone(),
            canonical: folder.canonical.clone(),
            kind: Some(now.markdown.clone()),
        }));
        list
    }

    fn inside_any(&mut self, spelled: &Spelled) -> Step<bool> {
        Ok(self.looks.inside(&spelled.given)? || self.looks.inside(&spelled.canonical)?)
    }

    fn all(&mut self) -> Step<()> {
        self.tools()?;
        let due = self.now.ask || matches!(self.now.follow, Origin::Default);
        if due {
            self.agy_line();
            self.sessions()?;
            self.folders()?;
        }
        self.destination()?;
        self.ai()
    }

    fn tools(&mut self) -> Step<()> {
        let now = self.now;
        let listed: Vec<usize> = (0..now.tools.len())
            .filter(|&index| {
                let tool = &now.tools[index];
                tool.found
                    && if now.ask {
                        !matches!(tool.origin, Origin::Variable(_))
                    } else {
                        matches!(tool.origin, Origin::Default)
                    }
            })
            .collect();
        if now.ask {
            for tool in &now.tools {
                if let (true, Origin::Variable(variable)) = (tool.found, &tool.origin) {
                    self.say(&question::variable_wins(variable, tool.switch.about.name));
                }
            }
        }
        if listed.is_empty() {
            return Ok(());
        }
        let words: Vec<&str> = listed.iter().map(|&index| now.tools[index].word).collect();
        let keeps = now.ask.then(|| {
            let set: Vec<usize> = listed
                .iter()
                .enumerate()
                .filter(|(_, index)| now.tools[**index].enabled)
                .map(|(position, _)| position + 1)
                .collect();
            and_list(&set)
        });
        let all: Vec<usize> = (1..=listed.len()).collect();
        let taken = loop {
            let text = self.put(&question::tools(&words, keeps.as_deref()))?;
            if text.is_empty() {
                if now.ask {
                    return Ok(());
                }
                break all.clone();
            }
            match numbers(&text, listed.len()) {
                Ok(taken) => break taken,
                Err(part) => self.say(&question::not_a_number(&part, &all)),
            }
        };
        self.answers.switches = listed
            .iter()
            .enumerate()
            .map(|(position, &index)| {
                (
                    now.tools[index].switch.about.name,
                    taken.contains(&(position + 1)),
                )
            })
            .collect();
        Ok(())
    }

    fn agy_line(&mut self) {
        let Some(agy) = self.now.tools.iter().find(|tool| tool.word == "agy") else {
            return;
        };
        let on = self
            .answers
            .switches
            .iter()
            .find(|(key, _)| *key == agy.switch.about.name)
            .map_or(agy.enabled, |(_, taken)| *taken);
        if agy.found && on {
            self.say(&question::agy_not_kept());
        }
    }

    fn sessions(&mut self) -> Step<()> {
        let now = self.now;
        let entries = self.effective();
        let canonicals: Vec<PathBuf> = now
            .sessions
            .iter()
            .map(|session| self.canon(&session.path))
            .collect();
        let places: Vec<Vec<usize>> = canonicals
            .iter()
            .map(|canonical| {
                entries
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| {
                        entry.canonical == *canonical
                            && entry.kind.as_deref() == Some(now.session.as_str())
                    })
                    .map(|(at, _)| at)
                    .collect()
            })
            .collect();
        let held: Vec<bool> = places.iter().map(|place| !place.is_empty()).collect();
        let counts: Vec<Count> = now
            .sessions
            .iter()
            .map(|session| self.looks.count(&session.path, &now.session))
            .collect();
        let lines: Vec<(&str, &Path, Count)> = now
            .sessions
            .iter()
            .zip(&counts)
            .map(|(session, count)| (session.word, session.path.as_path(), *count))
            .collect();
        let keeps = now.ask.then(|| {
            let set: Vec<usize> = held
                .iter()
                .enumerate()
                .filter(|(_, held)| **held)
                .map(|(position, _)| position + 1)
                .collect();
            and_list(&set)
        });
        let all: Vec<usize> = (1..=lines.len()).collect();
        let taken: Vec<bool> = loop {
            let text = self.put(&question::sessions(&lines, keeps.as_deref()))?;
            let taken: Vec<bool> = if text.is_empty() {
                if now.ask {
                    held.clone()
                } else {
                    vec![true; lines.len()]
                }
            } else {
                match numbers(&text, lines.len()) {
                    Ok(chosen) => (1..=lines.len())
                        .map(|number| chosen.contains(&number))
                        .collect(),
                    Err(part) => {
                        self.say(&question::not_a_number(&part, &all));
                        continue;
                    }
                }
            };
            if let Some(refusal) = self.session_conflict(&entries, &canonicals, &taken, &held) {
                self.say(&refusal);
                continue;
            }
            break taken;
        };
        self.answers.sessions = taken
            .iter()
            .zip(places)
            .zip(canonicals)
            .map(|((taken, places), canonical)| Session {
                taken: *taken,
                places,
                canonical,
            })
            .collect();
        Ok(())
    }

    fn session_conflict(
        &self,
        entries: &[Entry],
        canonicals: &[PathBuf],
        taken: &[bool],
        held: &[bool],
    ) -> Option<Message> {
        let now = self.now;
        for (((session, canonical), taken), held) in
            now.sessions.iter().zip(canonicals).zip(taken).zip(held)
        {
            if !*taken || *held {
                continue;
            }
            if let Some(other) = entries.iter().find(|entry| {
                entry.canonical == *canonical && entry.kind.as_deref() != Some(now.session.as_str())
            }) {
                return Some(question::followed(
                    &session.path,
                    other.kind.as_deref(),
                    question::SESSIONS_ROLE,
                    &now.session,
                ));
            }
        }
        None
    }

    fn folders(&mut self) -> Step<()> {
        let now = self.now;
        let mut taken: Vec<PathBuf> = self
            .effective()
            .into_iter()
            .map(|entry| entry.canonical)
            .collect();
        for session in &now.sessions {
            taken.push(self.canon(&session.path));
        }
        taken.push(self.canon(&now.own));
        let mut suggestions = self.looks.suggestions(&taken);
        let mut guarded = Vec::new();
        suggestions.retain(|one| match self.looks.kept_out(&one.canonical) {
            Some(place) => {
                guarded.push((one.canonical.clone(), place));
                false
            }
            None => true,
        });
        for (folder, place) in guarded {
            self.say(&question::kept_out(&folder, &place));
        }
        let listed: Vec<(&Path, Option<&str>)> = suggestions
            .iter()
            .map(|one| (one.canonical.as_path(), one.app.as_deref()))
            .collect();
        let all: Vec<usize> = (1..=suggestions.len()).collect();
        let mut first = true;
        loop {
            let message = if first {
                question::notes(&listed)
            } else {
                question::another_folder(!suggestions.is_empty())
            };
            let text = self.put(&message)?;
            if text.is_empty() {
                return Ok(());
            }
            let (givens, bad): (Vec<PathBuf>, Option<String>) =
                if !suggestions.is_empty() && all_numbers(&text) {
                    let (picked, bad) = picks(&text, suggestions.len());
                    if picked.is_empty() {
                        let part = bad.unwrap_or_else(|| "0".to_owned());
                        self.say(&question::not_a_number(&part, &all));
                        continue;
                    }
                    let givens = picked
                        .iter()
                        .map(|number| suggestions[number - 1].given.clone())
                        .collect();
                    (givens, bad)
                } else {
                    match self.typed(&text) {
                        Ok(path) => (vec![path], None),
                        Err(warning) => {
                            self.say(&warning);
                            continue;
                        }
                    }
                };
            let mut pending: Vec<Spelled> = Vec::new();
            let mut refusal = None;
            for given in givens {
                match self.consider(&given, &pending)? {
                    Taking::Added(folder) => pending.push(folder),
                    Taking::Silent => {}
                    Taking::Refused(warning) => {
                        refusal = Some(warning);
                        break;
                    }
                }
            }
            if let Some(warning) = refusal {
                self.say(&warning);
                continue;
            }
            if let Some(part) = bad {
                self.say(&question::not_a_number(&part, &all));
                continue;
            }
            self.answers.folders.extend(pending);
            first = false;
        }
    }

    fn typed(&self, text: &str) -> Result<PathBuf, Message> {
        let path = folder::typed(text, &*self.env.var)
            .map_err(|fault| Message::warning(&fault.to_string()))?;
        if !path.is_absolute() {
            return Err(question::not_absolute(text));
        }
        if folder::dotted(std::ffi::OsStr::new(text)) {
            return Err(question::dotted(text));
        }
        Ok(path)
    }

    fn consider(&mut self, given: &Path, pending: &[Spelled]) -> Step<Taking> {
        let now = self.now;
        if let Some(found) = control(given) {
            return Ok(Taking::Refused(question::control(given, found)));
        }
        let canonical = match self.looks.probe(given)? {
            Probe::Not => return Ok(Taking::Refused(question::not_a_folder(given))),
            Probe::Unreadable(error) => {
                return Ok(Taking::Refused(question::unreadable(given, &error)));
            }
            Probe::Folder { canonical } => canonical,
        };
        if let Some(found) = control(&canonical) {
            return Ok(Taking::Refused(question::control(&canonical, found)));
        }
        let spelled = Spelled {
            given: given.to_path_buf(),
            canonical,
        };
        let mut list = self.list_after();
        list.extend(pending.iter().map(|folder| Entry {
            path: folder.given.clone(),
            canonical: folder.canonical.clone(),
            kind: Some(now.markdown.clone()),
        }));
        let destination = now
            .notes
            .destination
            .as_ref()
            .map(|path| self.spelled(path));
        let canonical = &spelled.canonical;
        if markdown_held(&list, &now.markdown, canonical) {
            return Ok(Taking::Silent);
        }
        if let Some(place) = self.looks.kept_out(canonical) {
            return Ok(Taking::Refused(question::kept_out(given, &place)));
        }
        if self.inside_any(&spelled)? {
            return Ok(Taking::Refused(question::in_root(given, &now.root)));
        }
        if destination
            .as_ref()
            .is_some_and(|destination| destination.canonical == *canonical)
        {
            return Ok(Taking::Silent);
        }
        if let Some(other) = list.iter().find(|held| {
            held.canonical == *canonical && held.kind.as_deref() != Some(&now.markdown)
        }) {
            return Ok(Taking::Refused(question::followed(
                given,
                other.kind.as_deref(),
                question::NOTES_ROLE,
                &now.markdown,
            )));
        }
        if let Some(destination) = &destination {
            if canonical.starts_with(&destination.canonical) {
                return Ok(Taking::Refused(question::inside_destination(
                    given,
                    &destination.given,
                )));
            }
            if destination.canonical.starts_with(canonical) {
                return Ok(Taking::Refused(question::holds_destination(
                    given,
                    &destination.given,
                )));
            }
        }
        Ok(Taking::Added(spelled))
    }

    fn choices(&mut self, list: &[Entry]) -> Step<Vec<Choice>> {
        let now = self.now;
        let own = self.spelled(&now.own);
        let mut choices = vec![Choice {
            spelled: own.clone(),
            own: true,
        }];
        for entry in list {
            if entry.kind.as_deref() != Some(now.markdown.as_str())
                || entry.canonical == own.canonical
            {
                continue;
            }
            if let Probe::Folder { canonical } = self.looks.probe(&entry.path)?
                && !choices
                    .iter()
                    .any(|choice| choice.spelled.canonical == canonical)
            {
                choices.push(Choice {
                    spelled: Spelled {
                        given: entry.path.clone(),
                        canonical,
                    },
                    own: false,
                });
            }
        }
        Ok(choices)
    }

    fn destination(&mut self) -> Step<()> {
        let now = self.now;
        let ask = now.ask;
        match &now.notes.origin {
            Origin::Variable(variable) if ask => {
                self.say(&question::variable_wins(variable, now.notes.key));
                return Ok(());
            }
            Origin::Variable(_) => return Ok(()),
            Origin::Flag(_) => {
                if !self.answers.folders.is_empty()
                    && !now.notes.variable
                    && let Some(folder) = &now.notes.destination
                {
                    let flagged = self.spelled(folder);
                    let list = self.list_after();
                    if let Some(warning) = self.destination_refusal(&flagged, &list)? {
                        return Err(Halt::Failed(Failure::Refused(warning.text)));
                    }
                    let held = now.notes.held.as_ref().map(|held| self.canon(held));
                    if held.as_ref() != Some(&flagged.canonical) {
                        self.answers.notes = Some(flagged);
                    }
                }
                return Ok(());
            }
            Origin::Default | Origin::File { .. } => {}
        }
        let undecided = matches!(now.notes.origin, Origin::Default);
        if !ask && !(undecided && !self.answers.folders.is_empty()) {
            return Ok(());
        }
        let list = self.list_after();
        let choices = self.choices(&list)?;
        let set_now = now
            .notes
            .destination
            .as_ref()
            .map(|path| self.spelled(path));
        let position = set_now.as_ref().and_then(|destination| {
            choices
                .iter()
                .position(|choice| choice.spelled.canonical == destination.canonical)
        });
        if ask && choices.len() == 1 && position == Some(0) {
            return Ok(());
        }
        let keeps = ask.then(|| match (position, &set_now) {
            (Some(position), _) => (position + 1).to_string(),
            (None, Some(destination)) => sanitize(&destination.given.to_string_lossy()),
            (None, None) => question::NONE.to_owned(),
        });
        let lines: Vec<(&Path, bool)> = choices
            .iter()
            .map(|choice| (choice.spelled.canonical.as_path(), choice.own))
            .collect();
        let all: Vec<usize> = (1..=choices.len()).collect();
        loop {
            let text = self.put(&question::destination(&lines, keeps.as_deref()))?;
            let (chosen, explicit) = if text.is_empty() {
                match (&set_now, ask) {
                    (Some(destination), _) => (destination.clone(), false),
                    (None, true) => return Ok(()),
                    (None, false) => (choices[0].spelled.clone(), false),
                }
            } else if let Some(number) = one_number(&text, choices.len()) {
                (choices[number - 1].spelled.clone(), true)
            } else {
                self.say(&question::not_a_number(&text, &all));
                continue;
            };
            if let Some(warning) = self.destination_refusal(&chosen, &list)? {
                self.say(&warning);
                continue;
            }
            let differs = set_now
                .as_ref()
                .is_none_or(|destination| destination.canonical != chosen.canonical);
            if undecided || (explicit && differs) {
                self.answers.notes = Some(chosen);
            }
            return Ok(());
        }
    }

    fn destination_refusal(&mut self, chosen: &Spelled, list: &[Entry]) -> Step<Option<Message>> {
        let now = self.now;
        let held: Vec<Follow> = list
            .iter()
            .map(|entry| Follow {
                path: entry.path.clone(),
                kind: entry.kind.clone(),
            })
            .collect();
        if let Some(sentence) = self.looks.refuses(&chosen.canonical, &held) {
            return Ok(Some(Message::warning(&sentence)));
        }
        for path in [&chosen.given, &chosen.canonical] {
            if let Some(found) = control(path) {
                return Ok(Some(question::control(path, found)));
            }
        }
        if self.inside_any(chosen)? {
            return Ok(Some(question::in_root(&chosen.given, &now.root)));
        }
        for other in list {
            if other.kind.as_deref() != Some(now.markdown.as_str())
                || other.canonical == chosen.canonical
            {
                continue;
            }
            if other.canonical.starts_with(&chosen.canonical) {
                return Ok(Some(question::holds_read_only(&chosen.given, &other.path)));
            }
            if chosen.canonical.starts_with(&other.canonical) {
                return Ok(Some(question::inside_read_only(&chosen.given, &other.path)));
            }
        }
        Ok(None)
    }

    fn listed_offers(&self) -> Vec<usize> {
        self.now
            .ai
            .offers
            .iter()
            .enumerate()
            .filter(|(_, offer)| match &offer.tool {
                None => true,
                Some(tool) => {
                    tool.found.is_some()
                        && (!tool.program.contains('/') || Path::new(&tool.program).is_absolute())
                }
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn ai(&mut self) -> Step<()> {
        let now = self.now;
        if now.ask {
            if let Some((variable, key)) = now.ai.variable {
                self.say(&question::variable_wins(variable, key));
                return Ok(());
            }
        } else if !(now.ai.undecided && now.ai.variable.is_none()) {
            return Ok(());
        }
        let listed = self.listed_offers();
        let texts: Vec<&str> = listed
            .iter()
            .map(|&index| now.ai.offers[index].text.as_str())
            .collect();
        let keeps = now.ask.then(|| {
            if !now.ai.enabled {
                return "1".to_owned();
            }
            match listed.iter().position(|&index| now.ai.offers[index].now) {
                Some(position) => (position + 2).to_string(),
                None => sanitize(&question::provider_by_way(&now.ai.provider, now.ai.way)),
            }
        });
        let all: Vec<usize> = (1..=listed.len() + 1).collect();
        let picked = loop {
            let text = self.put(&question::model_writes(&texts, keeps.as_deref()))?;
            if text.is_empty() {
                if now.ask {
                    return Ok(());
                }
                break 1;
            }
            match one_number(&text, all.len()) {
                Some(number) => break number,
                None => self.say(&question::not_a_number(&text, &all)),
            }
        };
        if picked == 1 {
            self.answers.ai = Some(Ai {
                enabled: false,
                offer: None,
                program: None,
                names: None,
                command: None,
            });
            return Ok(());
        }
        let index = listed[picked - 2];
        let offer = &now.ai.offers[index];
        let program = offer
            .tool
            .as_ref()
            .filter(|tool| !tool.set)
            .and_then(|tool| tool.found.clone());
        self.say(&question::model(offer.model_key, &offer.model));
        let names = self.names()?;
        let in_force = names.as_ref().unwrap_or(&now.ai.names);
        if in_force.is_empty() {
            self.say(&question::nothing_named(now.ai.names_key));
        }
        let command = match &offer.command {
            Some(way) => {
                let typed = self.command(way)?;
                let in_force = typed.as_ref().unwrap_or(&way.value);
                if in_force.is_empty() {
                    self.say(&question::no_command(way.key, &now.shell));
                }
                typed
            }
            None => None,
        };
        self.answers.ai = Some(Ai {
            enabled: true,
            offer: Some(index),
            program,
            names,
            command,
        });
        Ok(())
    }

    fn names(&mut self) -> Step<Option<Vec<String>>> {
        let ai = &self.now.ai;
        let kept = ai.names_set.then(|| {
            if ai.names.is_empty() {
                question::NONE.to_owned()
            } else {
                ai.names
                    .iter()
                    .map(|name| sanitize(name))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        });
        let mut values: Vec<String> = Vec::new();
        loop {
            let message = if values.is_empty() {
                question::names(kept.as_deref())
            } else {
                question::another_name()
            };
            let text = self.put(&message)?;
            if text.is_empty() {
                if !values.is_empty() {
                    return Ok(Some(values));
                }
                return Ok(if kept.is_some() { None } else { Some(values) });
            }
            match item(&text) {
                Item::Taken => {
                    if !values.contains(&text) {
                        values.push(text);
                    }
                }
                Item::NoLetter => self.say(&question::no_letter(&text)),
                Item::NoTag => self.say(&question::not_tag(&text)),
            }
        }
    }

    fn command(&mut self, way: &CommandWay) -> Step<Option<Vec<String>>> {
        let shell = self.now.shell.clone();
        let kept = way.set.then(|| match way.value.as_slice() {
            [] => question::NONE.to_owned(),
            [first, flag, command] if *first == shell && flag == "-c" => sanitize(command),
            other => other
                .iter()
                .map(|text| sanitize(&shell_word(text)))
                .collect::<Vec<_>>()
                .join(" "),
        });
        let text = self.put(&question::command(kept.as_deref()))?;
        if text.is_empty() {
            return Ok(None);
        }
        Ok(Some(vec![shell, "-c".to_owned(), text]))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    use std::ffi::OsString;
    use std::io::{self, BufRead, Cursor, Read};
    use std::path::{Path, PathBuf};
    use std::rc::Rc;

    use bilbo_entries::follows::Follow;
    use bilbo_llm::model::Way;
    use bilbo_settings::key::Origin;
    use bilbo_setup::suggest::Suggestion;

    use super::{
        Ai, AiNow, Answers, Asked, CommandWay, Looks, NotesNow, Now, Offer, Probe, SessionNow,
        Spelled, ToolNow, ToolWay, ask,
    };
    use crate::console::env::{Env, Who};
    use crate::console::message::Message;
    use crate::console::outcome::Failure;
    use crate::console::settings::{SETUP_AGY_ENABLED, SETUP_CLAUDE_ENABLED, SETUP_CODEX_ENABLED};
    use crate::console::theme::Mark;
    use crate::setup::question::Count;

    type Said = Vec<(Mark, Vec<String>)>;

    const OWN: &str = "/home/me/.local/share/bilbo/notes";
    const ROOT: &str = "/home/me/.local/share/bilbo/store";
    const CLAUDE: &str = "/home/me/.claude/projects";
    const CODEX: &str = "/home/me/.codex/sessions";
    const TITLES: [&str; 5] = [
        "Which tools should get bilbo's plugin?",
        "Whose sessions should bilbo keep?",
        "Which folders of Markdown notes should bilbo read?",
        "Where should agents write new notes?",
        "Should a model write notes about your sessions?",
    ];

    fn path(text: &str) -> PathBuf {
        PathBuf::from(text)
    }

    fn spelled(text: &str) -> Spelled {
        Spelled {
            given: path(text),
            canonical: path(text),
        }
    }

    fn held(text: &str, kind: Option<&str>) -> Follow {
        Follow {
            path: path(text),
            kind: kind.map(str::to_owned),
        }
    }

    fn file() -> Origin {
        Origin::File {
            path: path("/c.toml"),
            line: 1,
        }
    }

    fn command(key: &'static str) -> CommandWay {
        CommandWay {
            key,
            value: Vec::new(),
            set: false,
            show: |command| format!("<{}>", command.join("|")),
        }
    }

    fn offer(
        text: &str,
        provider: &'static str,
        way: Way,
        model: &str,
        tool: Option<ToolWay>,
        key: Option<&'static str>,
    ) -> Offer {
        Offer {
            text: text.to_owned(),
            provider,
            way,
            via_key: if provider == "anthropic" {
                "llm.anthropic.via"
            } else {
                "llm.openai.via"
            },
            via: format!("\"{}\"", way.word()),
            via_now: way == Way::Api,
            model_key: if provider == "anthropic" {
                "llm.anthropic.model"
            } else {
                "llm.openai.model"
            },
            model: model.to_owned(),
            now: false,
            command: key.map(command),
            tool,
        }
    }

    fn login(program: &str, found: Option<&str>) -> ToolWay {
        ToolWay {
            key: "llm.anthropic.tool.program",
            program: program.to_owned(),
            set: false,
            found: found.map(str::to_owned),
            show: |program| format!("<{program}>"),
        }
    }

    fn now() -> Now {
        let tool = |word, switch| ToolNow {
            word,
            switch,
            found: true,
            enabled: true,
            origin: Origin::Default,
        };
        Now {
            ask: false,
            root: path(ROOT),
            shell: "/bin/sh".to_owned(),
            session: "session".to_owned(),
            markdown: "markdown".to_owned(),
            tools: [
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
            list: vec![held(CLAUDE, Some("session")), held(CODEX, Some("session"))],
            own: path(OWN),
            notes: NotesNow {
                key: "setup.notes",
                origin: Origin::Default,
                variable: false,
                held: None,
                destination: Some(path(OWN)),
            },
            ai: AiNow {
                undecided: true,
                variable: None,
                enabled_key: "derive.enabled",
                enabled: false,
                provider_key: "llm.provider",
                provider: String::new(),
                names_key: "derive.in",
                names: Vec::new(),
                names_set: false,
                offers: vec![
                    offer(
                        "through Claude Code and its own login",
                        "anthropic",
                        Way::Tool,
                        "claude-sonnet-5-5",
                        Some(login("claude", Some("/home/me/.local/bin/claude"))),
                        None,
                    ),
                    offer(
                        "through Anthropic's API, with a key",
                        "anthropic",
                        Way::Api,
                        "claude-sonnet-5-5",
                        None,
                        Some("llm.anthropic.api.key_command"),
                    ),
                    offer(
                        "through OpenAI's API, with a key",
                        "openai",
                        Way::Api,
                        "gpt-6.1-sol",
                        None,
                        Some("llm.openai.api.key_command"),
                    ),
                ],
                way: Some("api"),
            },
        }
    }

    fn decided(now: &mut Now) {
        for tool in &mut now.tools {
            tool.origin = file();
        }
        now.follow = file();
        now.notes.origin = file();
        now.ai.undecided = false;
    }

    #[derive(Default)]
    struct Rig {
        calls: RefCell<Vec<String>>,
        counts: HashMap<PathBuf, Count>,
        suggestions: Vec<Suggestion>,
        folders: HashMap<PathBuf, Probe>,
        links: HashMap<PathBuf, PathBuf>,
        inside: HashSet<PathBuf>,
        refuses: HashMap<PathBuf, String>,
        guard: Option<PathBuf>,
        strict: bool,
    }

    impl Rig {
        fn call(&self, call: String) {
            assert!(!self.strict, "a look was made: {call}");
            self.calls.borrow_mut().push(call);
        }

        fn folder(mut self, text: &str) -> Rig {
            self.folders.insert(
                path(text),
                Probe::Folder {
                    canonical: self
                        .links
                        .get(&path(text))
                        .cloned()
                        .unwrap_or_else(|| path(text)),
                },
            );
            self
        }

        fn counted(mut self, text: &str, count: Count) -> Rig {
            self.counts.insert(path(text), count);
            self
        }
    }

    impl Looks for Rig {
        fn count(&self, folder: &Path, kind: &str) -> Count {
            self.call(format!("count {} {kind}", folder.display()));
            self.counts.get(folder).copied().unwrap_or(Count::Files {
                files: 0,
                unread: 0,
            })
        }

        fn suggestions(&self, _: &[PathBuf]) -> Vec<Suggestion> {
            self.call("suggestions".to_owned());
            self.suggestions.clone()
        }

        fn canonical(&self, found: &Path) -> PathBuf {
            self.call(format!("canonical {}", found.display()));
            self.links
                .get(found)
                .cloned()
                .unwrap_or_else(|| found.to_path_buf())
        }

        fn probe(&self, found: &Path) -> Result<Probe, Failure> {
            self.call(format!("probe {}", found.display()));
            Ok(self.folders.get(found).cloned().unwrap_or(Probe::Not))
        }

        fn inside(&self, found: &Path) -> Result<bool, Failure> {
            self.call(format!("inside {}", found.display()));
            Ok(self.inside.contains(found))
        }

        fn refuses(&self, folder: &Path, _: &[Follow]) -> Option<String> {
            self.call(format!("refuses {}", folder.display()));
            self.refuses.get(folder).cloned()
        }

        fn kept_out(&self, path: &Path) -> Option<PathBuf> {
            self.call(format!("kept_out {}", path.display()));
            self.guard
                .as_ref()
                .filter(|place| path.starts_with(place))
                .cloned()
        }
    }

    fn suggestion(text: &str, app: Option<&str>) -> Suggestion {
        Suggestion {
            given: path(text),
            canonical: path(text),
            app: app.map(str::to_owned),
        }
    }

    fn env(said: &Rc<RefCell<Said>>) -> Env {
        let said = Rc::clone(said);
        Env {
            var: Rc::new(|name| (name == "HOME").then(|| OsString::from("/home/me"))),
            stdin: Box::new(io::empty()),
            who: Who::Person,
            program: None,
            notice: Box::new(move |message: &Message| {
                assert!(said.borrow().len() < 200, "the questions go on and on");
                said.borrow_mut()
                    .push((message.mark, message.plain_lines()));
            }),
        }
    }

    fn go_with(input: &mut dyn BufRead, now: &Now, rig: &Rig) -> (Result<Asked, Failure>, Said) {
        let said = Rc::new(RefCell::new(Vec::new()));
        let mut env = env(&said);
        let result = ask(&mut env, input, now, rig);
        let lines = said.borrow().clone();
        (result, lines)
    }

    fn go(bytes: &str, now: &Now, rig: &Rig) -> (Asked, Said) {
        let (result, said) = go_with(&mut Cursor::new(bytes.as_bytes().to_vec()), now, rig);
        (result.expect("a run"), said)
    }

    fn finish(bytes: &str) -> String {
        format!("{bytes}{}", "\n".repeat(40))
    }

    fn done(bytes: &str, now: &Now, rig: &Rig) -> (Answers, Said) {
        let (asked, said) = go(&finish(bytes), now, rig);
        match asked {
            Asked::Done(answers) => (*answers, said),
            Asked::Ended => panic!("the run ended: {said:?}"),
        }
    }

    fn firsts(said: &Said) -> Vec<String> {
        said.iter()
            .map(|(_, lines)| lines[0].trim_start_matches("bilbo: ").to_owned())
            .collect()
    }

    fn asked(said: &Said) -> Vec<String> {
        firsts(said)
            .into_iter()
            .filter(|first| TITLES.contains(&first.as_str()))
            .collect()
    }

    fn lines_of(said: &Said, title: &str) -> Vec<String> {
        said.iter()
            .find(|(_, lines)| lines[0] == format!("bilbo: {title}"))
            .map(|(_, lines)| lines.clone())
            .unwrap_or_default()
    }

    fn warnings(said: &Said) -> Vec<String> {
        said.iter()
            .filter(|(mark, _)| *mark == Mark::Warning)
            .map(|(_, lines)| lines.join("\n").replace("bilbo: ", ""))
            .collect()
    }

    fn typed_notes(now: &mut Now, folder: &str) {
        now.list.push(held(folder, Some("markdown")));
    }

    #[test]
    fn a_question_is_put_only_while_it_is_due() {
        let (_, said) = done("", &now(), &Rig::default());
        assert_eq!(asked(&said), [TITLES[0], TITLES[1], TITLES[2], TITLES[4]]);

        let mut file = now();
        file.tools[0].origin = Origin::File {
            path: path("/c.toml"),
            line: 1,
        };
        file.tools[1].origin = Origin::Variable("BILBO_SETUP_CODEX_ENABLED");
        file.tools[2].found = false;
        let (_, said) = done("", &file, &Rig::default());
        assert!(!asked(&said).contains(&TITLES[0].to_owned()));

        let mut two = now();
        two.tools[0].found = false;
        let (_, said) = done("", &two, &Rig::default());
        assert!(
            lines_of(&said, TITLES[0])
                .iter()
                .any(|line| line.contains("Codex"))
        );
        assert!(
            !lines_of(&said, TITLES[0])
                .iter()
                .any(|line| line.contains("Claude"))
        );

        let mut follow = now();
        follow.follow = Origin::File {
            path: path("/c.toml"),
            line: 1,
        };
        let (_, said) = done("", &follow, &Rig::default());
        assert_eq!(asked(&said), [TITLES[0], TITLES[4]]);

        for settle in [
            |now: &mut Now| now.ai.undecided = false,
            |now: &mut Now| {
                now.ai.variable = Some(("BILBO_LLM_PROVIDER", "llm.provider"));
            },
            |now: &mut Now| {
                now.ai.variable = Some(("BILBO_LLM_ANTHROPIC_VIA", "llm.anthropic.via"));
            },
        ] {
            let mut settled = now();
            settle(&mut settled);
            let (_, said) = done("", &settled, &Rig::default());
            assert!(!asked(&said).contains(&TITLES[4].to_owned()));
        }
        let mut hand_set = now();
        hand_set.ai.provider = "anthropic".to_owned();
        hand_set.ai.offers[1].via_now = true;
        let (_, said) = done("", &hand_set, &Rig::default());
        assert!(asked(&said).contains(&TITLES[4].to_owned()));

        let mut flagged = now();
        flagged.notes.origin = Origin::Flag("--notes");
        let rig = Rig::default().folder("/home/me/vault");
        let (answers, said) = done("\n\n/home/me/vault\n\n", &flagged, &rig);
        assert_eq!(answers.folders, [spelled("/home/me/vault")]);
        assert_eq!(
            firsts(&said),
            [
                TITLES[0],
                "AGY's sessions are not kept: bilbo has no reader for them yet",
                TITLES[1],
                TITLES[2],
                "Another folder?",
                TITLES[4],
            ]
        );
        assert!(warnings(&said).is_empty());
        assert_eq!(answers.notes, Some(spelled(OWN)));
        let (answers, _) = done("\n\n\n\n", &flagged, &rig);
        assert_eq!(answers.notes, None);
        let mut by_variable = flagged.clone();
        by_variable.notes.variable = true;
        let (answers, _) = done("\n\n/home/me/vault\n\n", &by_variable, &rig);
        assert_eq!(answers.notes, None);
    }

    #[test]
    fn a_run_with_every_key_decided_makes_no_look_and_says_nothing() {
        let mut every = now();
        decided(&mut every);
        let rig = Rig {
            strict: true,
            ..Rig::default()
        }
        .counted(
            OWN,
            Count::Files {
                files: 40,
                unread: 0,
            },
        );
        let (answers, said) = done("", &every, &rig);
        assert!(said.is_empty(), "{said:?}");
        assert_eq!(answers, Answers::default());
        assert!(!answers.asked);
    }

    #[test]
    fn each_look_is_made_when_its_question_is_due() {
        let rig = Rig::default();
        let (asked, _) = go("", &now(), &rig);
        assert_eq!(asked, Asked::Ended);
        assert!(rig.calls.borrow().is_empty());

        let rig = Rig::default();
        let (asked, _) = go("\n", &now(), &rig);
        assert_eq!(asked, Asked::Ended);
        assert_eq!(
            *rig.calls.borrow(),
            [
                format!("canonical {CLAUDE}"),
                format!("canonical {CODEX}"),
                format!("count {CLAUDE} session"),
                format!("count {CODEX} session")
            ]
        );
        let rig = Rig::default();
        let (asked, _) = go("\n\n", &now(), &rig);
        assert_eq!(asked, Asked::Ended);
        assert_eq!(
            rig.calls.borrow().last().map(String::as_str),
            Some("suggestions")
        );
        assert_eq!(rig.calls.borrow().len(), 6);

        let mut decided_follow = now();
        decided_follow.follow = file();
        typed_notes(&mut decided_follow, OWN);
        let rig = Rig::default();
        go("\n", &decided_follow, &rig);
        assert!(rig.calls.borrow().is_empty());
    }

    fn switches(answers: &Answers) -> Vec<(&'static str, bool)> {
        answers.switches.clone()
    }

    #[test]
    fn question_1_lists_the_tools_found_and_gives_a_switch_for_each_listed() {
        let both = |claude: bool, codex: bool, agy: bool| {
            vec![
                ("setup.claude.enabled", claude),
                ("setup.codex.enabled", codex),
                ("setup.agy.enabled", agy),
            ]
        };
        for (bytes, wanted) in [
            ("1 3", both(true, false, true)),
            ("2,1", both(true, true, false)),
            ("", both(true, true, true)),
            ("0", both(false, false, false)),
        ] {
            let (answers, _) = done(bytes, &now(), &Rig::default());
            assert_eq!(switches(&answers), wanted, "{bytes:?}");
        }
        let mut two = now();
        two.tools[0].found = false;
        let (answers, said) = done("1", &two, &Rig::default());
        assert_eq!(
            switches(&answers),
            [("setup.codex.enabled", true), ("setup.agy.enabled", false)]
        );
        assert_eq!(
            lines_of(&said, TITLES[0])[1..3],
            [
                "bilbo: 1  Codex, where bilbo also trusts the plugin's hooks",
                "bilbo: 2  AGY"
            ]
        );
        let mut one = now();
        one.tools[0].found = false;
        one.tools[1].found = false;
        let (answers, _) = done("1", &one, &Rig::default());
        assert_eq!(switches(&answers), [("setup.agy.enabled", true)]);
    }

    #[test]
    fn the_agy_line_goes_by_the_lookup_and_the_switch() {
        let line = "bilbo: AGY's sessions are not kept: bilbo has no reader for them yet";
        let mut by_file = now();
        by_file.tools[0].origin = Origin::File {
            path: path("/c.toml"),
            line: 1,
        };
        by_file.tools[1].origin = by_file.tools[0].origin.clone();
        by_file.tools[2].origin = by_file.tools[0].origin.clone();
        let (_, said) = done("", &by_file, &Rig::default());
        assert_eq!(said[0].1, [line]);
        assert_eq!(asked(&said)[0], TITLES[1]);

        let mut missing = by_file.clone();
        missing.tools[2].found = false;
        let (_, said) = done("", &missing, &Rig::default());
        assert!(!said.iter().any(|(_, lines)| lines[0] == line));

        let (answers, said) = done("1 2", &now(), &Rig::default());
        assert_eq!(answers.switches[2], ("setup.agy.enabled", false));
        assert!(!said.iter().any(|(_, lines)| lines[0] == line));
        let (_, said) = done("", &now(), &Rig::default());
        assert!(said.iter().any(|(_, lines)| lines[0] == line));
    }

    #[test]
    fn question_2_names_each_folders_tool_and_count() {
        let each = |first: Count, second: Count| {
            let rig = Rig::default().counted(CLAUDE, first).counted(CODEX, second);
            let (_, said) = done("", &now(), &rig);
            lines_of(&said, TITLES[1])[1..3].to_vec()
        };
        assert_eq!(
            each(
                Count::Files {
                    files: 212,
                    unread: 0
                },
                Count::Files {
                    files: 0,
                    unread: 0
                }
            ),
            [
                "bilbo: 1  Claude Code's, in /home/me/.claude/projects: 212 session files",
                "bilbo: 2  Codex's, in /home/me/.codex/sessions: no session file yet"
            ]
        );
        assert_eq!(
            each(
                Count::Files {
                    files: 1,
                    unread: 0
                },
                Count::Unreadable
            ),
            [
                "bilbo: 1  Claude Code's, in /home/me/.claude/projects: 1 session file",
                "bilbo: 2  Codex's, in /home/me/.codex/sessions: cannot be read"
            ]
        );
        assert_eq!(
            each(
                Count::Files {
                    files: 3,
                    unread: 2
                },
                Count::Files {
                    files: 1200,
                    unread: 0
                }
            ),
            [
                "bilbo: 1  Claude Code's, in /home/me/.claude/projects: 3 session files, 2 not read",
                "bilbo: 2  Codex's, in /home/me/.codex/sessions: 1,200 session files"
            ]
        );
    }

    #[test]
    fn question_2_gives_a_removal_for_a_folder_left_and_an_addition_for_one_taken() {
        let flags = |answers: &Answers| -> Vec<(bool, bool)> {
            answers
                .sessions
                .iter()
                .map(|session| (session.removal(), session.addition()))
                .collect()
        };
        let (answers, _) = done("\n1", &now(), &Rig::default());
        assert_eq!(flags(&answers), [(false, false), (true, false)]);
        let (answers, _) = done("\n0", &now(), &Rig::default());
        assert_eq!(flags(&answers), [(true, false), (true, false)]);
        let (answers, _) = done("\n", &now(), &Rig::default());
        assert_eq!(flags(&answers), [(false, false), (false, false)]);

        let mut asking = now();
        asking.ask = true;
        let (answers, _) = done("\n\n", &asking, &Rig::default());
        assert_eq!(flags(&answers), [(false, false), (false, false)]);

        asking.follow = Origin::File {
            path: path("/c.toml"),
            line: 1,
        };
        asking.list = vec![held(CLAUDE, Some("session"))];
        let (answers, said) = done("\n\n", &asking, &Rig::default());
        assert_eq!(flags(&answers), [(false, false), (false, false)]);
        assert!(lines_of(&said, TITLES[1])
            .contains(&"bilbo: Type the numbers, then Enter; 0 for none. An empty answer keeps what is set now: 1.".to_owned()));
        let (answers, _) = done("\n1 2", &asking, &Rig::default());
        assert_eq!(flags(&answers), [(false, false), (false, true)]);

        let mut otherwise = now();
        otherwise.list = vec![
            held(CLAUDE, Some("session")),
            held("/home/me/link-to-codex", Some("session")),
        ];
        let mut rig = Rig::default();
        rig.links
            .insert(path("/home/me/link-to-codex"), path(CODEX));
        let (answers, _) = done("\n1", &otherwise, &rig);
        assert_eq!(answers.sessions[1].places, [1]);
        assert!(answers.sessions[1].removal());
    }

    #[test]
    fn question_2_refuses_a_folder_the_list_has_under_another_kind() {
        let mut other = now();
        other.follow = Origin::File {
            path: path("/c.toml"),
            line: 1,
        };
        other.ask = true;
        other.list = vec![held(CLAUDE, Some("session")), held(CODEX, Some("markdown"))];
        let (answers, said) = done("\n1 2\n1\n", &other, &Rig::default());
        assert_eq!(
            warnings(&said),
            [
                "/home/me/.codex/sessions is followed as markdown, and a folder of sessions is followed as session"
            ]
        );
        assert_eq!(
            answers
                .sessions
                .iter()
                .map(|one| one.taken)
                .collect::<Vec<_>>(),
            [true, false]
        );
        other.list = vec![held(CLAUDE, Some("session")), held(CODEX, None)];
        let (_, said) = done("\n1 2\n1\n", &other, &Rig::default());
        assert_eq!(
            warnings(&said),
            [
                "/home/me/.codex/sessions is followed with no kind, and a folder of sessions is followed as session"
            ]
        );
        assert_eq!(
            asked(&said)
                .iter()
                .filter(|title| *title == TITLES[1])
                .count(),
            2
        );
    }

    fn rig_with_notes() -> Rig {
        let mut rig = Rig::default()
            .folder("/home/me/vault")
            .folder("/home/me/notes")
            .folder("/home/me/shed/docs")
            .folder("/home/me/path with space");
        rig.suggestions = vec![
            suggestion("/home/me/vault", Some("an Obsidian vault")),
            suggestion("/home/me/notes", None),
        ];
        rig
    }

    #[test]
    fn question_3_takes_numbers_and_paths_a_line_at_a_time_until_an_empty_line() {
        let (answers, said) = done(
            "\n\n2\n~/shed/docs\n/home/me/path with space\n/home/me/path with space\n\n",
            &now(),
            &rig_with_notes(),
        );
        let added: Vec<&Path> = answers
            .folders
            .iter()
            .map(|folder| folder.canonical.as_path())
            .collect();
        assert_eq!(
            added,
            [
                Path::new("/home/me/notes"),
                Path::new("/home/me/shed/docs"),
                Path::new("/home/me/path with space")
            ]
        );
        assert_eq!(
            lines_of(&said, TITLES[2])[1..3],
            [
                "bilbo: 1  /home/me/vault, an Obsidian vault",
                "bilbo: 2  /home/me/notes"
            ]
        );
        assert_eq!(
            firsts(&said)
                .iter()
                .filter(|first| *first == "Another folder?")
                .count(),
            4
        );

        let rig = Rig::default().folder("/home/me/7");
        let (answers, said) = done("\n\n7\n/home/me/7\n\n", &now(), &rig);
        assert_eq!(warnings(&said), ["'7' is not an absolute path"]);
        assert_eq!(answers.folders, [spelled("/home/me/7")]);
        assert_eq!(
            lines_of(&said, TITLES[2])[1],
            "bilbo: Type one folder's path, then Enter. An empty answer adds none."
        );
    }

    #[test]
    fn question_3_refuses_a_folder_by_the_first_look_it_fails() {
        let mut now = now();
        typed_notes(&mut now, "/home/me/kept");
        now.list.push(held("/home/me/other", Some("session")));
        now.list.push(held("/home/me/bare", None));
        let mut rig = Rig::default()
            .folder("/home/me/other")
            .folder("/home/me/bare")
            .folder("/home/me/kept")
            .folder("/home/me/.local/share/bilbo/notes/inner")
            .folder("/home/me");
        rig.folders.insert(
            path("/home/me/by-link"),
            Probe::Folder {
                canonical: path(ROOT),
            },
        );
        rig.links.insert(path("/home/me/by-link"), path(ROOT));
        rig.inside.insert(path(ROOT));
        rig.folders.insert(
            path("/home/me/locked"),
            Probe::Unreadable("Permission denied".to_owned()),
        );
        rig.suggestions = vec![suggestion("/home/me/by-link", None)];
        let (answers, said) = done(
            "\n\n/home/me/a\u{1}b\n/home/me/nots\n/home/me/by-link\n1\n/home/me/locked\n/home/me/other\n/home/me/bare\n/home/me/.local/share/bilbo/notes/inner\n/home/me\n/home/me/kept\n\n",
            &now,
            &rig,
        );
        assert!(answers.folders.is_empty());
        let said = warnings(&said);
        assert_eq!(
            said,
            [
                "/home/me/a\\u{1}b holds a control character, U+0001",
                "/home/me/nots is not a folder",
                "/home/me/by-link is inside the store root /home/me/.local/share/bilbo/store, which holds only segments",
                "/home/me/by-link is inside the store root /home/me/.local/share/bilbo/store, which holds only segments",
                "cannot read /home/me/locked: Permission denied",
                "/home/me/other is followed as session, and a folder of notes is followed as markdown",
                "/home/me/bare is followed with no kind, and a folder of notes is followed as markdown",
                "/home/me/.local/share/bilbo/notes/inner is inside /home/me/.local/share/bilbo/notes, the folder agents write in",
                "/home/me holds /home/me/.local/share/bilbo/notes, the folder agents write in",
            ]
        );
        the_root_is_asked_of_both_spellings_of_a_pick();
    }

    fn the_root_is_asked_of_both_spellings_of_a_pick() {
        let mut rig = Rig::default();
        rig.links
            .insert(path("/home/me/spelled"), path("/home/me/real"));
        let mut rig = rig.folder("/home/me/spelled");
        rig.suggestions = vec![suggestion("/home/me/spelled", None)];
        let root = "/home/me/spelled is inside the store root /home/me/.local/share/bilbo/store, which holds only segments";
        rig.inside.insert(path("/home/me/spelled"));
        let (answers, said) = done("\n\n1\n\n", &now(), &rig);
        assert!(answers.folders.is_empty());
        assert_eq!(warnings(&said), [root]);
        rig.inside.clear();
        rig.inside.insert(path("/home/me/real"));
        let (answers, said) = done("\n\n1\n\n", &now(), &rig);
        assert!(answers.folders.is_empty());
        assert_eq!(warnings(&said), [root]);
        rig.inside.clear();
        let (answers, _) = done("\n\n1\n\n", &now(), &rig);
        assert_eq!(
            answers.folders,
            [Spelled {
                given: path("/home/me/spelled"),
                canonical: path("/home/me/real"),
            }]
        );
    }

    #[test]
    fn a_folder_read_already_adds_nothing_and_makes_question_4_no_more_due() {
        let mut held_already = now();
        typed_notes(&mut held_already, "/home/me/vault");
        let rig = Rig::default().folder("/home/me/vault").folder(OWN);
        for line in ["/home/me/vault", OWN] {
            let (answers, said) = done(&format!("\n\n{line}\n"), &held_already, &rig);
            assert!(answers.folders.is_empty(), "{line}");
            assert!(!asked(&said).contains(&TITLES[3].to_owned()), "{line}");
        }
    }

    #[test]
    fn question_4_takes_a_number_and_keeps_what_is_set_on_an_empty_answer() {
        let rig = rig_with_notes();
        let (answers, said) = done("\n\n1\n\n2\n", &now(), &rig);
        assert_eq!(
            lines_of(&said, TITLES[3])[1..3],
            [
                "bilbo: 1  /home/me/.local/share/bilbo/notes, bilbo's own folder",
                "bilbo: 2  /home/me/vault"
            ]
        );
        assert_eq!(answers.notes, Some(spelled("/home/me/vault")));
        let (answers, _) = done("\n\n1\n\n\n", &now(), &rig);
        assert_eq!(answers.notes, Some(spelled(OWN)));

        let mut asking = now();
        asking.ask = true;
        asking.follow = Origin::File {
            path: path("/c.toml"),
            line: 1,
        };
        asking.list = vec![held(CLAUDE, Some("session"))];
        asking.tools = asking.tools.map(|mut tool| {
            tool.found = false;
            tool
        });
        asking.ai.variable = Some(("BILBO_DERIVE_ENABLED", "derive.enabled"));
        let (answers, _) = done("\n1\n\n\n", &asking, &rig);
        assert_eq!(answers.notes, Some(spelled(OWN)));

        asking.notes.origin = Origin::File {
            path: path("/c.toml"),
            line: 2,
        };
        let (answers, _) = done("\n1\n\n\n", &asking, &rig);
        assert_eq!(answers.notes, None);

        asking.notes.destination = None;
        let (answers, said) = done("\n\n\n", &asking, &Rig::default());
        assert_eq!(answers.notes, None);
        assert_eq!(
            asked(&said)
                .iter()
                .filter(|title| *title == TITLES[3])
                .count(),
            1
        );
        assert!(lines_of(&said, TITLES[3]).contains(
            &"bilbo: Type 1, then Enter. An empty answer keeps what is set now: none.".to_owned()
        ));

        let mut empty_key = asking.clone();
        empty_key.ai.variable = None;
        let (answers, said) = done(
            "\n\n\n3\ngarden\n\n/opt/keys/print\n",
            &empty_key,
            &Rig::default(),
        );
        let order = asked(&said);
        assert_eq!(&order[order.len() - 2..], [TITLES[3], TITLES[4]]);
        assert_eq!(answers.notes, None);
        assert_eq!(answers.ai.map(|ai| ai.enabled), Some(true));

        let mut overlap = asking.clone();
        overlap.list = vec![
            held(CLAUDE, Some("session")),
            held("/home/me/vault", Some("markdown")),
            held("/home/me/vault/daily", Some("markdown")),
        ];
        overlap.notes.origin = file();
        overlap.notes.destination = Some(path("/home/me/vault"));
        let rig = Rig::default()
            .folder("/home/me/vault")
            .folder("/home/me/vault/daily");
        let (answers, said) = done("\n\n\n1\n", &overlap, &rig);
        assert_eq!(
            warnings(&said),
            ["/home/me/vault holds /home/me/vault/daily, a folder bilbo only reads"]
        );
        assert_eq!(answers.notes, Some(spelled(OWN)));
    }

    #[test]
    fn question_4_refuses_a_choice_that_cannot_be_the_destination() {
        let mut rig = rig_with_notes();
        rig.refuses
            .insert(path(OWN), format!("{OWN} is not a folder"));
        let (_, said) = done("\n\n1\n\n1\n2\n", &now(), &rig);
        assert_eq!(warnings(&said)[0], format!("{OWN} is not a folder"));

        let mut rig = rig_with_notes()
            .folder("/home/me/c\u{1}d")
            .folder("/home/me/linkroot");
        rig.links.insert(path("/home/me/linkroot"), path(ROOT));
        rig.folders.insert(
            path("/home/me/linkroot"),
            Probe::Folder {
                canonical: path(ROOT),
            },
        );
        rig.inside.insert(path(ROOT));
        let mut odd = now();
        typed_notes(&mut odd, "/home/me/c\u{1}d");
        typed_notes(&mut odd, "/home/me/linkroot");
        typed_notes(&mut odd, "/home/me/afile");
        let (_, said) = done("\n\n1\n\n3\n2\n", &odd, &rig);
        assert!(
            lines_of(&said, TITLES[3])
                .iter()
                .all(|line| !line.contains("afile"))
        );
        assert_eq!(
            warnings(&said),
            [
                "/home/me/linkroot is inside the store root /home/me/.local/share/bilbo/store, which holds only segments",
                "/home/me/c\\u{1}d holds a control character, U+0001",
            ]
        );
        rig.inside.insert(path(OWN));
        let (_, said) = done("\n\n1\n\n1\n2\n4\n", &odd, &rig);
        assert_eq!(
            warnings(&said)[0],
            "/home/me/.local/share/bilbo/notes is inside the store root /home/me/.local/share/bilbo/store, which holds only segments"
        );

        let rig = rig_with_notes().folder("/home/me/vault/daily");
        let mut nested = now();
        typed_notes(&mut nested, "/home/me/vault/daily");
        let (answers, said) = done("\n\n1\n\n2\n3\n", &nested, &rig);
        assert_eq!(
            warnings(&said),
            [
                "/home/me/vault/daily is inside /home/me/vault, a folder bilbo only reads",
                "/home/me/vault holds /home/me/vault/daily, a folder bilbo only reads"
            ]
        );
        assert_eq!(answers.notes, Some(spelled(OWN)));
        let (_, said) = done("\n\n1\n\n3\n2\n", &nested, &rig);
        assert!(warnings(&said).contains(
            &"/home/me/vault/daily is inside /home/me/vault, a folder bilbo only reads".to_owned()
        ));
    }

    fn at_question_5(bytes: &str, now: &Now) -> (Answers, Said) {
        let mut decided_now = now.clone();
        decided_now.follow = Origin::File {
            path: path("/c.toml"),
            line: 1,
        };
        for tool in &mut decided_now.tools {
            tool.origin = decided_now.follow.clone();
        }
        done(bytes, &decided_now, &Rig::default())
    }

    #[test]
    fn question_5_no_gives_one_key_and_a_yes_its_provider_its_way_and_what_follows() {
        let (answers, _) = at_question_5("1\n", &now());
        assert_eq!(
            answers.ai,
            Some(Ai {
                enabled: false,
                offer: None,
                program: None,
                names: None,
                command: None
            })
        );
        let (answers, _) = at_question_5("", &now());
        assert_eq!(answers.ai.map(|ai| ai.enabled), Some(false));
        let (answers, _) = at_question_5("3\n\u{345}\n\n\n", &now());
        assert_eq!(
            answers.ai.expect("an answer").names,
            Some(vec!["\u{345}".to_owned()])
        );

        let (answers, said) = at_question_5(
            "3\ngarden\nshed\ngarden\n\n/opt/keys/print 'anthropic key'\n",
            &now(),
        );
        assert_eq!(
            answers.ai,
            Some(Ai {
                enabled: true,
                offer: Some(1),
                program: None,
                names: Some(vec!["garden".to_owned(), "shed".to_owned()]),
                command: Some(vec![
                    "/bin/sh".to_owned(),
                    "-c".to_owned(),
                    "/opt/keys/print 'anthropic key'".to_owned()
                ]),
            })
        );
        let model = said
            .iter()
            .find(|(_, lines)| lines[0].contains("the model is"))
            .expect("a model line");
        assert_eq!(
            model.1,
            [
                "bilbo: the model is claude-sonnet-5-5",
                "bilbo: change it with 'bilbo config set llm.anthropic.model <model>'"
            ]
        );
        let (answers, said) = at_question_5("4\n\n\n", &now());
        let ai = answers.ai.expect("an answer");
        assert_eq!(
            (ai.offer, ai.names, ai.command),
            (Some(2), Some(Vec::new()), None)
        );
        assert!(said.iter().any(|(_, lines)| lines[0]
            == "bilbo: no name was given: nothing is sent while derive.in is empty"));
        assert!(said.iter().any(|(_, lines)| lines[0]
            == "bilbo: no command was saved: the unit setup writes carries no key"));
        assert!(said.iter().any(|(_, lines)| lines[1]
            == "bilbo: save one with 'bilbo config set llm.openai.api.key_command '[\"/bin/sh\", \"-c\", \"<the command>\"]''"));

        let mut empty = now();
        empty.ai.offers[1].model = String::new();
        let (_, said) = at_question_5("3\n\n\n", &empty);
        assert!(
            said.iter().any(
                |(_, lines)| lines[0] == "bilbo: no model is set: llm.anthropic.model is empty"
            )
        );
    }

    #[test]
    fn the_login_is_offered_by_the_lookup_and_gives_the_program_it_found() {
        let offered = |program: &str, found: Option<&str>| {
            let mut now = now();
            now.ai.offers[0].tool = Some(login(program, found));
            let (_, said) = at_question_5("\n", &now);
            lines_of(&said, TITLES[4]).len() == 7
        };
        assert!(offered("claude", Some("/home/me/.local/bin/claude")));
        assert!(offered(
            "/opt/claude/bin/claude",
            Some("/opt/claude/bin/claude")
        ));
        assert!(!offered("./bin/claude", Some("/home/me/bin/claude")));
        assert!(!offered("claude", None));

        let mut with_login = now();
        with_login.tools[0].enabled = false;
        let (answers, _) = at_question_5("2\ngarden\n\n", &with_login);
        let ai = answers.ai.expect("an answer");
        assert_eq!(ai.offer, Some(0));
        assert_eq!(ai.program.as_deref(), Some("/home/me/.local/bin/claude"));
        let mut set = now();
        if let Some(tool) = &mut set.ai.offers[0].tool {
            tool.set = true;
        }
        let (answers, _) = at_question_5("2\ngarden\n\n", &set);
        assert_eq!(answers.ai.expect("an answer").program, None);
        let (answers, _) = done("2 3\n\n\n2\ngarden\n\n", &now(), &Rig::default());
        assert_eq!(answers.switches[0], ("setup.claude.enabled", false));
        assert_eq!(answers.ai.expect("an answer").offer, Some(0));
        let mut missing = now();
        missing.ai.offers[0].tool = Some(login("claude", None));
        let (answers, _) = at_question_5("2\ngarden\n\n\n", &missing);
        assert_eq!(answers.ai.expect("an answer").offer, Some(1));
    }

    #[test]
    fn a_follow_up_whose_key_is_set_keeps_it_on_an_empty_answer() {
        let way = |value: Vec<String>, set: bool| CommandWay {
            value,
            set,
            ..command("llm.anthropic.api.key_command")
        };
        let mut set = now();
        set.ai.names = vec!["garden".to_owned(), "shed".to_owned()];
        set.ai.names_set = true;
        set.ai.offers[1].command = Some(way(
            vec![
                "/bin/sh".to_owned(),
                "-c".to_owned(),
                "/opt/keys/print".to_owned(),
            ],
            true,
        ));
        let (answers, said) = at_question_5("3\n\n\n", &set);
        let ai = answers.ai.expect("an answer");
        assert_eq!((ai.names, ai.command), (None, None));
        assert!(said.iter().any(|(_, lines)| {
            lines[1].ends_with("An empty answer keeps what is set now: garden, shed.")
        }));
        assert!(said.iter().any(|(_, lines)| {
            lines[1].ends_with("An empty answer keeps what is set now: /opt/keys/print.")
        }));
        assert!(
            !said
                .iter()
                .any(|(_, lines)| lines[0].starts_with("bilbo: no name was given"))
        );
        assert!(
            !said
                .iter()
                .any(|(_, lines)| lines[0].starts_with("bilbo: no command was saved"))
        );

        set.ai.names = Vec::new();
        set.ai.offers[1].command =
            Some(way(vec!["print".to_owned(), "two words".to_owned()], true));
        let (_, said) = at_question_5("3\n\n\n", &set);
        assert!(
            said.iter()
                .any(|(_, lines)| lines[1].ends_with("now: none."))
        );
        assert!(
            said.iter()
                .any(|(_, lines)| lines[1].ends_with("now: print 'two words'."))
        );
        set.ai.offers[1].command = Some(way(Vec::new(), true));
        let (answers, said) = at_question_5("3\n\n\n", &set);
        let ai = answers.ai.expect("an answer");
        assert_eq!((ai.names, ai.command), (None, None));
        assert_eq!(
            said.iter()
                .filter(|(_, lines)| lines[1].ends_with("now: none."))
                .count(),
            2
        );
        let first = said
            .iter()
            .position(|(_, lines)| {
                lines[0] == "bilbo: no name was given: nothing is sent while derive.in is empty"
            })
            .expect("the first line");
        let second = said
            .iter()
            .position(|(_, lines)| {
                lines[0] == "bilbo: no command was saved: the unit setup writes carries no key"
            })
            .expect("the second line");
        assert!(first < second);
    }

    #[test]
    fn a_variable_that_sets_a_key_takes_its_question_out_of_an_ask_run() {
        let mut variable = now();
        variable.ask = true;
        variable.tools[0].origin = Origin::Variable("BILBO_SETUP_CLAUDE_ENABLED");
        variable.notes.origin = Origin::Variable("BILBO_SETUP_NOTES");
        variable.follow = Origin::File {
            path: path("/c.toml"),
            line: 1,
        };
        variable.ai.variable = Some(("BILBO_LLM_PROVIDER", "llm.provider"));
        let rig = Rig::default();
        let (answers, said) = done("1\n", &variable, &rig);
        let wins = firsts(&said)
            .into_iter()
            .filter(|first| first.contains("is set and wins over"))
            .collect::<Vec<_>>();
        assert_eq!(
            wins,
            [
                "BILBO_SETUP_CLAUDE_ENABLED is set and wins over setup.claude.enabled: setup leaves it and does not ask",
                "BILBO_SETUP_NOTES is set and wins over setup.notes: setup leaves it and does not ask",
                "BILBO_LLM_PROVIDER is set and wins over llm.provider: setup leaves it and does not ask",
            ]
        );
        assert_eq!(
            asked(&said)
                .iter()
                .filter(|title| *title == TITLES[4])
                .count(),
            0
        );
        assert_eq!(answers.notes, None);
        assert_eq!(answers.ai, None);
        assert_eq!(
            answers
                .switches
                .iter()
                .map(|(key, _)| *key)
                .collect::<Vec<_>>(),
            ["setup.codex.enabled", "setup.agy.enabled"]
        );

        let mut by_via = now();
        by_via.ask = true;
        by_via.ai.variable = Some(("BILBO_LLM_ANTHROPIC_VIA", "llm.anthropic.via"));
        by_via.ai.offers[1].via_now = true;
        let (answers, said) = done("", &by_via, &rig);
        assert_eq!(
            firsts(&said),
            [
                TITLES[0],
                "AGY's sessions are not kept: bilbo has no reader for them yet",
                TITLES[1],
                TITLES[2],
                "BILBO_LLM_ANTHROPIC_VIA is set and wins over llm.anthropic.via: setup leaves it and does not ask",
            ]
        );
        assert_eq!(answers.ai, None);

        let mut enabled = now();
        enabled.ask = true;
        enabled.ai.variable = Some(("BILBO_DERIVE_ENABLED", "derive.enabled"));
        let (answers, said) = done("", &enabled, &rig);
        assert!(firsts(&said).contains(&"BILBO_DERIVE_ENABLED is set and wins over derive.enabled: setup leaves it and does not ask".to_owned()));
        assert_eq!(answers.ai, None);
    }

    #[test]
    fn a_wrong_answer_gets_its_warning_and_the_same_question_again() {
        let (_, said) = done(",0,\n0 0\n1\n\n", &now(), &Rig::default());
        assert_eq!(
            warnings(&said)[..2],
            ["'0' is not 1, 2 or 3", "'0' is not 1, 2 or 3"]
        );
        let (_, said) = done("\n,0,\n1\n", &now(), &Rig::default());
        assert_eq!(warnings(&said)[0], "'0' is not 1 or 2");
        let (answers, said) = at_question_5("3\n.\ntag:Bad Name\ngarden\n\n", &now());
        let (dot, bad) = (
            "'.' has no letter or digit".to_owned(),
            crate::console::message::not_a_tag("'tag:Bad Name'"),
        );
        assert_eq!(warnings(&said), [dot.clone(), bad.clone()]);
        let order = firsts(&said);
        let at = order
            .iter()
            .position(|first| first == "What may be sent?")
            .expect("5a");
        assert_eq!(
            order[at..at + 6],
            [
                "What may be sent?",
                dot.as_str(),
                "What may be sent?",
                bad.as_str(),
                "What may be sent?",
                "Another name?",
            ]
        );
        assert_eq!(
            answers.ai.expect("an answer").names,
            Some(vec!["garden".to_owned()])
        );
        let (_, said) = done("5\n0 2\n,\n1\n\n", &now(), &Rig::default());
        assert_eq!(
            warnings(&said)[..3],
            [
                "'5' is not 1, 2 or 3",
                "'0' is not 1, 2 or 3",
                "',' is not 1, 2 or 3"
            ]
        );
        assert_eq!(
            asked(&said)
                .iter()
                .filter(|title| *title == TITLES[0])
                .count(),
            4
        );

        let mut rig = rig_with_notes();
        rig.suggestions.truncate(2);
        let (_, said) = done("\n\n0\n3\n/x/../y\nnotes\n~/ok\n\n", &now(), &rig);
        let warned = warnings(&said);
        assert_eq!(warned[0], "'0' is not 1 or 2");
        assert_eq!(warned[1], "'3' is not 1 or 2");
        assert_eq!(warned[2], "'/x/../y' has a . or .. component");
        assert_eq!(warned[3], "'notes' is not an absolute path");

        let mut with_home = now();
        with_home.notes.origin = Origin::Default;
        let (_, said) = done(
            "\n\n/home/me/vault\n\n0\n3\n\n",
            &with_home,
            &Rig::default().folder("/home/me/vault"),
        );
        assert!(warnings(&said).contains(&"'0' is not 1 or 2".to_owned()));
        assert!(warnings(&said).contains(&"'3' is not 1 or 2".to_owned()));
        let (_, said) = at_question_5("0\n9\n1\n", &now());
        assert_eq!(
            warnings(&said),
            ["'0' is not 1, 2, 3 or 4", "'9' is not 1, 2, 3 or 4"]
        );
    }

    #[test]
    fn the_end_of_input_stops_the_run_and_a_last_line_with_no_line_feed_is_an_answer() {
        let script = "1 2\n1\n/home/me/vault\n\n2\n3\ngarden\n\n/opt/keys/print\n";
        let rig = rig_with_notes();
        let (complete, _) = go(script, &now(), &rig);
        assert!(matches!(complete, Asked::Done(_)));
        let cut = script.trim_end_matches('\n');
        let (without, _) = go(cut, &now(), &rig);
        assert_eq!(complete, without);
        let lines: Vec<&str> = script.split_inclusive('\n').collect();
        for stop in 0..lines.len() - 1 {
            let (asked, _) = go(&lines[..=stop].concat(), &now(), &rig);
            assert_eq!(asked, Asked::Ended, "after line {stop}");
        }
        let (asked, _) = go("", &now(), &rig);
        assert_eq!(asked, Asked::Ended);
    }

    struct Broken(Cursor<Vec<u8>>, bool);

    impl Read for Broken {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.1 {
                return Err(io::Error::other("the terminal closed"));
            }
            self.0.read(buffer)
        }
    }

    #[test]
    fn an_answer_that_is_no_text_is_asked_again_and_a_failed_read_ends_the_run() {
        let mut bytes = vec![0xff, 0xfe, b'\n'];
        bytes.extend_from_slice(b"\n\n\n\n\n\n\n\n\n\n");
        let (result, said) = go_with(&mut Cursor::new(bytes), &now(), &Rig::default());
        assert!(matches!(result, Ok(Asked::Done(_))));
        assert_eq!(warnings(&said)[0], "that answer is not text");
        assert_eq!(
            asked(&said)
                .iter()
                .filter(|title| *title == TITLES[0])
                .count(),
            2
        );
        let mut reader = io::BufReader::new(Broken(Cursor::new(Vec::new()), true));
        let (result, _) = go_with(&mut reader, &now(), &Rig::default());
        match result {
            Err(Failure::Refused(text)) => {
                assert_eq!(text, "cannot read the answer: the terminal closed");
            }
            other => panic!("{:?}", other.err()),
        }
    }

    #[test]
    fn the_questions_and_the_info_lines_come_in_their_order() {
        let rig = rig_with_notes();
        let (_, said) = done("\n\n1\n\n1\n3\ngarden\n\n/opt/keys/print\n", &now(), &rig);
        assert_eq!(
            firsts(&said),
            [
                TITLES[0],
                "AGY's sessions are not kept: bilbo has no reader for them yet",
                TITLES[1],
                TITLES[2],
                "Another folder?",
                TITLES[3],
                TITLES[4],
                "the model is claude-sonnet-5-5",
                "What may be sent?",
                "Another name?",
                "Which command prints the API key?",
            ]
        );
    }

    #[test]
    fn questions_3_and_4_judge_by_the_list_question_2_left() {
        let rig = Rig::default()
            .folder(CODEX)
            .folder(CLAUDE)
            .folder("/home/me/vault");
        let mut declared = now();
        declared.ask = true;
        declared.follow = file();
        declared.list = Vec::new();
        let (answers, said) = done(
            "\n2\n/home/me/.codex/sessions\n/home/me/vault\n\n",
            &declared,
            &rig,
        );
        assert_eq!(
            warnings(&said),
            [
                "/home/me/.codex/sessions is followed as session, and a folder of notes is followed as markdown"
            ]
        );
        assert_eq!(
            asked(&said)
                .iter()
                .filter(|title| *title == TITLES[2])
                .count(),
            2
        );
        assert_eq!(answers.folders, [spelled("/home/me/vault")]);
        assert!(
            lines_of(&said, TITLES[3])
                .iter()
                .all(|line| !line.contains("codex"))
        );

        let mut both = now();
        both.ask = true;
        both.follow = file();
        let (answers, said) = done("\n2\n/home/me/.claude/projects\n\n", &both, &rig);
        assert!(warnings(&said).is_empty());
        assert_eq!(answers.folders, [spelled(CLAUDE)]);
        assert!(
            lines_of(&said, TITLES[3]).contains(&"bilbo: 2  /home/me/.claude/projects".to_owned())
        );
    }

    #[test]
    fn a_line_of_question_3_is_taken_whole_or_not_at_all_in_the_order_typed() {
        let inner = "/home/me/.local/share/bilbo/notes/inner";
        let mut rig = Rig::default()
            .folder("/home/me/vault")
            .folder("/home/me/shed")
            .folder(inner);
        rig.suggestions = vec![suggestion("/home/me/vault", None), suggestion(inner, None)];
        let (answers, said) = done("\n\n1 2\n\n", &now(), &rig);
        assert!(answers.folders.is_empty());
        assert_eq!(
            warnings(&said),
            [format!(
                "{inner} is inside /home/me/.local/share/bilbo/notes, the folder agents write in"
            )]
        );
        assert_eq!(
            asked(&said)
                .iter()
                .filter(|title| *title == TITLES[2])
                .count(),
            2
        );

        rig.suggestions = vec![suggestion(inner, None), suggestion("/home/me/vault", None)];
        let (answers, said) = done("\n\n1 9\n\n", &now(), &rig);
        assert!(answers.folders.is_empty());
        assert_eq!(
            warnings(&said),
            [format!(
                "{inner} is inside /home/me/.local/share/bilbo/notes, the folder agents write in"
            )]
        );
        assert_eq!(
            asked(&said)
                .iter()
                .filter(|title| *title == TITLES[2])
                .count(),
            2
        );
        rig.suggestions = vec![suggestion("/home/me/vault", None), suggestion(inner, None)];

        let (answers, said) = done("\n\n1\n2\n\n", &now(), &rig);
        assert_eq!(answers.folders, [spelled("/home/me/vault")]);
        assert_eq!(warnings(&said).len(), 1);
        assert_eq!(
            firsts(&said)
                .iter()
                .filter(|first| *first == "Another folder?")
                .count(),
            2
        );

        rig.suggestions = vec![
            suggestion("/home/me/vault", None),
            suggestion("/home/me/shed", None),
        ];
        let (answers, _) = done("\n\n2 1\n\n", &now(), &rig);
        assert_eq!(
            answers.folders,
            [spelled("/home/me/shed"), spelled("/home/me/vault")]
        );
    }

    #[test]
    fn question_3_says_why_a_folder_macos_guards_is_neither_offered_nor_taken() {
        let said_for = |folder: &str| {
            format!(
                "{folder} is not followed: macOS keeps bilbo's timer out of /home/me/Documents; move the folder, or follow it by hand once bilbo has access in System Settings"
            )
        };
        let mut rig = Rig::default()
            .folder("/home/me/vault")
            .folder("/home/me/shed")
            .folder("/home/me/Documents/typed")
            .folder("/home/me/Documents/kept");
        rig.links
            .insert(path("/home/me/link"), path("/home/me/Documents/real"));
        rig = rig.folder("/home/me/link");
        rig.suggestions = vec![
            suggestion("/home/me/vault", None),
            suggestion("/home/me/Documents/kept", None),
            suggestion("/home/me/shed", None),
        ];
        let mut guarded = Rig {
            guard: Some(path("/home/me/Documents")),
            ..rig
        };
        let (answers, said) = done("\n\n2\n\n", &now(), &guarded);
        assert_eq!(answers.folders, [spelled("/home/me/shed")]);
        let said_lines = firsts(&said);
        assert_eq!(
            said_lines
                .iter()
                .filter(|line| **line == said_for("/home/me/Documents/kept"))
                .count(),
            1
        );
        let question = lines_of(&said, TITLES[2]);
        assert!(question[1].ends_with("1  /home/me/vault"), "{question:?}");
        assert!(question[2].ends_with("2  /home/me/shed"), "{question:?}");
        assert_eq!(question.len(), 5);
        let before = said_lines
            .iter()
            .position(|line| *line == said_for("/home/me/Documents/kept"))
            .expect("the line");
        let asking = said_lines
            .iter()
            .position(|line| line == TITLES[2])
            .expect("the question");
        assert!(before < asking);

        let (answers, said) = done(
            "\n\n/home/me/Documents/typed\n/home/me/link\n/home/me/Documents/missing\n\n",
            &now(),
            &guarded,
        );
        assert!(answers.folders.is_empty());
        assert!(firsts(&said).contains(&said_for("/home/me/Documents/typed")));
        assert!(firsts(&said).contains(&said_for("/home/me/link")));
        assert_eq!(
            warnings(&said),
            ["/home/me/Documents/missing is not a folder"]
        );
        assert_eq!(
            asked(&said)
                .iter()
                .filter(|title| *title == TITLES[2])
                .count(),
            4
        );

        let mut asking = now();
        asking.ask = true;
        asking
            .list
            .push(held("/home/me/Documents/typed", Some("markdown")));
        let (answers, said) = done("\n\n/home/me/Documents/typed\n\n", &asking, &guarded);
        assert!(answers.folders.is_empty());
        assert!(!firsts(&said).contains(&said_for("/home/me/Documents/typed")));
        assert!(warnings(&said).is_empty());

        let mut destined = now();
        destined.notes.destination = Some(path("/home/me/Documents/typed"));
        let (answers, said) = done("\n\n/home/me/Documents/typed\n\n", &destined, &guarded);
        assert!(answers.folders.is_empty());
        assert!(firsts(&said).contains(&said_for("/home/me/Documents/typed")));

        guarded.guard = None;
        let (answers, said) = done("\n\n2\n\n", &now(), &guarded);
        assert_eq!(answers.folders, [spelled("/home/me/Documents/kept")]);
        assert!(
            !firsts(&said)
                .iter()
                .any(|line| line.contains("macOS keeps"))
        );
    }

    #[test]
    fn a_path_with_a_line_feed_adds_no_line_to_a_question() {
        let mut odd = now();
        odd.ask = true;
        odd.sessions[0].path = path("/home/me/a\nb\u{1b}[1mc");
        odd.follow = Origin::File {
            path: path("/c.toml"),
            line: 1,
        };
        odd.list.push(held("/home/me/v\nault", Some("markdown")));
        let mut rig = Rig::default().folder("/home/me/v\nault");
        rig.suggestions = vec![suggestion("/home/me/s\nhed", None)];
        let (_, said) = done("", &odd, &rig);
        let sessions = lines_of(&said, TITLES[1]);
        assert_eq!(sessions.len(), 5, "{sessions:?}");
        assert_eq!(
            sessions[1],
            "bilbo: 1  Claude Code's, in /home/me/a\\nb\\u{1b}[1mc: no session file yet"
        );
        let notes = lines_of(&said, TITLES[2]);
        assert_eq!(notes.len(), 4, "{notes:?}");
        assert_eq!(notes[1], "bilbo: 1  /home/me/s\\nhed");
        let destination = lines_of(&said, TITLES[3]);
        assert_eq!(destination.len(), 5, "{destination:?}");
        assert_eq!(destination[2], "bilbo: 2  /home/me/v\\nault");

        let mut values = now();
        values.ai.names = vec!["a\nb".to_owned()];
        values.ai.names_set = true;
        values.ai.offers[1].command = Some(CommandWay {
            value: vec!["/bin/sh".to_owned(), "-c".to_owned(), "x\ny".to_owned()],
            set: true,
            ..command("llm.anthropic.api.key_command")
        });
        let (_, said) = at_question_5("3\n\n\n", &values);
        assert_eq!(lines_of(&said, "What may be sent?").len(), 3);
        assert_eq!(
            lines_of(&said, "Which command prints the API key?").len(),
            3
        );
        assert!(lines_of(&said, "What may be sent?")[1].ends_with("now: a\\nb."));
        assert!(lines_of(&said, "Which command prints the API key?")[1].ends_with("now: x\\ny."));
    }

    #[test]
    fn ask_again_gives_nothing_for_an_empty_answer() {
        let mut every = now();
        decided(&mut every);
        every.ask = true;
        every.ai.enabled = true;
        every.ai.offers[1].now = true;
        let rig = rig_with_notes();
        let (answers, said) = done("", &every, &rig);
        assert_eq!(answers.switches, Vec::new());
        assert!(
            answers
                .sessions
                .iter()
                .all(|session| !session.removal() && !session.addition())
        );
        assert_eq!(answers.folders, Vec::new());
        assert_eq!(answers.notes, None);
        assert_eq!(answers.ai, None);
        assert!(answers.asked);
        assert_eq!(asked(&said), [TITLES[0], TITLES[1], TITLES[2], TITLES[4]]);
        let keeps = |title: &str| {
            lines_of(&said, title)
                .into_iter()
                .find(|line| line.contains("keeps what is set now"))
                .unwrap_or_default()
        };
        assert!(keeps(TITLES[0]).ends_with("An empty answer keeps what is set now: 1, 2 and 3."));
        assert!(keeps(TITLES[1]).ends_with("An empty answer keeps what is set now: 1 and 2."));
        assert!(keeps(TITLES[4]).ends_with("An empty answer keeps what is set now: 3."));

        let mut unlisted = every.clone();
        for offer in &mut unlisted.ai.offers {
            offer.now = false;
        }
        unlisted.ai.provider = "openai".to_owned();
        unlisted.ai.way = Some("tool");
        let (_, said) = done("", &unlisted, &rig);
        let line = lines_of(&said, TITLES[4])
            .into_iter()
            .find(|line| line.contains("keeps what is set now"))
            .unwrap_or_default();
        assert!(line.ends_with("An empty answer keeps what is set now: openai by tool."));
        unlisted.ai.provider = String::new();
        unlisted.ai.way = None;
        let (_, said) = done("", &unlisted, &rig);
        let line = lines_of(&said, TITLES[4])
            .into_iter()
            .find(|line| line.contains("keeps what is set now"))
            .unwrap_or_default();
        assert!(line.ends_with("An empty answer keeps what is set now: no provider."));
    }
}
