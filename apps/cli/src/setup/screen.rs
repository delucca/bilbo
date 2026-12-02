use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bilbo_setup::secret::Secret;

use super::folders::{self, Admit, Listing, Refusal};
use super::plan;
use super::texts::{self, name_of};
use crate::console::frame::Block;
use crate::console::keys::Key;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probed {
    Folder(PathBuf),
    File(PathBuf),
    Nothing,
    Unreadable,
    Guarded(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggested {
    pub path: PathBuf,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEnd {
    Came,
    Nothing,
    Unasked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Linked {
    No,
    To(PathBuf),
    Unknown,
}

pub trait Looks {
    fn kept_out(&self, path: &Path) -> Option<String>;
    fn link(&self, path: &Path) -> Linked;
    fn probe(&self, path: &Path) -> Probed;
    fn canonical(&self, path: &Path) -> PathBuf;
    fn found(&self) -> Vec<Suggested>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decided {
    Undecided,
    Set,
    Variable { name: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolNow {
    pub word: &'static str,
    pub found: bool,
    pub enabled: bool,
    pub switch: Decided,
    pub sessions: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub path: PathBuf,
    pub kind: Option<String>,
    pub folder: bool,
    pub guarded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scheduler {
    Found,
    NoProgram(String),
    NoSystem,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Keychain,
    Keyring,
    File { path: PathBuf, lacks: &'static str },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub text: String,
    pub provider: String,
    pub word: String,
    pub model: String,
    pub using: String,
    pub api: bool,
    pub in_force: bool,
    pub command: Command,
    pub place: Place,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Own,
    Setup,
    Empty,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelNow {
    pub undecided: bool,
    pub variable: Option<String>,
    pub enabled: bool,
    pub provider: Option<String>,
    pub all: Vec<String>,
    pub names: Vec<String>,
    pub not_in: Vec<String>,
    pub login_found: bool,
    pub in_force: InForce,
    pub providers: Vec<Provider>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InForce {
    Nothing,
    Login(&'static str),
    Api(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub word: &'static str,
    pub model: String,
    pub command: Command,
    pub place: Place,
}

impl ModelNow {
    fn account(&self, word: &'static str, row: usize, api: bool, in_force: bool) -> Account {
        let provider = self
            .providers
            .iter()
            .find(|provider| provider.word == word)
            .cloned()
            .unwrap_or(Provider {
                word,
                model: String::new(),
                command: Command::Empty,
                place: Place::Keychain,
            });
        Account {
            text: texts::ACCOUNTS[row].to_owned(),
            provider: texts::PROVIDERS[row].to_owned(),
            word: word.to_owned(),
            model: provider.model,
            using: texts::USING[row].to_owned(),
            api,
            in_force,
            command: provider.command,
            place: provider.place,
        }
    }

    pub fn accounts(&self) -> Vec<Account> {
        let mut rows = Vec::new();
        if self.login_found {
            rows.push(self.account(
                "anthropic",
                0,
                false,
                self.in_force == InForce::Login("anthropic"),
            ));
        }
        rows.push(self.account(
            "anthropic",
            1,
            true,
            self.in_force == InForce::Api("anthropic"),
        ));
        rows.push(self.account("openai", 2, true, self.in_force == InForce::Api("openai")));
        rows
    }

    pub fn extra(&self) -> Option<Account> {
        let (word, row, text, using) = match &self.in_force {
            InForce::Login("anthropic") if !self.login_found => {
                ("anthropic", 0, texts::ACCOUNT_NOW_CLAUDE, texts::USING[0])
            }
            InForce::Login("openai") => ("openai", 2, texts::ACCOUNT_NOW_CODEX, texts::USING_CODEX),
            _ => return None,
        };
        let mut account = self.account(word, row, false, true);
        account.text = text.to_owned();
        account.using = using.to_owned();
        Some(account)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Now {
    pub ask: bool,
    pub home: PathBuf,
    pub config: PathBuf,
    pub root: PathBuf,
    pub root_id: PathBuf,
    pub default_notes: PathBuf,
    pub notes: Option<PathBuf>,
    pub session: String,
    pub markdown: String,
    pub tools: Vec<ToolNow>,
    pub declares: bool,
    pub tables: Vec<Table>,
    pub model: ModelNow,
    pub refresh: u64,
    pub derive: u64,
    pub scheduler: Scheduler,
    pub most: usize,
    pub names: usize,
    pub suggested: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Q {
    Tools,
    Notes,
    Folders,
    Model,
    Way,
    Key,
    Apply,
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Own,
    Came,
    Unasked,
    Sends,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyDone {
    Entered,
    Kept,
    Later,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub path: Option<PathBuf>,
    pub hint: Option<String>,
    pub on: bool,
    pub word: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub now: Arc<Now>,
    pub q: Q,
    pub hist: Vec<Block>,
    pub pend: Vec<Block>,
    pub rows: Vec<Row>,
    pub cur: usize,
    pub mark: usize,
    pub yes: bool,
    pub text: String,
    pub err: Option<Refusal>,
    pub tool_err: Option<(usize, Refusal)>,
    pub sel: Vec<&'static str>,
    pub chosen: Vec<PathBuf>,
    pub dropped: Vec<PathBuf>,
    pub notes_yes: bool,
    pub model: Option<bool>,
    pub way: usize,
    pub typed: Secret,
    pub key: Option<KeyDone>,
    pub key_state: Option<KeyState>,
    pub ended: bool,
    pub listings: BTreeMap<PathBuf, Listing>,
    pub asked: BTreeSet<PathBuf>,
    pub job: Option<Job>,
    pub waiting: Option<Job>,
    pub seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    Probe(u64, PathBuf),
    Key(u64, String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Key(Key),
    Listing(PathBuf, Listing),
    Probed(u64, PathBuf, Probed),
    Keyed(u64, String, KeyEnd),
    End,
}

pub fn ask_of(s: &State) -> String {
    match s.q {
        Q::Tools => texts::ASK_TOOLS.to_owned(),
        Q::Notes => texts::ASK_NOTES.to_owned(),
        Q::Folders => texts::ASK_FOLDERS.to_owned(),
        Q::Model => texts::ASK_MODEL.to_owned(),
        Q::Way => texts::ASK_WAY.to_owned(),
        Q::Key => {
            texts::ask_key(&plan::account(s).map_or_else(String::new, |a| a.provider.clone()))
        }
        Q::Apply | Q::Run => texts::ASK_APPLY.to_owned(),
    }
}

impl State {
    pub fn found(&self) -> Vec<&ToolNow> {
        self.now.tools.iter().filter(|tool| tool.found).collect()
    }

    pub fn listed(&self) -> Vec<&ToolNow> {
        self.found()
            .into_iter()
            .filter(|tool| {
                if self.now.ask {
                    !matches!(tool.switch, Decided::Variable { .. })
                } else {
                    tool.switch == Decided::Undecided
                }
            })
            .collect()
    }

    pub fn on(&self) -> Vec<&'static str> {
        self.found()
            .into_iter()
            .filter(|tool| {
                if self.listed().iter().any(|listed| listed.word == tool.word) {
                    self.sel.contains(&tool.word)
                } else {
                    tool.enabled
                }
            })
            .map(|tool| tool.word)
            .collect()
    }

    pub fn accounts(&self) -> Vec<Account> {
        self.now
            .model
            .extra()
            .into_iter()
            .chain(self.now.model.accounts())
            .collect()
    }
}

fn info(lines: &[String]) -> Block {
    Block::Text(texts::wrapped(lines))
}

fn add(s: &mut State, block: Block) {
    s.pend.push(block);
}

fn flush(s: &mut State) {
    let pend = std::mem::take(&mut s.pend);
    s.hist.extend(pend);
}

fn fold(s: &mut State, question: &str, answer: &str) {
    flush(s);
    s.hist.push(Block::Fold {
        question: question.to_owned(),
        answer: answer.to_owned(),
    });
}

fn open(s: &mut State, q: Q, yes: bool) {
    s.q = q;
    s.yes = yes;
    s.text.clear();
    s.err = None;
    s.tool_err = None;
    s.cur = 0;
    s.mark = 0;
}

pub fn start(now: Arc<Now>, looks: &dyn Looks) -> State {
    let mut s = State {
        now,
        q: Q::Tools,
        hist: vec![texts::title()],
        pend: Vec::new(),
        rows: Vec::new(),
        cur: 0,
        mark: 0,
        yes: false,
        text: String::new(),
        err: None,
        tool_err: None,
        sel: Vec::new(),
        chosen: Vec::new(),
        dropped: Vec::new(),
        notes_yes: false,
        model: None,
        way: 0,
        typed: Secret::default(),
        key: None,
        key_state: None,
        ended: false,
        listings: BTreeMap::new(),
        asked: BTreeSet::new(),
        job: None,
        waiting: None,
        seq: 0,
    };
    let now = s.now.clone();
    for tool in now.tools.iter().filter(|tool| tool.found) {
        if let Decided::Variable { name } = &tool.switch {
            let word = name_of(tool.word);
            let text = texts::tool_variable(name, word, tool.enabled);
            add(&mut s, Block::Text(vec![text]));
        }
    }
    if s.found().is_empty() {
        add(
            &mut s,
            Block::Text(texts::NO_TOOL_FOUND.map(str::to_owned).to_vec()),
        );
        return to_notes(s, looks);
    }
    let listed: Vec<(&'static str, bool)> = s
        .listed()
        .iter()
        .map(|tool| (tool.word, if now.ask { tool.enabled } else { true }))
        .collect();
    if listed.is_empty() {
        return to_notes(s, looks);
    }
    s.rows = listed
        .iter()
        .map(|(word, on)| Row {
            label: name_of(word).to_owned(),
            path: None,
            hint: None,
            on: *on,
            word: Some(word),
        })
        .collect();
    s.sel = listed
        .iter()
        .filter(|(_, on)| *on)
        .map(|(w, _)| *w)
        .collect();
    s
}

fn followed_folders(now: &Now) -> Vec<PathBuf> {
    now.tables
        .iter()
        .filter(|table| {
            table.kind.as_deref() == Some(now.markdown.as_str())
                && table.folder
                && !table.guarded
                && now.notes.as_ref() != Some(&table.path)
        })
        .map(|table| table.path.clone())
        .fold(Vec::new(), |mut found, path| {
            if !found.contains(&path) {
                found.push(path);
            }
            found
        })
}

fn to_notes(mut s: State, _looks: &dyn Looks) -> State {
    add(
        &mut s,
        Block::Text(texts::NOTES_INFO.iter().map(|l| (*l).to_owned()).collect()),
    );
    let yes = s.now.ask && !followed_folders(&s.now).is_empty();
    if s.now.declares && !s.now.ask {
        s.pend.pop();
        return to_model(s);
    }
    open(&mut s, Q::Notes, yes);
    s
}

fn to_model(mut s: State) -> State {
    let now = s.now.clone();
    let sessions = plan::sessions(&s);
    if !(now.ask || now.model.undecided) {
        return to_plan(s);
    }
    if !sessions.any() {
        let text = if s.on().is_empty() {
            texts::NO_SESSIONS
        } else {
            texts::NO_SESSIONS_KEPT
        };
        add(&mut s, info(&[text.to_owned()]));
        return to_plan(s);
    }
    if let Some(variable) = &now.model.variable {
        add(&mut s, info(&[texts::var_model(variable)]));
        return to_plan(s);
    }
    add(&mut s, info(&texts::model_info(&sessions.names)));
    let yes = now.ask && now.model.enabled;
    open(&mut s, Q::Model, yes);
    s
}

fn to_plan(mut s: State) -> State {
    let lines = plan::lines(&s);
    add(
        &mut s,
        Block::Plan {
            title: texts::PLAN_TITLE.to_owned(),
            lines,
        },
    );
    open(&mut s, Q::Apply, true);
    s
}

fn cancel(mut s: State) -> State {
    if matches!(s.q, Q::Run) || s.ended {
        return s;
    }
    flush(&mut s);
    let head = ask_of(&s);
    s.hist.push(Block::Stop {
        head,
        last: texts::CANCELLED.to_owned(),
    });
    s.ended = true;
    s
}

fn yes_no(s: &mut State, key: Key) -> Option<bool> {
    match key {
        Key::Left | Key::Right => {
            s.yes = !s.yes;
            None
        }
        Key::Char('y') => Some(true),
        Key::Char('n') => Some(false),
        Key::Enter => Some(s.yes),
        _ => None,
    }
}

fn wrap_cur(cur: usize, key: Key, len: usize) -> usize {
    if key == Key::Down {
        (cur + 1) % len
    } else {
        (cur + len - 1) % len
    }
}

pub fn step(mut s: State, looks: &dyn Looks, input: Input) -> (State, Option<PathBuf>) {
    let key = match input {
        Input::Listing(folder, listing) => {
            s.asked.remove(&folder);
            s.listings.insert(folder, listing);
            return (s, None);
        }
        Input::Probed(id, path, answer) => {
            if s.waiting != Some(Job::Probe(id, path)) {
                return (s, None);
            }
            s.waiting = None;
            return (finish_folder(s, looks, answer), None);
        }
        Input::Keyed(id, provider, end) => {
            if s.waiting != Some(Job::Key(id, provider)) {
                return (s, None);
            }
            s.waiting = None;
            return (finish_way(s, Some(end)), None);
        }
        Input::End => {
            return (cancel(s), None);
        }
        Input::Key(key) => key,
    };
    if s.ended || s.q == Q::Run {
        return (s, None);
    }
    if let Some(job) = &s.waiting {
        if key == Key::Esc && matches!(job, Job::Probe(..)) {
            s.waiting = None;
            s.text.clear();
            s.err = None;
            s.mark = 0;
            return (s, None);
        }
        if matches!(key, Key::Esc | Key::CtrlC) {
            return (cancel(s), None);
        }
        return (s, None);
    }
    if key == Key::Esc && s.q == Q::Folders && s.cur == s.rows.len() && !s.text.is_empty() {
        s.text.clear();
        s.err = None;
        s.mark = 0;
        return (s, None);
    }
    if matches!(key, Key::Esc | Key::CtrlC) {
        return (cancel(s), None);
    }
    if key == Key::CtrlD {
        return (s, None);
    }
    let mut s = match s.q {
        Q::Tools => p_tools(s, looks, key),
        Q::Notes => p_notes(s, looks, key),
        Q::Folders => p_folders(s, looks, key),
        Q::Model => p_model(s, key),
        Q::Way => p_way(s, looks, key),
        Q::Key => p_key(s, key),
        Q::Apply => p_apply(s, key),
        Q::Run => s,
    };
    let request = if s.q == Q::Folders && s.cur == s.rows.len() {
        folders::wanted(&s, looks).inspect(|folder| {
            s.asked.insert(folder.clone());
        })
    } else {
        None
    };
    (s, request)
}

fn multi(s: &mut State, key: Key) -> bool {
    match key {
        Key::Up | Key::Down if !s.rows.is_empty() => {
            s.cur = wrap_cur(s.cur, key, s.rows.len());
            true
        }
        Key::Char(' ') if !s.rows.is_empty() => {
            let row = &mut s.rows[s.cur];
            row.on = !row.on;
            true
        }
        _ => false,
    }
}

fn p_tools(mut s: State, _looks: &dyn Looks, key: Key) -> State {
    if key != Key::Enter {
        s.tool_err = None;
        multi(&mut s, key);
        return s;
    }
    s.sel = s
        .rows
        .iter()
        .filter(|row| row.on)
        .filter_map(|row| row.word)
        .collect();
    if let Some((at, refusal)) = tool_conflict(&s) {
        s.cur = at;
        s.tool_err = Some((at, refusal));
        return s;
    }
    let names: Vec<String> = s
        .rows
        .iter()
        .filter(|row| row.on)
        .map(|row| row.label.clone())
        .collect();
    let answer = if names.is_empty() {
        texts::NO_TOOLS.to_owned()
    } else {
        names.join(", ")
    };
    fold(&mut s, texts::ASK_TOOLS, &answer);
    to_notes(s, _looks)
}

fn tool_conflict(s: &State) -> Option<(usize, Refusal)> {
    let now = &s.now;
    for (at, row) in s.rows.iter().enumerate() {
        let Some(word) = row.word else { continue };
        if !row.on {
            continue;
        }
        let Some(tool) = now.tools.iter().find(|tool| tool.word == word) else {
            continue;
        };
        if now.ask && tool.enabled {
            continue;
        }
        let Some(folder) = &tool.sessions else {
            continue;
        };
        let session = Some(now.session.as_str());
        if now
            .tables
            .iter()
            .any(|table| &table.path == folder && table.kind.as_deref() == session)
        {
            continue;
        }
        if let Some(other) = now.tables.iter().find(|table| &table.path == folder) {
            let kind = match &other.kind {
                Some(kind) if *kind == now.markdown => texts::MARKDOWN.to_owned(),
                Some(kind) => kind.clone(),
                None => texts::OTHER.to_owned(),
            };
            let (first, second) = texts::tool_conflict(name_of(word), &kind);
            return Some((at, Refusal(first, second)));
        }
    }
    None
}

fn p_notes(mut s: State, looks: &dyn Looks, key: Key) -> State {
    let Some(answer) = yes_no(&mut s, key) else {
        return s;
    };
    fold(
        &mut s,
        texts::ASK_NOTES,
        if answer { texts::YES } else { texts::NO },
    );
    s.notes_yes = answer;
    if !answer {
        s.dropped = followed_folders(&s.now);
        return to_model(s);
    }
    let now = s.now.clone();
    let mut rows: Vec<Row> = followed_folders(&now)
        .into_iter()
        .map(|path| Row {
            label: folders::shown(&now.home, &path),
            path: Some(path),
            hint: None,
            on: true,
            word: None,
        })
        .collect();
    let tables = plan::known_tables(&s);
    let mut skipped: Vec<(String, String)> = Vec::new();
    let mut seen = 0;
    for found in looks.found() {
        seen += 1;
        let shown = folders::shown(&now.home, &found.path);
        match folders::guarded_with_link(looks, &found.path) {
            folders::Guard::Place(place) => {
                skipped.push((shown, place));
                continue;
            }
            folders::Guard::Unknown => continue,
            folders::Guard::Free => {}
        }
        let Probed::Folder(canonical) = looks.probe(&folders::resolve(&found.path)) else {
            continue;
        };
        match folders::admit(looks, &now, &tables, &canonical) {
            Admit::Guarded(place) => skipped.push((shown, place)),
            Admit::Refused(_) => {}
            Admit::Fits => {
                if canonical == now.default_notes
                    || rows.iter().any(|row| row.path.as_ref() == Some(&canonical))
                    || tables.iter().any(|table| table.path == canonical)
                {
                    continue;
                }
                rows.push(Row {
                    label: folders::shown(&now.home, &canonical),
                    path: Some(canonical),
                    hint: found.hint.clone(),
                    on: !now.ask,
                    word: None,
                });
            }
        }
    }
    if !skipped.is_empty() {
        let shown: Vec<String> = skipped.iter().map(|(a, _)| a.clone()).collect();
        let mut places: Vec<String> = Vec::new();
        for (_, place) in &skipped {
            if !places.contains(place) {
                places.push(place.clone());
            }
        }
        let (head, why) = texts::skipped_folders(&shown, &places);
        add(&mut s, Block::Warning { head, why });
    } else if rows.is_empty() && seen == 0 && now.suggested {
        add(&mut s, Block::Text(vec![texts::NO_FOLDERS.to_owned()]));
    } else if rows.is_empty() {
        add(
            &mut s,
            Block::Text(
                texts::NO_FOLDERS_SUGGESTED
                    .iter()
                    .map(|l| (*l).to_owned())
                    .collect(),
            ),
        );
    }
    s.rows = rows;
    open(&mut s, Q::Folders, false);
    s
}

fn p_folders(mut s: State, looks: &dyn Looks, key: Key) -> State {
    let n = s.rows.len();
    let on_add = s.cur == n;
    if on_add && !s.text.is_empty() {
        return p_typed(s, looks, key);
    }
    match key {
        Key::Up | Key::Down => {
            s.cur = wrap_cur(s.cur, key, n + 1);
            s
        }
        Key::Enter => {
            let chosen: Vec<PathBuf> = s
                .rows
                .iter()
                .filter(|row| row.on)
                .filter_map(|row| row.path.clone())
                .collect();
            s.dropped = s
                .rows
                .iter()
                .filter(|row| !row.on)
                .filter_map(|row| row.path.clone())
                .collect();
            let home = s.now.home.clone();
            let answer: Vec<String> = chosen.iter().map(|p| folders::shown(&home, p)).collect();
            let answer = if answer.is_empty() {
                texts::NO_FOLDERS_FOLD.to_owned()
            } else {
                answer.join(", ")
            };
            fold(&mut s, texts::ASK_FOLDERS, &answer);
            s.chosen = chosen;
            to_model(s)
        }
        Key::Char(' ') if !on_add => {
            multi(&mut s, key);
            s
        }
        Key::Char(c @ ('/' | '~')) if !on_add => {
            s.cur = n;
            s.text = c.to_string();
            s.err = None;
            s.mark = 0;
            s
        }
        _ if !on_add => s,
        Key::Char(' ') => s,
        other => edit(s, other),
    }
}

fn edit(mut s: State, key: Key) -> State {
    match key {
        Key::Backspace if !s.text.is_empty() => {
            s.text.pop();
            s.err = None;
            s.mark = 0;
        }
        Key::Char(c) => {
            s.text.push(c);
            s.err = None;
            s.mark = 0;
        }
        _ => {}
    }
    s
}

fn p_typed(mut s: State, looks: &dyn Looks, key: Key) -> State {
    let hits = folders::state_hits(&s);
    let shown = folders::shown_hits(&hits, s.now.most, s.err.is_some(), &s.text);
    match key {
        Key::Up | Key::Down => {
            if shown > 0 {
                s.mark = wrap_cur(s.mark, key, shown);
            }
            s
        }
        Key::Tab => {
            if shown > 0 {
                let hit = &hits[s.mark % shown];
                s.text = format!("{}/", folders::shown(&s.now.home, &hit.path));
                s.mark = 0;
            }
            s
        }
        Key::Enter => add_folder(s, looks),
        other => edit(s, other),
    }
}

fn add_folder(mut s: State, looks: &dyn Looks) -> State {
    match folders::start_path(looks, &s.now, &s.text) {
        Ok(resolved) => {
            s.seq += 1;
            let job = Job::Probe(s.seq, resolved);
            s.waiting = Some(job.clone());
            s.job = Some(job);
        }
        Err(refusal) => s.err = Some(refusal),
    }
    s
}

fn finish_folder(mut s: State, looks: &dyn Looks, probed: Probed) -> State {
    let held: Vec<PathBuf> = s.rows.iter().filter_map(|row| row.path.clone()).collect();
    let checked: Vec<PathBuf> = s
        .rows
        .iter()
        .filter(|row| row.on)
        .filter_map(|row| row.path.clone())
        .collect();
    let path = match folders::after_probe(
        looks,
        &s.now,
        &plan::follows(&s).list,
        probed,
        &held,
        &checked,
    ) {
        Ok(path) => path,
        Err(refusal) => {
            s.err = Some(refusal);
            return s;
        }
    };
    if let Some(at) = held.iter().position(|row| *row == path) {
        s.rows[at].on = true;
        s.cur = at;
    } else {
        s.rows.push(Row {
            label: folders::shown(&s.now.home, &path),
            path: Some(path),
            hint: None,
            on: true,
            word: None,
        });
        s.cur = s.rows.len();
    }
    s.text.clear();
    s.err = None;
    s.mark = 0;
    s
}

fn p_model(mut s: State, key: Key) -> State {
    let Some(answer) = yes_no(&mut s, key) else {
        return s;
    };
    fold(
        &mut s,
        texts::ASK_MODEL,
        if answer { texts::YES } else { texts::NO },
    );
    s.model = Some(answer);
    if !answer {
        return to_plan(s);
    }
    let accounts = s.accounts();
    let at = if s.now.model.extra().is_some() {
        0
    } else {
        accounts.iter().position(|a| a.in_force).unwrap_or(0)
    };
    s.way = at;
    open(&mut s, Q::Way, false);
    s.cur = at;
    s
}

fn p_way(mut s: State, _looks: &dyn Looks, key: Key) -> State {
    let accounts = s.accounts();
    match key {
        Key::Up | Key::Down => {
            s.way = wrap_cur(s.way, key, accounts.len());
            s.cur = s.way;
            s
        }
        Key::Enter => {
            let account = &accounts[s.way];
            if account.api && account.command == Command::Setup {
                s.seq += 1;
                let job = Job::Key(s.seq, account.word.clone());
                s.waiting = Some(job.clone());
                s.job = Some(job);
                return s;
            }
            finish_way(s, None)
        }
        _ => s,
    }
}

fn finish_way(mut s: State, end: Option<KeyEnd>) -> State {
    let account = s.accounts()[s.way].clone();
    fold(&mut s, texts::ASK_WAY, &account.text);
    if account.model.is_empty() {
        let [first, second] = texts::no_model(&account.provider, &account.word);
        add(&mut s, info(&[first, second]));
    } else {
        add(&mut s, info(&[texts::will_use(&account.model)]));
    }
    if !account.api {
        return to_plan(s);
    }
    let state = key_state(&s, &account, end);
    s.key_state = Some(state);
    let place = texts::key_info(&account.place, &s.now.home);
    add(&mut s, info(&place));
    s.q = Q::Key;
    s.text.clear();
    s.err = None;
    s
}

fn key_state(s: &State, account: &Account, end: Option<KeyEnd>) -> KeyState {
    match account.command {
        Command::Own => KeyState::Own,
        Command::Setup => match end.unwrap_or(KeyEnd::Nothing) {
            KeyEnd::Came => KeyState::Came,
            KeyEnd::Unasked => KeyState::Unasked,
            KeyEnd::Nothing => KeyState::None,
        },
        Command::Empty => {
            if s.now.model.enabled && account.in_force {
                KeyState::Sends
            } else {
                KeyState::None
            }
        }
    }
}

fn p_key(mut s: State, key: Key) -> State {
    if key != Key::Enter {
        match key {
            Key::Backspace => {
                s.typed.pop_char();
                s.err = None;
            }
            Key::Char(c) => {
                s.typed.push_char(c);
                s.err = None;
            }
            _ => {}
        }
        return s;
    }
    let question = ask_of(&s);
    if s.typed.has_white() {
        s.err = Some(Refusal(texts::KEY_REFUSED.to_owned(), String::new()));
        return s;
    }
    if !s.typed.is_empty() {
        fold(&mut s, &question, texts::KEY_ENTERED);
        s.key = Some(KeyDone::Entered);
        return to_plan(s);
    }
    match s.key_state.unwrap_or(KeyState::None) {
        KeyState::Own => {
            fold(&mut s, &question, texts::KEY_COMMAND_KEPT);
            s.key = Some(KeyDone::Kept);
        }
        KeyState::Came => {
            fold(&mut s, &question, texts::KEY_KEPT);
            s.key = Some(KeyDone::Kept);
        }
        KeyState::Unasked | KeyState::Sends => {
            fold(&mut s, &question, texts::KEY_SETTINGS_KEPT);
            s.key = Some(KeyDone::Kept);
        }
        KeyState::None => {
            fold(&mut s, &question, texts::NO_KEY_ENTERED);
            let provider = plan::account(&s).map_or_else(String::new, |a| a.provider);
            let [first, second] = texts::no_key(&provider);
            add(&mut s, info(&[first, second]));
            s.key = Some(KeyDone::Later);
        }
    }
    to_plan(s)
}

fn p_apply(mut s: State, key: Key) -> State {
    let Some(answer) = yes_no(&mut s, key) else {
        return s;
    };
    fold(
        &mut s,
        texts::ASK_APPLY,
        if answer { texts::YES } else { texts::NO },
    );
    if answer {
        s.q = Q::Run;
        s.cur = 0;
        return s;
    }
    s.hist.push(Block::Shut(texts::CANCELLED.to_owned()));
    s.ended = true;
    s
}

#[cfg(test)]
mod tests {
    use super::{Input, Q, step};
    use crate::console::keys::Key;
    use crate::setup::folders;
    use crate::setup::machine::{Flags, Machine, history, lines, opened, since, whole};

    const Q_FOLDERS: &str = "◇  Which folders should bilbo search?";
    const Q_MODEL: &str = "◇  Should a model write notes about your sessions?";
    const Q_WAY: &str = "◇  Which account should bilbo use for the model?";
    const Q_TOOLS: &str = "◇  Which tools should bilbo work with?";

    fn world() -> Machine {
        Machine::new(Flags::default())
    }

    fn names(s: &super::State) -> Vec<String> {
        folders::state_hits(s)
            .into_iter()
            .map(|hit| hit.name)
            .collect()
    }

    fn press(m: &Machine, s: &super::State, key: Key) -> super::State {
        crate::setup::machine::settle(step(s.clone(), m, Input::Key(key)).0, m, None)
    }

    #[test]
    fn the_start() {
        let m = world();
        let s = m.go(&[]);
        assert_eq!(history(&s), vec!["┌  bilbo setup", "│"]);
        assert_eq!(
            opened(&s),
            lines(
                "
◈  Which tools should bilbo work with?
│  ◼ Claude Code  ‹
│  ◼ Codex
│  ◼ Antigravity
└  ↑↓ move · space check or uncheck · enter continue
"
            )
        );
    }

    #[test]
    fn down_and_space_uncheck_codex() {
        let m = world();
        assert_eq!(
            opened(&m.go(&["down", " "])),
            lines(
                "
◈  Which tools should bilbo work with?
│  ◼ Claude Code
│  ◻ Codex  ‹
│  ◼ Antigravity
└  ↑↓ move · space check or uncheck · enter continue
"
            )
        );
    }

    #[test]
    fn the_list_wraps_and_other_keys_do_nothing() {
        let m = world();
        assert!(opened(&m.go(&["up"])).contains(&"│  ◼ Antigravity  ‹".to_owned()));
        assert!(
            opened(&m.go(&["down", "down", "down"])).contains(&"│  ◼ Claude Code  ‹".to_owned())
        );
        let s = m.go(&[]);
        for key in [
            Key::Char('y'),
            Key::Char('n'),
            Key::Char('x'),
            Key::Left,
            Key::Right,
            Key::Tab,
            Key::Backspace,
            Key::CtrlD,
        ] {
            assert_eq!(press(&m, &s, key), s, "{key:?}");
        }
    }

    #[test]
    fn enter_folds_and_an_empty_list_is_an_answer() {
        let m = world();
        let s = m.go(&["down", " ", "enter"]);
        assert_eq!(
            since(&s, Q_TOOLS)[..3],
            [Q_TOOLS, "│  Claude Code, Antigravity", "│"]
        );
        let s = m.go(&[" ", "down", " ", "down", " ", "enter"]);
        assert_eq!(since(&s, Q_TOOLS)[..3], [Q_TOOLS, "│  No tools", "│"]);
    }

    #[test]
    fn missing_agy() {
        let m = Machine::new(Flags {
            missing: true,
            no_folders: false,
        });
        assert_eq!(
            opened(&m.go(&[])),
            lines(
                "
◈  Which tools should bilbo work with?
│  ◼ Claude Code  ‹
│  ◼ Codex
└  ↑↓ move · space check or uncheck · enter continue
"
            )
        );
        let text = history(&m.go(&["enter", "n", "n", "y"])).join("\n");
        assert!(!text.contains("Antigravity"));
    }

    #[test]
    fn the_notes_part_opens_with_a_no() {
        let m = world();
        let s = m.go(&["down", " ", "enter"]);
        assert_eq!(
            since(&s, Q_TOOLS),
            lines(
                "
◇  Which tools should bilbo work with?
│  Claude Code, Antigravity
│
●  Your agents can search Markdown notes you already keep, such as an Obsidian
│  vault. bilbo reads the folders you choose and never writes there.
│
◈  Search your own notes too?
│  ○ Yes / ◉ No
└  ←→ choose · enter continue
"
            )
        );
    }

    #[test]
    fn a_yes_says_the_left_out_vault_and_lists_what_was_found() {
        let m = world();
        assert_eq!(
            since(&m.to_list(&[]), "◇  Search your own notes too?"),
            lines(
                "
◇  Search your own notes too?
│  Yes
│
▲  Setup skipped ~/Documents/vault.
│  macOS can block background access to folders in ~/Documents.
│
◈  Which folders should bilbo search?
│  ◼ ~/vault (Obsidian vault)  ‹
│  ◼ ~/Notes
│  + Add a folder
└  ↑↓ move · space check or uncheck · enter continue
"
            )
        );
    }

    #[test]
    fn a_no_asks_nothing_more_about_notes() {
        let m = world();
        let s = m.go(&["enter", "n"]);
        assert_eq!(s.q, Q::Model);
        assert!(!history(&s).iter().any(|row| row.contains("Setup left out")));
    }

    #[test]
    fn the_add_row_in_its_three_looks() {
        let m = world();
        assert_eq!(
            opened(&m.to_list(&["down", " ", "down"])),
            lines(
                "
◈  Which folders should bilbo search?
│  ◼ ~/vault
│  ◻ ~/Notes
│  + ▏type or paste a folder's path
└  ↑↓ move · enter continue
"
            )
        );
        assert_eq!(
            opened(&m.to_list(&["down", "down", "~/Field Notes"]))[3],
            "│  + ~/Field Notes▏/"
        );
    }

    #[test]
    fn matches_stand_under_the_row_with_the_first_marked() {
        let m = world();
        assert_eq!(
            opened(&m.to_add(&["~/Fi"])),
            lines(
                "
◈  Which folders should bilbo search?
│  ◼ ~/vault
│  ◼ ~/Notes
│  + ~/Fi▏eld Notes/
│      Field Notes/  ‹
│      Field Trips/
└  tab complete · ↑↓ choose · enter add typed path · esc clear the path
"
            )
        );
    }

    #[test]
    fn down_moves_the_mark_and_the_completion_follows() {
        let m = world();
        let s = m.to_add(&["~/Fi", "down"]);
        assert_eq!(
            opened(&s)[3..6],
            [
                "│  + ~/Fi▏eld Trips/",
                "│      Field Notes/",
                "│      Field Trips/  ‹"
            ]
        );
        assert_eq!(
            opened(&m.to_add(&["~/Fi", "down", "down"]))[4],
            "│      Field Notes/  ‹"
        );
        assert_eq!(
            opened(&m.to_add(&["~/Fi", "up"]))[5],
            "│      Field Trips/  ‹"
        );
    }

    #[test]
    fn tab_takes_the_marked_match() {
        let m = world();
        assert_eq!(
            opened(&m.to_add(&["~/Fi", "tab"])),
            lines(
                "
◈  Which folders should bilbo search?
│  ◼ ~/vault
│  ◼ ~/Notes
│  + ~/Field Notes/▏
└  enter add typed path · esc clear the path
"
            )
        );
        assert_eq!(m.to_add(&["~/Fi", "down", "tab"]).text, "~/Field Trips/");
        assert_eq!(m.to_add(&["zz", "tab"]).text, "zz");
    }

    #[test]
    fn enter_adds_a_checked_row_above_the_add_row() {
        let m = world();
        assert_eq!(
            opened(&m.to_add(&["~/Fi", "tab", "enter"])),
            lines(
                "
◈  Which folders should bilbo search?
│  ◼ ~/vault
│  ◼ ~/Notes
│  ◼ ~/Field Notes
│  + ▏type or paste a folder's path
└  ↑↓ move · enter continue
"
            )
        );
    }

    #[test]
    fn the_completion_in_its_three_forms() {
        let m = world();
        let o = opened(&m.to_add(&["~/fn"]));
        assert_eq!(
            o[3..6],
            [
                "│  + ~/fn▏ → ~/Field Notes/",
                "│      Field Notes/  ‹",
                "└  tab complete · enter add typed path · esc clear the path"
            ]
        );
        let o = opened(&m.to_add(&["dev"]));
        assert_eq!(
            o[3..5],
            ["│  + dev▏ → ~/Developer/", "│      Developer/  ‹"]
        );
        assert_eq!(
            opened(&m.to_add(&["~/work/"])),
            lines(
                "
◈  Which folders should bilbo search?
│  ◼ ~/vault
│  ◼ ~/Notes
│  + ~/work/▏
│      notes/  ‹
│      site/
└  tab complete · ↑↓ choose · enter add typed path · esc clear the path
"
            )
        );
        assert_eq!(
            opened(&m.to_add(&["~/zz"])),
            lines(
                "
◈  Which folders should bilbo search?
│  ◼ ~/vault
│  ◼ ~/Notes
│  + ~/zz▏
└  enter add typed path · esc clear the path
"
            )
        );
    }

    #[test]
    fn five_matches_and_a_count_of_the_rest() {
        let m = world();
        assert_eq!(
            opened(&m.to_add(&["~/"])),
            lines(
                "
◈  Which folders should bilbo search?
│  ◼ ~/vault
│  ◼ ~/Notes
│  + ~/▏
│      Developer/  ‹
│      Field Notes/
│      Field Trips/
│      Library/
│      Music/
│      2 more: type to narrow the list
└  tab complete · ↑↓ choose · enter add typed path · esc clear the path
"
            )
        );
    }

    #[test]
    fn what_is_never_offered() {
        let m = world();
        let all = names(&m.to_add(&["~/"]));
        for gone in ["Documents", "Desktop", ".config", "Notes"] {
            assert!(!all.contains(&gone.to_owned()), "{gone}");
        }
        assert!(names(&m.to_add(&["~/."])).contains(&".config".to_owned()));
        assert!(names(&m.to_add(&["~/Notes/"])).is_empty());
        assert!(names(&m.to_add(&["~/Library/"])).is_empty());
        assert_eq!(
            names(&m.to_add(&["~/Developer/"])),
            ["garden", "shed", "website"]
        );
    }

    #[test]
    fn the_order_of_matches() {
        let m = world();
        assert_eq!(
            names(&m.to_add(&["~/Developer/s"]))[..2],
            ["shed", "website"]
        );
        assert_eq!(names(&m.to_add(&["~/fie"])), ["Field Notes", "Field Trips"]);
        assert_eq!(names(&m.to_add(&["~/trips"])), ["Field Trips"]);
    }

    #[test]
    fn a_missing_tilde_matches_the_home() {
        let m = world();
        assert_eq!(names(&m.to_add(&["mus"])), ["Music"]);
    }

    #[test]
    fn a_wrong_path_hangs_its_reason_under_the_path() {
        let m = world();
        assert_eq!(
            opened(&m.to_add(&["~/Field Note", "enter"])),
            lines(
                "
▲  Which folders should bilbo search?
│  ◼ ~/vault
│  ◼ ~/Notes
│  ▲ ~/Field Note▏
│    There's no folder at that path.
│    Check the spelling and try again.
└  enter add typed path · esc clear the path
"
            )
        );
        assert_eq!(
            opened(&m.to_add(&["~/Documents/journal", "enter"])),
            lines(
                "
▲  Which folders should bilbo search?
│  ◼ ~/vault
│  ◼ ~/Notes
│  ▲ ~/Documents/journal▏
│    Choose a folder outside ~/Documents.
│    macOS can block background access there.
└  enter add typed path · esc clear the path
"
            )
        );
    }

    #[test]
    fn a_file_whose_folder_is_in_the_list() {
        let m = world();
        let last = |rows: Vec<String>| rows[rows.len() - 2].clone();
        assert_eq!(
            last(opened(&m.to_add(&["~/Notes/todo.md", "enter"]))),
            "│    Its folder, ~/Notes, is already checked."
        );
        assert_eq!(
            last(opened(&m.to_list(&[
                "down",
                " ",
                "down",
                "~/Notes/todo.md",
                "enter"
            ]))),
            "│    Its folder, ~/Notes, is in the list: check it there."
        );
    }

    #[test]
    fn the_reason_goes_at_the_first_edit_and_at_esc_and_the_matches_go_while_it_shows() {
        let m = world();
        let s = m.to_add(&["~/Fi", "x", "enter"]);
        assert!(s.err.is_some());
        assert_eq!(opened(&s).len(), 7);
        assert!(press(&m, &s, Key::Backspace).err.is_none());
        assert!(press(&m, &s, Key::Esc).err.is_none());
        assert_eq!(press(&m, &s, Key::Esc).text, "");
        assert!(press(&m, &s, Key::Up).err.is_some());
        assert!(press(&m, &s, Key::Tab).err.is_some());
    }

    #[test]
    fn the_mended_path_has_its_matches_back() {
        let m = world();
        let s = m.to_add(&["~/Field Note", "enter", "s"]);
        assert_eq!(
            opened(&s)[3..6],
            [
                "│  + ~/Field Notes▏/",
                "│      Field Notes/  ‹",
                "└  tab complete · enter add typed path · esc clear the path"
            ]
        );
    }

    #[test]
    fn a_duplicate_checks_its_row_and_takes_the_cursor() {
        let m = world();
        let s = m.to_list(&[" ", "down", "down", "~/vault/", "enter"]);
        assert_eq!(
            opened(&s),
            lines(
                "
◈  Which folders should bilbo search?
│  ◼ ~/vault (Obsidian vault)  ‹
│  ◼ ~/Notes
│  + Add a folder
└  ↑↓ move · space check or uncheck · enter continue
"
            )
        );
        assert_eq!(s.rows.len(), 2);
    }

    #[test]
    fn enter_adds_what_is_typed_and_drops_a_trailing_slash() {
        let m = world();
        let s = m.to_add(&["~/work/", "enter"]);
        assert_eq!(
            s.rows.last().and_then(|r| r.path.clone()),
            Some("/Users/you/work".into())
        );
        assert_eq!(s.text, "");

        let m = Machine::new(Flags::default());
        let model = format!("{} and more words {}", "a".repeat(40), "b".repeat(30));
        let mut now = m.now(false);
        now.model.providers[0].model = model.clone();
        let s = crate::setup::machine::go(&m, now, &["enter", "n", "y", "enter"]);
        let rows = whole(&s);
        let at = rows
            .iter()
            .position(|r| r.starts_with("●  bilbo will use"))
            .expect("the line");
        assert!(
            rows[at].chars().count() <= 80 && rows[at + 1].starts_with("│  "),
            "{rows:?}"
        );
        let said: Vec<&str> = rows[at..at + 2].iter().flat_map(|r| r.split(' ')).collect();
        assert!(said.contains(&"words") && said.iter().any(|w| w.ends_with("b.")));

        let tricky = format!("{}{} tail", "a".repeat(30), "\u{202e}".repeat(7));
        let mut again = m.now(false);
        again.model.providers[0].model = tricky;
        let s = crate::setup::machine::go(&m, again, &["enter", "n", "y", "enter"]);
        let rows = whole(&s);
        assert!(rows.iter().all(|r| r.chars().count() <= 80), "{rows:?}");
        assert!(rows.iter().any(|r| r.contains("tail")), "{rows:?}");
        assert!(rows.iter().all(|r| !r.contains('\u{202e}')));
    }

    #[test]
    fn matches_leave_out_folders_in_the_list_checked_or_not() {
        let m = world();
        let s = m.to_list(&[" ", "down", " ", "down", "~/Not"]);
        assert!(!names(&s).contains(&"Notes".to_owned()));
        assert_eq!(
            names(&m.to_add(&["~/Fi", "tab", "enter", "~/Fi"])),
            ["Field Trips"]
        );
    }

    #[test]
    fn the_keys_on_the_add_row() {
        let m = world();
        let s = m.to_add(&[]);
        for key in [Key::Char(' '), Key::Backspace, Key::Left, Key::Tab] {
            assert_eq!(press(&m, &s, key), s, "{key:?}");
        }
        assert_eq!(press(&m, &s, Key::Char('x')).text, "x");
        assert_eq!(press(&m, &s, Key::Char('/')).text, "/");
        let s = m.to_add(&["ab", " ", "c"]);
        assert_eq!(s.text, "ab c");
        assert_eq!(press(&m, &s, Key::Backspace).text, "ab ");
        assert_eq!(press(&m, &m.to_add(&[]), Key::Up).cur, 1);
        assert_eq!(press(&m, &m.to_add(&[]), Key::Down).cur, 0);
    }

    #[test]
    fn up_and_down_with_text_move_the_mark_and_leave_the_row() {
        let m = world();
        let s = m.to_add(&["ab", "up"]);
        assert_eq!((s.text.as_str(), s.cur), ("ab", 2));
        let s = m.to_add(&["~/Fi", "down"]);
        assert_eq!((s.text.as_str(), s.cur, s.mark), ("~/Fi", 2, 1));
    }

    #[test]
    fn slash_and_tilde_jump_from_a_folder_row() {
        let m = world();
        let s = m.to_list(&["/"]);
        assert_eq!((s.cur, s.text.as_str()), (2, "/"));
        assert_eq!(m.to_list(&["~/Field Notes"]).text, "~/Field Notes");
        assert_eq!(m.to_list(&["~/Field Notes", "enter"]).rows.len(), 3);
        assert_eq!(m.to_list(&["a", "b", " "]).text, "");
    }

    #[test]
    fn esc_clears_the_text_and_otherwise_cancels() {
        let m = world();
        let s = m.to_add(&["ab", "esc"]);
        assert_eq!((s.text.as_str(), s.cur, s.ended), ("", 2, false));
        assert!(press(&m, &s, Key::Esc).ended);
        assert!(m.to_list(&["esc"]).ended);
        assert!(m.to_add(&["ab", "ctrl-c"]).ended);
    }

    #[test]
    fn enter_on_the_empty_add_row_folds_the_list() {
        let m = world();
        let s = m.to_add(&["~/Fi", "tab", "enter", "enter"]);
        assert_eq!(
            since(&s, Q_FOLDERS)[..3],
            [Q_FOLDERS, "│  ~/vault, ~/Notes, ~/Field Notes", "│"]
        );
        let s = m.to_list(&[" ", "down", " ", "down", "enter"]);
        assert_eq!(since(&s, Q_FOLDERS)[..3], [Q_FOLDERS, "│  No folders", "│"]);
    }

    #[test]
    fn a_long_path_shows_its_end_after_an_ellipsis() {
        let m = world();
        let long = format!("/{}", "x".repeat(100));
        let rows = opened(&m.to_add(&[&long]));
        assert!(rows[3].starts_with("│  + …") && rows[3].ends_with("x▏"));
        assert!(rows[3].chars().count() - 1 < 80);
    }

    #[test]
    fn no_folders() {
        let m = Machine::new(Flags {
            missing: false,
            no_folders: true,
        });
        let s = m.go(&["enter", "y"]);
        assert_eq!(
            since(&s, "◇  Search your own notes too?"),
            lines(
                "
◇  Search your own notes too?
│  Yes
│
●  bilbo looked for an Obsidian vault and a ~/Notes folder, and found neither.
│
◈  Which folders should bilbo search?
│  + ▏type or paste a folder's path
└  enter continue without a folder
"
            )
        );
        let s = m.go(&["enter", "y", "~/Fi"]);
        assert_eq!(names(&s), ["Field Notes", "Field Trips"]);
        assert!(names(&m.go(&["enter", "y", "~/vau"])).is_empty());
        let s = m.go(&["enter", "y", "~/Field Notes", "enter"]);
        assert_eq!(
            opened(&s),
            lines(
                "
◈  Which folders should bilbo search?
│  ◼ ~/Field Notes
│  + ▏type or paste a folder's path
└  ↑↓ move · enter continue
"
            )
        );
        assert_eq!(m.go(&["enter", "y", "enter"]).q, Q::Model);
    }

    #[test]
    fn keys_of_the_yes_or_no() {
        let m = world();
        let s = m.go(&["enter"]);
        assert_eq!(
            opened(&m.go(&["enter", "right"]))[..2],
            ["◈  Search your own notes too?", "│  ◉ Yes / ○ No"]
        );
        assert_eq!(m.go(&["enter", "right", "enter"]).q, Q::Folders);
        assert_eq!(m.go(&["enter", "right", "left", "enter"]).q, Q::Model);
        assert_eq!(m.go(&["enter", "y"]).q, Q::Folders);
        for key in [
            Key::Char('x'),
            Key::Up,
            Key::Down,
            Key::Char(' '),
            Key::Tab,
            Key::Backspace,
        ] {
            assert_eq!(press(&m, &s, key), s, "{key:?}");
        }
    }

    #[test]
    fn the_model_block_opens() {
        let m = world();
        let s = m.go(&["enter", "n"]);
        assert_eq!(
            since(&s, "◇  Search your own notes too?")[3..],
            lines(
                "
●  An AI model can read your finished sessions and write notes about them for
│  later sessions. If you say yes, bilbo sends the text of all your finished
│  Claude Code, Codex and Antigravity sessions to Anthropic or OpenAI, with the
│  account you pick next.
│
◈  Should a model write notes about your sessions?
│  ○ Yes / ◉ No
└  ←→ choose · enter continue
"
            )
        );
    }

    #[test]
    fn a_yes_asks_the_account() {
        let m = world();
        assert_eq!(
            since(&m.go(&["enter", "n", "y"]), Q_MODEL),
            lines(
                "
◇  Should a model write notes about your sessions?
│  Yes
│
◈  Which account should bilbo use for the model?
│  ◉ Your Claude Code login (uses your Claude plan)  ‹
│  ○ Anthropic API key (billed to your Anthropic account)
│  ○ OpenAI API key (billed to your OpenAI account)
└  ↑↓ choose · enter continue
"
            )
        );
        assert!(
            opened(&m.go(&["enter", "n", "y", "up"]))
                .contains(&"│  ◉ OpenAI API key (billed to your OpenAI account)  ‹".to_owned())
        );
    }

    #[test]
    fn a_yes_then_the_login_goes_straight_to_the_plan() {
        let m = world();
        let s = m.go(&["enter", "n", "y", "enter"]);
        assert_eq!(s.q, Q::Apply);
        assert_eq!(
            since(&s, Q_WAY)[..5],
            lines(
                "
◇  Which account should bilbo use for the model?
│  Your Claude Code login (uses your Claude plan)
│
●  bilbo will use claude-sonnet-5-5.
│
"
            )
        );
    }

    #[test]
    fn the_model_text_names_the_checked_tools_with_sessions() {
        use crate::setup::{plan, texts};
        let m = world();
        let kept = |parts: &[&str]| texts::model_info(&plan::sessions(&m.go(parts)).names);
        assert_eq!(
            kept(&["down", " ", "enter", "n"])[1..],
            [
                "later sessions. If you say yes, bilbo sends the text of all your finished",
                "Claude Code and Antigravity sessions to Anthropic or OpenAI, with the account",
                "you pick next."
            ]
        );
        assert_eq!(
            kept(&[" ", "enter", "n"])[2..],
            [
                "Codex and Antigravity sessions to Anthropic or OpenAI, with the account you",
                "pick next."
            ]
        );
        assert_eq!(
            kept(&["down", " ", "down", " ", "enter", "n"])[1..],
            [
                "later sessions. If you say yes, bilbo sends the text of all your finished",
                "Claude Code sessions to Anthropic or OpenAI, with the account you pick next."
            ]
        );
        let both = kept(&["enter", "n"]);
        assert_eq!(
            both[2..],
            [
                "Claude Code, Codex and Antigravity sessions to Anthropic or OpenAI, with the",
                "account you pick next."
            ]
        );
        assert!(both.iter().all(|l| l.chars().count() + 3 <= 80));
    }

    #[test]
    fn a_no_asks_nothing_more_and_opens_the_plan() {
        let m = world();
        let s = m.go(&["enter", "n", "n"]);
        assert_eq!(s.q, Q::Apply);
        assert_eq!(since(&s, Q_MODEL)[..3], [Q_MODEL, "│  No", "│"]);
    }

    #[test]
    fn no_session_kept_skips_the_model_part() {
        let m = world();
        let s = m.go(&[" ", "down", " ", "down", " ", "enter", "n"]);
        assert_eq!(s.q, Q::Apply);
        assert!(history(&s).iter().all(|l| !l.contains("Should a model")));
        let frame = crate::setup::draw::render(&s, &crate::console::view::View::HUMAN);
        assert_eq!(
            frame.open[0],
            "\u{1b}[34m●\u{1b}[39m  No tool is checked, so setup skips the AI notes part."
        );
    }

    #[test]
    fn the_key_is_asked_for_itself_after_the_model_text() {
        let m = world();
        assert_eq!(
            since(&m.to_key("down", &[]), Q_WAY),
            lines(
                "
◇  Which account should bilbo use for the model?
│  Anthropic API key (billed to your Anthropic account)
│
●  bilbo will use claude-sonnet-5-5.
│
●  When you finish setup, bilbo saves the key in your macOS keychain.
│
◈  What is your Anthropic API key?
│  ▏
└  enter continue · leave it empty to add it later
"
            )
        );
    }

    #[test]
    fn each_character_shows_as_a_star() {
        let m = world();
        let typed: Vec<String> = "sk-ant-123".chars().map(String::from).collect();
        let parts: Vec<&str> = typed.iter().map(String::as_str).collect();
        let s = m.to_key("down", &parts);
        let rows = opened(&s);
        assert_eq!(
            rows[rows.len() - 2..],
            [
                "│  **********▏",
                "└  enter continue · leave it empty to add it later"
            ]
        );
        assert_eq!(s.typed.expose(), b"sk-ant-123");
        assert!(!rows.join("\n").contains("sk-ant"));
        assert_eq!(
            opened(&press(&m, &s, Key::Backspace))[rows.len() - 2],
            "│  *********▏"
        );
    }

    #[test]
    fn a_long_key_shows_an_ellipsis_and_the_last_75_stars() {
        let m = world();
        let key = |n: usize| -> Vec<String> { "k".repeat(n).chars().map(String::from).collect() };
        let show = |n: usize| {
            let typed = key(n);
            let parts: Vec<&str> = typed.iter().map(String::as_str).collect();
            let s = m.to_key("down", &parts);
            (opened(&s)[1].clone(), s.typed.char_count())
        };
        let (row, count) = show(100);
        assert_eq!(row, format!("│  …{}▏", "*".repeat(75)));
        assert_eq!(count, 100);
        assert_eq!(show(76).0, format!("│  {}▏", "*".repeat(76)));
        assert_eq!(show(77).0, format!("│  …{}▏", "*".repeat(75)));
    }

    #[test]
    fn enter_takes_it_and_the_fold_never_shows_it() {
        let m = world();
        let s = m.to_key("down", &["s", "k", "-", "a", "enter"]);
        let first = "◇  What is your Anthropic API key?";
        assert_eq!(since(&s, first)[..3], [first, "│  Key entered", "│"]);
        assert!(!history(&s).join("\n").contains("sk-a"));
        assert_eq!(s.q, Q::Apply);
    }

    #[test]
    fn an_empty_line_puts_it_off() {
        let m = world();
        let s = m.to_key("down", &["enter"]);
        assert_eq!(
            since(&s, "◇  What is your Anthropic API key?")[..6],
            lines(
                "
◇  What is your Anthropic API key?
│  No key entered
│
●  bilbo can't send anything to Anthropic without the key. To add it later, run
│  bilbo setup --ask
│
"
            )
        );
    }

    #[test]
    fn a_key_with_a_space_is_refused() {
        let m = world();
        let s = m.to_key("down", &["a", "b", " ", "c", "d", "enter"]);
        assert_eq!(
            opened(&s),
            lines(
                "
▲  What is your Anthropic API key?
│  *****▏
└  The key contains a space. Use Backspace to correct it.
"
            )
        );
        let frame = crate::setup::draw::render(&s, &crate::console::view::View::HUMAN);
        assert!(frame.open.contains(&"\u{1b}[33m└\u{1b}[39m  \u{1b}[33mThe key contains a space. Use Backspace to correct it.\u{1b}[39m".to_owned()));
        assert!(press(&m, &s, Key::Backspace).err.is_none());
        assert_eq!(press(&m, &s, Key::Left), s);
        assert_eq!(s.q, Q::Key);
    }

    #[test]
    fn openai_names_its_own_provider_and_model() {
        let m = world();
        let s = m.to_key("up", &["x", "enter"]);
        let done = history(&s);
        assert!(done.contains(&"●  bilbo will use gpt-6.1-sol.".to_owned()));
        assert!(done.contains(&"◇  What is your OpenAI API key?".to_owned()));
        assert!(
            whole(&s)
                .iter()
                .any(|l| l.contains("│  Use gpt-6.1-sol with your OpenAI API key"))
        );
    }

    #[test]
    fn the_login_asks_no_key() {
        let m = world();
        assert_eq!(m.go(&["enter", "n", "y", "enter"]).q, Q::Apply);
    }

    #[test]
    fn esc_and_ctrl_c_end_the_run_from_every_piece() {
        let m = world();
        let walk: [&str; 13] = [
            "down", " ", "enter", "y", "down", " ", "down", "~/Fi", "tab", "enter", "enter", "y",
            "enter",
        ];
        let paths: Vec<Vec<&str>> = vec![
            vec![],
            vec!["enter"],
            vec!["enter", "y"],
            vec!["enter", "y", "down", "down"],
            vec!["enter", "n"],
            vec!["enter", "n", "y"],
            vec!["enter", "n", "y", "down", "enter", "a", "b"],
            vec!["enter", "n", "y", "enter"],
            walk.to_vec(),
        ];
        for keys in paths {
            for key in [Key::Esc, Key::CtrlC] {
                let s = m.go(&keys);
                let s = press(&m, &s, key);
                assert!(s.ended, "{keys:?}");
                let frame = crate::setup::draw::render(&s, &crate::console::view::View::PLAIN);
                assert!(frame.open.is_empty());
                assert_eq!(
                    history(&s).last().map(String::as_str),
                    Some("└  Cancelled. Nothing changed.")
                );
                assert_eq!(press(&m, &s, Key::Enter), s);
            }
        }
    }

    #[test]
    fn the_open_question_turns_to_a_square() {
        let m = world();
        let s = press(&m, &m.go(&["enter", "n"]), Key::Esc);
        let done = history(&s);
        assert_eq!(
            done[done.len() - 3..],
            lines(
                "
■  Should a model write notes about your sessions?
│
└  Cancelled. Nothing changed.
"
            )
        );
        let frame = crate::setup::draw::render(&s, &crate::console::view::View::HUMAN);
        assert_eq!(
            frame.history.last().map(|b| b[0].clone()),
            Some(
                "\u{1b}[31m■  Should a model write notes about your sessions?\u{1b}[39m".to_owned()
            )
        );
    }

    #[test]
    fn ctrl_d_does_nothing_and_esc_with_text_does_not_cancel() {
        let m = world();
        let walk = [
            "down", " ", "enter", "y", "down", " ", "down", "~/Fi", "tab", "enter", "enter", "y",
            "enter",
        ];
        for keys in [
            vec![],
            vec!["enter"],
            vec!["enter", "y"],
            vec!["enter", "y", "down", "down", "a", "b"],
            vec!["enter", "n", "y"],
            walk.to_vec(),
        ] {
            let s = m.go(&keys);
            assert_eq!(press(&m, &s, Key::CtrlD), s);
        }
        assert!(!m.to_add(&["ab", "esc"]).ended);
    }
}

#[cfg(test)]
mod rules {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;

    use super::{
        Command, Decided, InForce, Input, KeyDone, KeyEnd, Probed, Q, Scheduler, State, Suggested,
        Table, step,
    };
    use crate::console::keys::Key;
    use crate::console::view::View;
    use crate::setup::draw::render;
    use crate::setup::folders::{self, Listing};
    use crate::setup::machine::{Flags, Machine, go, history, opened, plain_view, whole};
    use crate::setup::plan;

    const WALK: [&str; 14] = [
        "down", " ", "enter", "y", "down", " ", "down", "~/Fi", "tab", "enter", "enter", "y",
        "enter", "enter",
    ];

    fn world() -> Machine {
        Machine::new(Flags::default())
    }

    fn model_part(lines: &[String]) -> Vec<String> {
        let at = lines
            .iter()
            .position(|l| l.starts_with("Save the notes"))
            .unwrap_or(0);
        lines[at + 1..]
            .iter()
            .take_while(|l| !l.starts_with("Check"))
            .cloned()
            .collect()
    }

    fn at(path: &str) -> PathBuf {
        PathBuf::from(path)
    }

    fn table(path: &str, kind: Option<&str>) -> Table {
        Table {
            path: at(path),
            kind: kind.map(str::to_owned),
            folder: true,
            guarded: false,
        }
    }

    fn press(m: &Machine, s: &State, key: Key) -> State {
        crate::setup::machine::settle(step(s.clone(), m, Input::Key(key)).0, m, None)
    }

    fn typing(m: &Machine, s: State, text: &str) -> State {
        text.chars().fold(s, |s, c| press(m, &s, Key::Char(c)))
    }

    fn lines_of(m: &Machine, now: super::Now, keys: &[&str]) -> Vec<String> {
        plan::lines(&go(m, now, keys))
    }

    #[test]
    fn a_listing_that_comes_late_shows_nothing_for_the_text_typed_now() {
        let m = world();
        let mut s = m.to_add(&[]);
        let mut asks = Vec::new();
        let text = ["~/work/", "\u{8}\u{8}\u{8}\u{8}\u{8}\u{8}\u{8}", "~/Fi"];
        for part in text {
            for c in part.chars() {
                let key = if c == '\u{8}' {
                    Key::Backspace
                } else {
                    Key::Char(c)
                };
                let (next, request) = step(s, &m, Input::Key(key));
                s = next;
                asks.extend(request);
            }
        }
        assert_eq!(asks, [at("/Users/you"), at("/Users/you/work")]);
        let late = Listing::under(
            &at("/Users/you/work"),
            &["notes", "site", "Finished"],
            false,
        );
        let (s, _) = step(s, &m, Input::Listing(at("/Users/you/work"), late));
        assert!(folders::state_hits(&s).is_empty());
        let rows = whole(&s);
        assert!(!rows.iter().any(|row| row.contains("Finished")));
        let (s, _) = step(
            s,
            &m,
            Input::Listing(at("/Users/you"), m.listing(&at("/Users/you"))),
        );
        let names: Vec<String> = folders::state_hits(&s)
            .into_iter()
            .map(|hit| hit.name)
            .collect();
        assert_eq!(names, ["Field Notes", "Field Trips"]);
    }

    #[test]
    fn a_folder_is_asked_for_once_and_never_under_a_guarded_place() {
        let m = world();
        let mut s = m.to_add(&[]);
        m.links_asked.set(0);
        let mut asks: Vec<PathBuf> = Vec::new();
        for text in [
            "~/work/",
            "~/work/",
            "~/Documents/x",
            "~/documents/x",
            "~/x/../Documents/y",
            "/Volumes/z",
            "work/notes",
        ] {
            for c in text.chars() {
                let (next, request) = step(s, &m, Input::Key(Key::Char(c)));
                s = next;
                asks.extend(request);
            }
            s = press(&m, &s, Key::Esc);
        }
        assert_eq!(
            asks,
            [
                at("/Users/you"),
                at("/Users/you/work"),
                at("/Users/you/x"),
                at("/")
            ]
        );

        let mut s = m.to_add(&[]);
        m.links_asked.set(0);
        let mut more: Vec<PathBuf> = Vec::new();
        for text in ["~other/x", "~x/y/", "~/zz/", "~//ww/"] {
            for c in text.chars() {
                let (next, request) = step(s, &m, Input::Key(Key::Char(c)));
                s = next;
                more.extend(request);
            }
            s = press(&m, &s, Key::Esc);
        }
        assert_eq!(
            more,
            [at("/Users/you"), at("/Users/you/zz"), at("/Users/you/ww")]
        );
        assert_eq!(m.links_asked.get(), 0);
    }

    fn found(paths: &[&str]) -> Vec<Suggested> {
        paths
            .iter()
            .map(|path| Suggested {
                path: at(path),
                hint: None,
            })
            .collect()
    }

    fn warning_of(s: &State) -> Vec<String> {
        history(s)
            .into_iter()
            .chain(whole(s))
            .filter(|row| row.contains("skipped") || row.contains("macOS can block"))
            .collect()
    }

    #[test]
    fn skipped_folders_are_said_in_one_warning() {
        let m = world();
        *m.suggestions.borrow_mut() = Some(found(&["/Users/you/Documents/a"]));
        let s = m.go(&["enter", "y"]);
        assert_eq!(
            warning_of(&s),
            [
                "▲  Setup skipped ~/Documents/a.",
                "│  macOS can block background access to folders in ~/Documents."
            ]
        );
        *m.suggestions.borrow_mut() =
            Some(found(&["/Users/you/Documents/a", "/Users/you/Documents/b"]));
        let s = m.go(&["enter", "y"]);
        assert_eq!(
            warning_of(&s),
            [
                "▲  Setup skipped ~/Documents/a and ~/Documents/b.",
                "│  macOS can block background access to folders in ~/Documents."
            ]
        );
        *m.suggestions.borrow_mut() =
            Some(found(&["/Users/you/Documents/a", "/Users/you/Desktop/b"]));
        let s = m.go(&["enter", "y"]);
        assert_eq!(
            warning_of(&s),
            [
                "▲  Setup skipped ~/Documents/a and ~/Desktop/b.",
                "│  macOS can block background access to folders in ~/Documents and ~/Desktop."
            ]
        );
    }

    #[test]
    fn a_found_folder_passes_the_admission_a_typed_one_passes() {
        let m = world();
        m.probes.borrow_mut().extend([
            (
                at("/Users/you/viaLink"),
                Probed::Folder(at("/Users/you/Documents/deep")),
            ),
            (
                at("/Users/you/inStore"),
                Probed::Folder(at("/Users/you/.local/share/bilbo/x")),
            ),
            (
                at("/Users/you/holder"),
                Probed::Folder(at("/Users/you/.local/share")),
            ),
            (at("/Users/you/toHome"), Probed::Folder(at("/Users/you"))),
        ]);
        *m.suggestions.borrow_mut() = Some(found(&[
            "/Users/you/Documents/text",
            "/Users/you/viaLink",
            "/Users/you/inStore",
        ]));
        m.links.borrow_mut().clear();
        let s = {
            let mut s = super::start(Arc::new(m.now(false)), &m);
            s = press(&m, &s, Key::Enter);
            m.probed.borrow_mut().clear();
            press(&m, &s, Key::Char('y'))
        };
        assert!(s.rows.is_empty());
        assert!(!m.probed.borrow().contains(&at("/Users/you/Documents/text")));
        assert_eq!(
            warning_of(&s),
            [
                "▲  Setup skipped ~/Documents/text and ~/viaLink.",
                "│  macOS can block background access to folders in ~/Documents."
            ]
        );
        *m.suggestions.borrow_mut() = Some(found(&[
            "/Users/you/inStore",
            "/Users/you/holder",
            "/Users/you/toHome",
        ]));
        let s = m.go(&["enter", "y"]);
        assert!(s.rows.is_empty());
        assert!(warning_of(&s).is_empty());
        let shown = whole(&s).join("\n");
        assert!(shown.contains("●  bilbo found no notes folders to suggest."));
        assert!(!shown.contains("found neither"));

        let m = world();
        m.probes.borrow_mut().insert(
            at("/Users/you/.claude/projects"),
            Probed::Folder(at("/Users/you/.claude/projects")),
        );
        *m.suggestions.borrow_mut() = Some(found(&[
            "/Users/you/.codex/sessions",
            "/Users/you/.claude/projects",
        ]));
        m.probes.borrow_mut().insert(
            at("/Users/you/.codex/sessions"),
            Probed::Folder(at("/Users/you/.codex/sessions")),
        );
        let mut now = m.now(true);
        now.declares = true;
        now.tools[0].enabled = false;
        now.tools[0].switch = Decided::Undecided;
        let s = go(&m, now.clone(), &["enter", "y"]);
        assert!(
            s.rows.is_empty(),
            "a session tool's folder is no suggestion"
        );
        *m.suggestions.borrow_mut() = Some(Vec::new());
        let s = go(&m, now, &[" ", "enter", "y", "~/.claude/projects", "enter"]);
        assert_eq!(
            s.err.as_ref().map(|r| r.0.as_str()),
            Some("bilbo already uses that folder for sessions.")
        );

        let m = world();
        m.probes.borrow_mut().insert(
            at("/Users/you/.claude/projects"),
            Probed::Folder(at("/Users/you/.claude/projects")),
        );
        *m.suggestions.borrow_mut() = Some(Vec::new());
        let mut empty = m.now(true);
        empty.declares = true;
        empty.tables = Vec::new();
        let s = go(
            &m,
            empty,
            &[" ", "enter", "y", "~/.claude/projects", "enter"],
        );
        assert!(s.err.is_none(), "{:?}", s.err);
        assert_eq!(
            s.rows.last().and_then(|r| r.path.clone()),
            Some(at("/Users/you/.claude/projects"))
        );
    }

    #[test]
    fn a_folder_followed_before_this_run_is_a_row_whatever_its_place() {
        let m = world();
        let mut now = m.now(true);
        now.declares = true;
        now.tables = vec![
            table("/Users/you/.local/share/bilbo/followed", Some("markdown")),
            Table {
                path: at("/Users/you/Documents/guarded"),
                kind: Some("markdown".to_owned()),
                folder: true,
                guarded: true,
            },
        ];
        *m.suggestions.borrow_mut() = Some(Vec::new());
        let s = go(&m, now.clone(), &["enter", "y"]);
        assert_eq!(s.rows.len(), 1);
        assert!(s.rows[0].on);
        assert!(warning_of(&s).is_empty());
        let s = go(&m, now, &["enter", "n"]);
        let kept = plan::follows(&s).list;
        assert!(
            kept.iter()
                .any(|t| t.path == at("/Users/you/Documents/guarded"))
        );
        assert!(
            !kept
                .iter()
                .any(|t| t.path == at("/Users/you/.local/share/bilbo/followed"))
        );
    }

    #[test]
    fn a_run_with_nothing_due_draws_the_title_the_box_and_apply() {
        let m = world();
        let mut now = m.now(false);
        now.declares = true;
        now.model.undecided = false;
        for tool in &mut now.tools {
            tool.switch = Decided::Set;
        }
        let s = go(&m, now, &[]);
        assert_eq!(s.q, Q::Apply);
        assert!(s.yes);
        let rows = whole(&s);
        assert!(rows.iter().any(|row| row.contains("Setup will")));
        assert_eq!(rows[rows.len() - 2], "│  ◉ Yes / ○ No");
        assert_eq!(history(&s), ["┌  bilbo setup", "│"]);
    }

    #[test]
    fn a_tool_a_variable_decides_is_not_listed_and_is_said() {
        let m = world();
        let mut now = m.now(false);
        now.tools[0].switch = Decided::Variable {
            name: "BILBO_SETUP_CLAUDE_ENABLED".to_owned(),
        };
        let s = go(&m, now.clone(), &[]);
        assert!(s.rows.iter().all(|row| row.label != "Claude Code"));
        let said = whole(&s).join("\n");
        assert!(said.contains(
            "●  BILBO_SETUP_CLAUDE_ENABLED is set, so setup will add bilbo to Claude Code."
        ));
        assert_eq!(
            plan::lines(&go(&m, now.clone(), &["enter", "n", "n"]))[0],
            "Add bilbo to Claude Code, Codex and Antigravity"
        );
        now.tools[0].enabled = false;
        let s = go(&m, now, &[]);
        assert!(
            whole(&s)
                .join("\n")
                .contains("is set, so setup will leave Claude Code out.")
        );
        assert_eq!(
            plan::lines(&{
                let mut off = m.now(false);
                off.tools[0].switch = Decided::Variable {
                    name: "V".to_owned(),
                };
                off.tools[0].enabled = false;
                go(&m, off, &["enter", "n", "n"])
            })[0],
            "Add bilbo to Codex and Antigravity"
        );
    }

    #[test]
    fn no_tool_found_says_so_in_the_questions_place() {
        let m = world();
        let mut now = m.now(false);
        for tool in &mut now.tools {
            tool.found = false;
        }
        let s = go(&m, now, &[]);
        assert_eq!(s.q, Q::Notes);
        let rows = whole(&s);
        assert_eq!(
            rows[..3],
            [
                "●  bilbo couldn't find Claude Code, Codex or Antigravity.",
                "│  Once one is available, run",
                "│  bilbo setup"
            ]
        );
        assert!(s.rows.is_empty());
    }

    #[test]
    fn the_model_part_a_variable_decides_is_said_and_skipped() {
        let m = world();
        let mut now = m.now(false);
        now.model.variable = Some("BILBO_DERIVE_ENABLED".to_owned());
        let s = go(&m, now, &["enter", "n"]);
        assert_eq!(s.q, Q::Apply);
        assert!(s.model.is_none());
        assert!(
            whole(&s)
                .join("\n")
                .contains("Setup skips the AI notes questions while BILBO_DERIVE_ENABLED is set.")
        );

        let mut quiet = m.now(false);
        quiet.model.variable = Some("BILBO_LLM_PROVIDER".to_owned());
        let s = go(
            &m,
            quiet.clone(),
            &[" ", "down", " ", "down", " ", "enter", "n"],
        );
        let said = whole(&s).join("\n");
        assert!(
            said.contains("No tool is checked, so setup skips the AI notes part."),
            "{said}"
        );
        assert!(!said.contains("BILBO_LLM_PROVIDER"));
        let mut again = quiet;
        again.declares = true;
        again.tools.iter_mut().for_each(|t| t.switch = Decided::Set);
        again.tools[0].enabled = true;
        again.tables = Vec::new();
        let s = go(&m, again, &[]);
        let said = whole(&s).join("\n");
        assert!(
            said.contains(
                "bilbo isn't set to keep any sessions, so setup skips the AI notes part."
            ),
            "{said}"
        );
        assert!(!said.contains("BILBO_LLM_PROVIDER"));
    }

    #[test]
    fn the_end_of_input_cancels_at_every_question() {
        let m = world();
        let paths: [&[&str]; 7] = [
            &[],
            &["enter"],
            &["enter", "y"],
            &["enter", "n"],
            &["enter", "n", "y"],
            &["enter", "n", "y", "down", "enter"],
            &["enter", "n", "n"],
        ];
        for keys in paths {
            let s = m.go(keys);
            let ask = super::ask_of(&s);
            let (s, _) = step(s, &m, Input::End);
            assert!(s.ended, "{keys:?}");
            let done = history(&s);
            assert_eq!(done[done.len() - 3], format!("■  {ask}"));
            assert_eq!(done[done.len() - 1], "└  Cancelled. Nothing changed.");
        }
    }

    #[test]
    fn with_no_paint_no_tone_is_drawn_and_the_marked_row_says_so() {
        let m = world();
        for n in 0..=WALK.len() {
            let f = render(&m.go(&WALK[..n]), &plain_view());
            for line in f.history.iter().flatten().chain(f.open.iter()) {
                assert!(!line.contains('\u{1b}'), "{line}");
            }
        }
        let f = render(&m.go(&[]), &plain_view());
        assert!(f.open[1].ends_with("Claude Code  ‹"));
        assert!(!f.open[2].ends_with('‹'));
    }

    #[test]
    fn with_no_unicode_every_glyph_of_the_look_is_ascii() {
        let m = world();
        let view = View {
            terminal: true,
            human: true,
            paint: false,
            unicode: false,
            columns: 80,
            home: None,
        };
        for n in 0..=WALK.len() {
            let f = render(&m.go(&WALK[..n]), &view);
            for line in f.history.iter().flatten().chain(f.open.iter()) {
                assert!(line.is_ascii(), "{line}");
            }
        }
        let f = render(&m.go(&["enter", "y"]), &view);
        assert!(
            f.open
                .iter()
                .any(|row| row.starts_with("|  [x] ~/vault (Obsidian vault)  <"))
        );
        m.probes
            .borrow_mut()
            .insert(at("/Users/you/café"), Probed::Folder(at("/Users/you/café")));
        *m.suggestions.borrow_mut() = Some(found(&["/Users/you/café"]));
        let f = render(&m.go(&["enter", "y"]), &view);
        assert!(f.open.iter().any(|row| row.contains("~/café")));
    }

    #[test]
    fn no_frame_holds_a_character_of_the_key() {
        let m = world();
        let mut s = m.to_key("down", &[]);
        for (at, c) in "PLUM".chars().enumerate() {
            s = press(&m, &s, Key::Char(c));
            let stars = format!("│  {}▏", "*".repeat(at + 1));
            assert!(whole(&s).contains(&stars));
        }
        for view in [View::HUMAN, plain_view()] {
            let f = render(&s, &view);
            let all: String = f
                .history
                .iter()
                .flatten()
                .chain(f.open.iter())
                .cloned()
                .collect();
            assert!(!all.contains("PLUM") && !all.contains("PLU") && !all.contains("LUM"));
            let cursor = f.cursor.expect("a cursor");
            assert!(!cursor.before.contains("PLUM"));
        }
        assert!(!format!("{s:?}").contains("PLUM"));
        let s = press(&m, &s, Key::Enter);
        let all = history(&s).join("\n");
        assert!(!all.contains('*') && !all.contains('4'));
        assert!(!format!("{s:?}").contains("PLUM"));
    }

    #[test]
    fn a_key_with_white_space_is_refused() {
        let m = world();
        for white in [' ', '\u{a0}', '\u{2003}'] {
            let s = m.to_key("down", &["a"]);
            let s = press(&m, &s, Key::Char(white));
            let s = press(&m, &s, Key::Enter);
            assert_eq!(
                s.err.as_ref().map(|r| r.0.as_str()),
                Some("The key contains a space. Use Backspace to correct it.")
            );
            assert_eq!(s.q, Q::Key);
        }
        let s = m.to_key("down", &["ab"]);
        assert_eq!(press(&m, &s, Key::Tab), s);
    }

    #[test]
    fn an_answer_for_a_dropped_request_never_clears_the_next_ones_wait() {
        let m = world();
        let folder = |name: &str| at(&format!("/Users/you/{name}"));
        let answer =
            |id: u64, name: &str| Input::Probed(id, folder(name), Probed::Folder(folder(name)));
        let labels =
            |s: &State| -> Vec<String> { s.rows.iter().map(|r| r.label.clone()).collect() };
        let enter = |s: State, text: &str| {
            let s = typing(&m, s, text);
            step(s, &m, Input::Key(Key::Enter)).0
        };
        let first = enter(m.to_add(&[]), "~/work");
        let id_a = first.seq;
        let dropped = step(first, &m, Input::Key(Key::Esc)).0;
        let second = enter(dropped, "~/Music");
        let id_b = second.seq;
        assert_ne!(id_a, id_b);
        let after_a = step(second.clone(), &m, answer(id_a, "work")).0;
        assert!(after_a.waiting.is_some(), "a's answer leaves b's wait");
        assert!(!labels(&after_a).iter().any(|l| l.contains("work")));
        let after_b = step(after_a, &m, answer(id_b, "Music")).0;
        assert!(after_b.waiting.is_none());
        assert!(labels(&after_b).iter().any(|l| l.contains("Music")));

        let again = enter(m.to_add(&[]), "~/work");
        let id_one = again.seq;
        let cleared = step(again, &m, Input::Key(Key::Esc)).0;
        let again = enter(cleared, "~/work");
        let id_two = again.seq;
        assert_ne!(id_one, id_two);
        let stale = step(again, &m, answer(id_one, "work")).0;
        assert!(
            stale.waiting.is_some(),
            "the old answer for the same path is ignored"
        );
        let taken = step(stale, &m, answer(id_two, "work")).0;
        assert!(labels(&taken).iter().any(|l| l.contains("work")));
    }

    #[test]
    fn enter_on_a_typed_path_and_on_an_api_account_wait_for_the_worker() {
        let m = world();
        let s = typing(&m, m.to_add(&[]), "~/work");
        m.probed.borrow_mut().clear();
        m.links_asked.set(0);
        let (waiting, _) = step(s.clone(), &m, Input::Key(Key::Enter));
        assert!(m.probed.borrow().is_empty());
        assert_eq!(m.links_asked.get(), 0, "the link is read on the worker");
        assert_eq!(
            waiting.job,
            Some(super::Job::Probe(1, at("/Users/you/work")))
        );
        assert_eq!(waiting.waiting, waiting.job);
        let (typed, _) = step(waiting.clone(), &m, Input::Key(Key::Char('x')));
        assert_eq!(
            (typed.text.as_str(), typed.rows.len()),
            ("~/work", s.rows.len())
        );
        assert!(step(waiting.clone(), &m, Input::Key(Key::CtrlC)).0.ended);
        let (cleared, _) = step(waiting.clone(), &m, Input::Key(Key::Esc));
        assert_eq!(
            (
                cleared.ended,
                cleared.text.as_str(),
                cleared.waiting.clone()
            ),
            (false, "", None)
        );
        let late = Input::Probed(
            1,
            at("/Users/you/work"),
            Probed::Folder(at("/Users/you/work")),
        );
        assert_eq!(
            step(cleared, &m, late).0.rows.len(),
            s.rows.len(),
            "a late answer is ignored"
        );
        let stale = Input::Probed(
            1,
            at("/Users/you/other"),
            Probed::Folder(at("/Users/you/other")),
        );
        assert_eq!(step(waiting, &m, stale).0.rows.len(), s.rows.len());

        let mut now = m.now(false);
        now.model.providers[0].command = Command::Setup;
        let open = go(&m, now, &["enter", "n", "y", "down"]);
        m.key_asked.set(0);
        let (waiting, _) = step(open, &m, Input::Key(Key::Enter));
        assert_eq!(m.key_asked.get(), 0);
        assert_eq!(waiting.q, Q::Way);
        assert_eq!(
            waiting.job,
            Some(super::Job::Key(1, "anthropic".to_owned()))
        );
        assert!(
            step(waiting.clone(), &m, Input::Key(Key::Esc)).0.ended,
            "Esc at a key's look cancels"
        );
        let came = step(
            waiting,
            &m,
            Input::Keyed(1, "anthropic".to_owned(), KeyEnd::Came),
        )
        .0;
        assert_eq!(
            (came.q, came.key_state),
            (Q::Key, Some(super::KeyState::Came))
        );
    }

    #[test]
    fn an_empty_line_goes_by_the_state_of_the_key() {
        let m = world();
        let key = |command: Command, end: KeyEnd, set: &dyn Fn(&mut super::Now)| {
            let mut now = m.now(false);
            now.model.providers[0].command = command;
            set(&mut now);
            let state_four = now.model.in_force == InForce::Api("anthropic");
            m.key_end.set(end);
            m.key_asked.set(0);
            let keys: &[&str] = if state_four {
                &["enter", "n", "y", "enter"]
            } else {
                &["enter", "n", "y", "down", "enter"]
            };
            let open = go(&m, now, keys);
            let footer = opened(&open).last().cloned().unwrap_or_default();
            let s = press(&m, &open, Key::Enter);
            (s, m.key_asked.get(), footer)
        };
        let keep_current = "└  enter continue · leave it empty to keep the current key command";
        let keep_key = "└  enter continue · leave it empty to keep the current key";
        let keep_settings = "└  enter continue · leave it empty to keep your key settings";
        let add_later = "└  enter continue · leave it empty to add it later";
        let uses = "Use claude-sonnet-5-5 with your Anthropic API key".to_owned();
        let (s, asked, footer) = key(Command::Own, KeyEnd::Nothing, &|_| {});
        assert_eq!(asked, 0);
        assert_eq!(footer, keep_current);
        assert_eq!(s.key, Some(KeyDone::Kept));
        assert!(history(&s).contains(&"│  Kept the current key command".to_owned()));
        assert_eq!(plan::hands(&s), Some(plan::Hands::Keep));
        assert!(plan::lines(&s).contains(&uses));
        let (s, asked, footer) = key(Command::Setup, KeyEnd::Came, &|_| {});
        assert_eq!(asked, 1);
        assert_eq!(footer, keep_key);
        assert!(history(&s).contains(&"│  Kept the current key".to_owned()));
        assert_eq!(plan::hands(&s), Some(plan::Hands::Keep));
        assert!(plan::lines(&s).contains(&uses));
        let (s, _, footer) = key(Command::Setup, KeyEnd::Unasked, &|_| {});
        assert_eq!(footer, keep_settings);
        assert!(history(&s).contains(&"│  Kept your key settings".to_owned()));
        assert_eq!(plan::hands(&s), Some(plan::Hands::Keep));
        assert!(plan::lines(&s).contains(&uses), "{:?}", plan::lines(&s));
        let (s, _, footer) = key(Command::Setup, KeyEnd::Nothing, &|_| {});
        assert_eq!(footer, add_later);
        assert_eq!(s.key, Some(KeyDone::Later));
        assert_eq!(
            plan::hands(&s),
            Some(plan::Hands::Later {
                takes_out_command: true
            })
        );
        assert!(
            plan::lines(&s)
                .contains(&"Send nothing to Anthropic until you add your API key".to_owned())
        );
        let (s, asked, footer) = key(Command::Empty, KeyEnd::Nothing, &|now| {
            now.model.enabled = true;
            now.model.provider = Some("anthropic".to_owned());
            now.model.in_force = InForce::Api("anthropic");
        });
        assert_eq!(asked, 0);
        assert_eq!(footer, keep_settings);
        assert!(history(&s).contains(&"│  Kept your key settings".to_owned()));
        assert_eq!(plan::hands(&s), Some(plan::Hands::Keep));
        assert!(plan::lines(&s).contains(&uses), "{:?}", plan::lines(&s));
        let between: Vec<String> = whole(&s)
            .into_iter()
            .take_while(|row| !row.starts_with("◇  Setup will"))
            .collect();
        assert!(
            !between
                .iter()
                .any(|row| row.contains("add it later") || row.contains("without the key")),
            "{between:?}"
        );
        let (s, asked, footer) = key(Command::Empty, KeyEnd::Came, &|_| {});
        assert_eq!(asked, 0);
        assert_eq!(footer, add_later);
        assert_eq!(s.key, Some(KeyDone::Later));
        assert_eq!(
            plan::hands(&s),
            Some(plan::Hands::Later {
                takes_out_command: false
            })
        );
        assert!(
            plan::lines(&s)
                .contains(&"Send nothing to Anthropic until you add your API key".to_owned())
        );

        let both = |provider: &str, setup: &dyn Fn(&mut super::Now)| {
            let mut now = m.now(false);
            setup(&mut now);
            let down = if provider == "openai" { "up" } else { "down" };
            let open = go(&m, now.clone(), &["enter", "n", "y", down, "enter"]);
            let footer = opened(&open).last().cloned().unwrap_or_default();
            let done = press(&m, &open, Key::Enter);
            let after: Vec<String> = whole(&done)
                .into_iter()
                .take_while(|row| !row.starts_with("◇  Setup will"))
                .collect();
            (
                footer,
                history(&done),
                after,
                plan::lines(&done),
                plan::hands(&done),
            )
        };
        let own_for_anthropic = |n: &mut super::Now| n.model.providers[0].command = Command::Own;
        let (footer, done, after, lines, hands) = both("anthropic", &own_for_anthropic);
        assert!(
            !after
                .iter()
                .any(|row| row.contains("To add it later") || row.contains("without the key")),
            "{after:?}"
        );
        assert_eq!(
            footer,
            "└  enter continue · leave it empty to keep the current key command"
        );
        assert!(done.contains(&"│  Kept the current key command".to_owned()));
        assert!(lines.contains(&"Send text from your finished Claude Code, Codex and Antigravity sessions to Anthropic for AI notes".to_owned()));
        assert_eq!(hands, Some(plan::Hands::Keep));
        let (footer, done, after, lines, hands) = both("openai", &own_for_anthropic);
        assert_eq!(footer, "└  enter continue · leave it empty to add it later");
        assert!(done.contains(&"│  No key entered".to_owned()));
        assert!(
            after.contains(
                &"●  bilbo can't send anything to OpenAI without the key. To add it later, run"
                    .to_owned()
            )
        );
        assert!(lines.contains(&"Send nothing to OpenAI until you add your API key".to_owned()));
        assert_eq!(
            hands,
            Some(plan::Hands::Later {
                takes_out_command: false
            })
        );
        m.key_end.set(KeyEnd::Came);
        let setup_own = |n: &mut super::Now| n.model.providers[0].command = Command::Setup;
        let (footer, done, after, lines, hands) = both("anthropic", &setup_own);
        assert!(
            !after
                .iter()
                .any(|row| row.contains("To add it later") || row.contains("without the key")),
            "{after:?}"
        );
        assert_eq!(
            footer,
            "└  enter continue · leave it empty to keep the current key"
        );
        assert!(done.contains(&"│  Kept the current key".to_owned()));
        assert!(lines.contains(&"Use claude-sonnet-5-5 with your Anthropic API key".to_owned()));
        assert_eq!(hands, Some(plan::Hands::Keep));
        m.key_end.set(KeyEnd::Unasked);
        let (footer, done, after, lines, hands) = both("anthropic", &setup_own);
        assert!(
            !after
                .iter()
                .any(|row| row.contains("To add it later") || row.contains("without the key")),
            "{after:?}"
        );
        assert_eq!(
            footer,
            "└  enter continue · leave it empty to keep your key settings"
        );
        assert!(done.contains(&"│  Kept your key settings".to_owned()));
        assert!(lines.contains(&uses), "{lines:?}");
        assert_eq!(hands, Some(plan::Hands::Keep));
        m.key_end.set(KeyEnd::Nothing);
        let (footer, done, after, lines, hands) = both("anthropic", &setup_own);
        assert_eq!(footer, "└  enter continue · leave it empty to add it later");
        assert!(done.contains(&"│  No key entered".to_owned()));
        assert!(after.contains(&"│  bilbo setup --ask".to_owned()));
        assert!(lines.contains(&"Send nothing to Anthropic until you add your API key".to_owned()));
        assert_eq!(
            hands,
            Some(plan::Hands::Later {
                takes_out_command: true
            })
        );
    }

    #[test]
    fn the_boxs_lines_follow_what_is_set() {
        let m = world();
        let line = |set: &dyn Fn(&mut super::Now), keys: &[&str]| {
            let mut now = m.now(false);
            set(&mut now);
            lines_of(&m, now, keys)
        };
        let one = line(
            &|n| {
                n.refresh = 1;
                n.derive = 1;
            },
            &["enter", "n", "y", "enter"],
        );
        assert!(
            one.contains(
                &"Check every minute for new sessions and changes in your notes folders".to_owned()
            ) || one.contains(&"Check for new sessions every minute".to_owned())
        );
        assert!(one.contains(&"Check every minute for finished Claude Code, Codex and Antigravity sessions that still need notes".to_owned()));
        let long = line(&|n| n.refresh = 90, &["enter", "n", "n"]);
        assert!(long.contains(&"Check for new sessions every 90 minutes".to_owned()));
        let none = line(&|n| n.notes = None, &["enter", "n", "n"]);
        assert!(none.iter().all(|l| !l.starts_with("Save the notes")));
        let program = line(
            &|n| n.scheduler = Scheduler::NoProgram("launchctl".to_owned()),
            &["enter", "n", "y", "enter"],
        );
        assert_eq!(
            program.last().map(String::as_str),
            Some("Skip scheduling background checks because bilbo couldn't find launchctl")
        );
        assert!(program.iter().all(|l| !l.starts_with("Check every 30")));
        let system = line(&|n| n.scheduler = Scheduler::NoSystem, &["enter", "n", "n"]);
        assert_eq!(
            system.last().map(String::as_str),
            Some("Skip scheduling background checks because bilbo can't schedule them here")
        );

        let place = |place: super::Place| {
            let mut now = m.now(false);
            now.model.providers[0].place = place;
            let s = go(&m, now, &["enter", "n", "y", "down", "enter"]);
            let rows: Vec<String> = whole(&s)
                .into_iter()
                .take_while(|r| !r.starts_with("◈  What"))
                .collect();
            rows[rows.len() - 4..].to_vec()
        };
        assert_eq!(
            place(super::Place::Keychain)[2],
            "│  When you finish setup, bilbo saves the key in your macOS keychain."
                .to_owned()
                .replace("│  ", "●  ")
        );
        assert!(
            place(super::Place::Keyring)
                .iter()
                .any(|r| r.contains("saves the key in your login keyring."))
        );
        let file = |lacks: &'static str| {
            place(super::Place::File {
                path: at("/Users/you/.local/state/bilbo/keys/anthropic"),
                lacks,
            })
        };
        assert!(
            file("keychain")
                .iter()
                .any(|r| r.contains("bilbo can't use a keychain here. When you finish setup,"))
        );
        assert!(
            file("keyring")
                .iter()
                .any(|r| r.contains("bilbo can't use a keyring here. When you finish setup,"))
        );
        assert!(
            file("keyring")
                .iter()
                .any(|r| r == "│  ~/.local/state/bilbo/keys/anthropic")
        );
        let mut now = m.now(false);
        now.model.providers[0].place = super::Place::File {
            path: at("/Users/you/.local/state/bilbo/keys/anthropic"),
            lacks: "keychain",
        };
        let keyed = lines_of(&m, now, &["enter", "n", "y", "down", "enter", "k", "enter"]);
        assert!(keyed.contains(&"Save your Anthropic API key in ~/.local/state/bilbo/keys/anthropic, readable only by you".to_owned()));

        {
            let mut now = m.now(false);
            now.model.providers[0].place = super::Place::File {
                path: at("/Users/you/.local/state/bilbo/keys/anthropic"),
                lacks: "keychain",
            };
            now.model.providers[1].place = super::Place::File {
                path: at("/Users/you/.local/state/bilbo/keys/openai"),
                lacks: "keyring",
            };
            now.model.providers[0].command = Command::Setup;
            now.model.providers[1].command = Command::Setup;
            now.model.providers.reverse();
            m.key_ends
                .borrow_mut()
                .insert("anthropic".to_owned(), KeyEnd::Came);
            m.key_ends
                .borrow_mut()
                .insert("openai".to_owned(), KeyEnd::Nothing);
            let claude = go(&m, now.clone(), &["enter", "n", "y", "down", "enter"]);
            let rows = whole(&claude).join("\n");
            assert!(rows.contains("bilbo can't use a keychain here."), "{rows}");
            assert!(
                rows.contains("│  ~/.local/state/bilbo/keys/anthropic"),
                "{rows}"
            );
            assert!(!rows.contains("keys/openai"), "{rows}");
            assert!(rows.contains("leave it empty to keep the current key"));
            let openai = go(&m, now, &["enter", "n", "y", "up", "enter"]);
            let rows = whole(&openai).join("\n");
            assert!(rows.contains("bilbo can't use a keyring here."), "{rows}");
            assert!(
                rows.contains("│  ~/.local/state/bilbo/keys/openai"),
                "{rows}"
            );
            assert!(!rows.contains("keys/anthropic"), "{rows}");
            assert!(rows.contains("leave it empty to add it later"));
            m.key_ends.borrow_mut().clear();
        }
    }

    #[test]
    fn a_word_longer_than_its_room_is_cut_inside_its_frame() {
        let m = world();
        let long = format!("/Users/you/{}", "x".repeat(120));
        m.probes
            .borrow_mut()
            .insert(at(&long), Probed::Folder(at(&long)));
        *m.suggestions.borrow_mut() = Some(found(&[&long]));
        for view in [
            plain_view(),
            View {
                terminal: true,
                human: true,
                paint: false,
                unicode: false,
                columns: 80,
                home: None,
            },
        ] {
            let ellipsis = if view.unicode { "…" } else { "..." };
            let mut s = m.go(&["enter", "y"]);
            let f = render(&s, &view);
            let row = f
                .open
                .iter()
                .find(|r| r.contains("xxx"))
                .cloned()
                .unwrap_or_default();
            assert!(row.chars().count() <= 80 && row.contains(ellipsis), "{row}");
            s = m.go(&["enter", "y", "enter", "n"]);
            let f = render(&s, &view);
            for line in f.history.iter().flatten().chain(f.open.iter()) {
                assert!(line.chars().count() <= 80, "{line}");
            }
            let boxed = f.open.iter().filter(|r| r.contains("xxx")).count();
            assert!(boxed >= 1);
            for line in f
                .open
                .iter()
                .filter(|r| r.starts_with("│  Search your notes") || r.contains("xxx"))
            {
                assert!(line.ends_with('│') || line.contains(ellipsis), "{line}");
            }
            let mut s = m.to_add(&["~/"]);
            s.listings.insert(
                at("/Users/you"),
                Listing::under(&at("/Users/you"), &[&"y".repeat(120)], false),
            );
            let f = render(&typing(&m, m.to_add(&[]), "~/"), &view);
            assert!(f.open.iter().all(|r| r.chars().count() <= 80));
            let f = render(&s, &view);
            assert!(f.open.iter().all(|r| r.chars().count() <= 80));
        }

        for view in [
            plain_view(),
            View {
                terminal: true,
                human: true,
                paint: false,
                unicode: false,
                columns: 80,
                home: None,
            },
        ] {
            let mut s = m.to_add(&[]);
            s.listings.insert(
                at("/Users/you"),
                Listing::under(
                    &at("/Users/you"),
                    &[&format!("x{}", "y".repeat(119))],
                    false,
                ),
            );
            let s = typing(&m, s, "~/x");
            let f = render(&s, &view);
            assert!(
                f.open.iter().all(|r| r.chars().count() <= 80),
                "{:?}",
                f.open
            );
            let marks = typing(&m, m.to_add(&[]), &format!("~/{}", "\u{202e}".repeat(20)));
            let f = render(&marks, &view);
            assert!(
                f.open.iter().all(|r| r.chars().count() <= 80),
                "{:?}",
                f.open
            );
            assert!(
                f.open.iter().all(|r| !r.contains('\u{202e}')),
                "{:?}",
                f.open
            );
            let alias = {
                let m = world();
                let mut s = m.to_list(&["down", "down"]);
                s.listings.insert(
                    at("/Users/you"),
                    Listing {
                        names: vec![super::folders::Entry {
                            name: "shortcut".to_owned(),
                            canonical: at("/Users/you/vault"),
                        }],
                        stopped: false,
                    },
                );
                typing(&m, s, "~/sh")
            };
            assert!(folders::state_hits(&alias).is_empty());
        }
    }

    use super::{Linked, Looks};
    use std::path::Path;

    struct Fs;
    impl Looks for Fs {
        fn kept_out(&self, _: &Path) -> Option<String> {
            None
        }
        fn link(&self, path: &Path) -> Linked {
            (crate::setup::lister::real().link)(path)
        }
        fn probe(&self, path: &Path) -> Probed {
            crate::setup::lister::probe(path)
        }
        fn canonical(&self, path: &Path) -> PathBuf {
            crate::setup::notes::canonical_of(path)
        }
        fn found(&self) -> Vec<Suggested> {
            Vec::new()
        }
    }

    #[test]
    fn the_follow_list_is_said_from_the_inputs() {
        let m = world();
        let plain = go(&m, m.now(false), &["enter", "n", "n"]);
        assert_eq!(
            plan::sessions(&plain).names,
            ["Claude Code", "Codex", "Antigravity"]
        );
        let off = go(
            &m,
            m.now(false),
            &[" ", "down", " ", "down", " ", "enter", "n"],
        );
        assert!(!plan::sessions(&off).any());
        *m.suggestions.borrow_mut() = Some(Vec::new());
        let declared = |tables: Vec<Table>, ask: bool| {
            let mut now = m.now(ask);
            now.declares = true;
            now.tables = tables;
            now.tools
                .iter_mut()
                .for_each(|tool| tool.switch = Decided::Set);
            now
        };
        let md = "markdown";
        let md_at = |path: &str| table(path, Some(md));
        let paths = |s: &State| -> Vec<(PathBuf, Option<String>)> {
            plan::follows(s)
                .list
                .into_iter()
                .map(|t| (t.path, t.kind))
                .collect()
        };
        let work = || (at("/Users/you/work"), Some(md.to_owned()));
        let notes = || {
            (
                at("/Users/you/.local/share/bilbo/notes"),
                Some(md.to_owned()),
            )
        };
        let claude = || {
            (
                at("/Users/you/.claude/projects"),
                Some("session".to_owned()),
            )
        };
        let loose = || (at("/Users/you/loose"), None);

        let mut now = m.now(false);
        now.tools[2].found = false;
        let s = go(&m, now.clone(), &["enter", "n", "n"]);
        assert_eq!(
            paths(&s),
            [
                claude(),
                (at("/Users/you/.codex/sessions"), Some("session".to_owned())),
                notes()
            ]
        );
        let s = go(&m, now, &[" ", "enter", "n", "n"]);
        assert_eq!(
            paths(&s),
            [
                (at("/Users/you/.codex/sessions"), Some("session".to_owned())),
                notes()
            ]
        );
        let none = go(
            &m,
            m.now(false),
            &[" ", "down", " ", "down", " ", "enter", "n"],
        );
        assert!(!plan::sessions(&none).any());

        let box_unwritten = declared(vec![md_at("/Users/you/work")], true);
        let s = go(&m, box_unwritten, &["enter", "enter", "enter"]);
        assert!(
            !paths(&s).contains(&claude()),
            "an unwritten box changes nothing"
        );

        let kept = declared(
            vec![
                table("/Users/you/elsewhere", Some("session")),
                table("/Users/you/one.jsonl", Some("session")),
                table("/Users/you/loose", None),
            ],
            false,
        );
        let s = go(&m, kept.clone(), &[]);
        assert_eq!(paths(&s).len(), 4);
        let sessions = plan::sessions(&s);
        assert!(sessions.names.is_empty() && sessions.more && sessions.maybe);

        let mut asking = kept;
        asking.ask = true;
        let s = go(&m, asking, &["enter", "n"]);
        assert!(
            paths(&s).contains(&loose()),
            "a table of no kind stays through a No"
        );
        assert!(paths(&s).contains(&(at("/Users/you/one.jsonl"), Some("session".to_owned()))));

        let mut link = declared(
            vec![md_at("/Users/you/work"), md_at("/Users/you/work")],
            true,
        );
        let rows = go(&m, link.clone(), &["enter", "y"]);
        assert_eq!(rows.rows.len(), 1);
        let s = go(&m, link.clone(), &["enter", "y", " ", "enter"]);
        assert!(!paths(&s).iter().any(|(p, _)| *p == at("/Users/you/work")));
        link.tables.push(table("/Users/you/work", None));
        let s = go(&m, link.clone(), &["enter", "y", " ", "enter"]);
        assert_eq!(
            paths(&s)
                .iter()
                .filter(|p| **p == (at("/Users/you/work"), None))
                .count(),
            1
        );
        assert!(paths(&s).iter().all(|p| *p != work()));

        let mut fixed = declared(
            vec![
                Table {
                    path: at("/Users/you/Documents/g"),
                    kind: Some(md.to_owned()),
                    folder: true,
                    guarded: true,
                },
                Table {
                    path: at("/Users/you/file.md"),
                    kind: Some(md.to_owned()),
                    folder: false,
                    guarded: false,
                },
            ],
            true,
        );
        m.strict.set(true);
        let rows = go(&m, fixed.clone(), &["enter", "y"]);
        assert!(rows.rows.is_empty());
        m.strict.set(false);
        fixed.declares = true;
        let s = go(&m, fixed, &["enter", "n"]);
        assert_eq!(paths(&s).len(), 3);
        let _ = (work(), loose());

        let mut gone = m.now(false);
        gone.declares = true;
        gone.tools.iter_mut().for_each(|t| t.switch = Decided::Set);
        gone.tools[1].found = false;
        gone.tools[1].enabled = false;
        gone.tables = vec![table("/Users/you/.codex/sessions", Some("session"))];
        let s = go(&m, gone, &[]);
        let sessions = plan::sessions(&s);
        assert_eq!(sessions.names, ["Codex"]);
        assert!(!sessions.more);
        let mut alias = m.now(true);
        alias.declares = true;
        alias.tools.iter_mut().for_each(|t| t.switch = Decided::Set);
        alias.tables = vec![
            md_at("/Users/you/work"),
            md_at("/Users/you/work"),
            table("/Users/you/work", None),
        ];
        *m.suggestions.borrow_mut() = Some(Vec::new());
        let s = go(&m, alias.clone(), &["enter", "y"]);
        assert_eq!(s.rows.len(), 1);
        let checked = go(&m, alias.clone(), &["enter", "y", "enter"]);
        let boxed = plan::lines(&checked);
        assert_eq!(
            boxed
                .iter()
                .filter(|l| l.contains("Search your notes in ~/work, and never change them"))
                .count(),
            1
        );
        let unchecked = go(&m, alias, &["enter", "y", " ", "enter"]);
        assert!(unchecked.chosen.is_empty() && unchecked.dropped == [at("/Users/you/work")]);
        assert!(
            !plan::lines(&unchecked)
                .iter()
                .any(|l| l.starts_with("Search your notes"))
        );
        assert!(
            plan::follows(&unchecked)
                .list
                .iter()
                .any(|t| t.kind.is_none())
        );

        let decl = |tables: Vec<Table>| {
            let mut now = m.now(false);
            now.declares = true;
            now.tools.iter_mut().for_each(|t| t.switch = Decided::Set);
            now.tables = tables;
            now
        };
        let session_codex = || (at("/Users/you/.codex/sessions"), Some("session".to_owned()));
        let mut absent = decl(vec![table("/Users/you/.codex/sessions", Some("session"))]);
        absent.tools[1].found = false;
        let s = go(&m, absent, &[]);
        assert_eq!(
            paths(&s),
            [
                session_codex(),
                (
                    at("/Users/you/.local/share/bilbo/notes"),
                    Some("markdown".to_owned())
                )
            ]
        );
        assert_eq!(
            plan::lines(&s)[..2],
            [
                "Add bilbo to Claude Code and Antigravity".to_owned(),
                "Keep a copy of your Codex sessions on this machine".to_owned(),
            ]
        );
        let single = go(
            &m,
            decl(vec![Table {
                path: at("/Users/you/one.jsonl"),
                kind: Some("session".to_owned()),
                folder: false,
                guarded: false,
            }]),
            &[],
        );
        assert_eq!(
            paths(&single),
            [
                (at("/Users/you/one.jsonl"), Some("session".to_owned())),
                (
                    at("/Users/you/.local/share/bilbo/notes"),
                    Some("markdown".to_owned())
                )
            ]
        );
        let boxed = plan::lines(&single);
        assert_eq!(
            boxed[2],
            "Keep a copy of sessions from other places your settings name"
        );
        assert!(!boxed.iter().any(|l| l.starts_with("Search your notes")));
        let kindless = go(&m, decl(vec![table("/Users/you/loose", None)]), &[]);
        let boxed = plan::lines(&kindless);
        assert_eq!(
            boxed[2],
            "Keep a copy of any sessions found in other places your settings name"
        );
        assert!(!boxed.contains(&"Collect no new sessions".to_owned()));
        let twice = go(
            &m,
            decl(vec![md_at("/Users/you/work"), md_at("/Users/you/work")]),
            &[],
        );
        let boxed = plan::lines(&twice);
        assert_eq!(
            boxed
                .iter()
                .filter(|l| l.starts_with("Search your notes in ~/work, and never"))
                .count(),
            1
        );
        assert_eq!(
            paths(&twice)
                .iter()
                .filter(|p| p.1.as_deref() == Some("markdown"))
                .count(),
            3
        );

        {
            struct Claimed(PathBuf);
            impl Drop for Claimed {
                fn drop(&mut self) {
                    let _ = fs::remove_dir_all(&self.0);
                }
            }
            let base = std::env::temp_dir().canonicalize().expect("a temp folder");
            let mut attempt = 0;
            let claimed = loop {
                let root = base.join(format!("alias-{}-{attempt}", std::process::id()));
                match fs::create_dir(&root) {
                    Ok(()) => break Claimed(root),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                        attempt += 1;
                    }
                    Err(error) => panic!("a fresh folder: {error}"),
                }
            };
            let root = claimed.0.clone();
            fs::create_dir_all(root.join("real")).expect("a folder");
            std::os::unix::fs::symlink(root.join("real"), root.join("alias")).expect("a link");
            let canonical = crate::setup::canonical_or_given(root.join("alias"));
            assert_eq!(
                canonical,
                crate::setup::canonical_or_given(root.join("real"))
            );
            assert_ne!(canonical, root.join("alias"));
            let mut linked = m.now(true);
            linked.declares = true;
            linked
                .tools
                .iter_mut()
                .for_each(|t| t.switch = Decided::Set);
            let follow = |spelling: PathBuf, kind: Option<&str>| bilbo_entries::follows::Follow {
                path: spelling,
                kind: kind.map(str::to_owned),
            };
            linked.tables = folders::tables(
                &Fs,
                &[
                    follow(root.join("real"), Some("markdown")),
                    follow(root.join("alias"), Some("markdown")),
                    follow(root.join("alias"), None),
                ],
            );
            assert!(linked.tables.iter().all(|table| table.path == canonical));
            let shown = folders::shown(&linked.home, &canonical);
            let checked = go(&m, linked.clone(), &["enter", "y", "enter"]);
            assert_eq!(checked.rows.len(), 1);
            let boxed = plan::lines(&checked);
            assert_eq!(
                boxed
                    .iter()
                    .filter(|l| l.starts_with("Search your notes in"))
                    .count(),
                1
            );
            assert!(boxed.contains(&format!(
                "Search your notes in {shown}, and never change them"
            )));
            let kept = plan::follows(&checked).list;
            assert_eq!(kept.iter().filter(|t| t.path == canonical).count(), 3);
            let unchecked = go(&m, linked, &["enter", "y", " ", "enter"]);
            let left: Vec<_> = plan::follows(&unchecked)
                .list
                .into_iter()
                .filter(|t| t.path == canonical)
                .collect();
            assert_eq!(left.len(), 1);
            assert_eq!(left[0].kind, None);
        }

        {
            let mut fresh = m.now(false);
            fresh.tools[1].found = false;
            let s = go(&m, fresh, &["enter", "n", "n"]);
            assert_eq!(
                paths(&s),
                [
                    (
                        at("/Users/you/.claude/projects"),
                        Some("session".to_owned())
                    ),
                    (
                        at("/Users/you/.gemini/antigravity-cli/brain"),
                        Some("session".to_owned())
                    ),
                    (
                        at("/Users/you/.local/share/bilbo/notes"),
                        Some("markdown".to_owned())
                    )
                ]
            );
            assert_eq!(
                plan::lines(&s),
                [
                    "Add bilbo to Claude Code and Antigravity",
                    "Keep a copy of your Claude Code and Antigravity sessions on this machine",
                    "Save the notes your agents write in ~/.local/share/bilbo/notes",
                    "Send nothing to a model",
                    "Check for new sessions every 10 minutes",
                ]
            );
        }
    }

    #[test]
    fn the_login_is_a_row_only_when_its_program_is_found() {
        let m = world();
        let mut now = m.now(false);
        now.model.login_found = false;
        let s = go(&m, now, &["enter", "n", "y"]);
        assert_eq!(s.accounts().len(), 2);
        assert!(
            whole(&s)
                .iter()
                .all(|row| !row.contains("Claude Code login"))
        );
        assert_eq!(
            go(&m, m.now(false), &["enter", "n", "y"]).accounts().len(),
            3
        );

        let mut found = m.now(false);
        found.model.in_force = InForce::Login("anthropic");
        let s = go(&m, found, &["enter", "n", "y"]);
        assert_eq!(s.accounts().len(), 3);
        assert_eq!(
            s.accounts()[0].text,
            "Your Claude Code login (uses your Claude plan)"
        );
        assert_eq!(s.way, 0);
        let mut absent = m.now(false);
        absent.model.login_found = false;
        absent.model.in_force = InForce::Api("openai");
        let s = go(&m, absent, &["enter", "n", "y"]);
        assert_eq!(s.accounts().len(), 2);
        assert_eq!(s.way, 1);
    }

    #[test]
    fn a_sessions_folder_followed_as_something_else_refuses_the_tools_answer() {
        let m = world();
        let mut now = m.now(false);
        now.declares = true;
        now.tables = vec![
            table("/Users/you/.claude/projects", Some("markdown")),
            table("/Users/you/.codex/sessions", None),
        ];
        let s = go(&m, now.clone(), &["enter"]);
        assert_eq!(s.q, Q::Tools);
        assert_eq!(s.cur, 0);
        let e = s.tool_err.clone().expect("a refusal");
        assert_eq!(
            e.1.0,
            "Uncheck Claude Code, or change that folder in your settings."
        );
        assert_eq!(
            e.1.1,
            "bilbo already uses Claude Code's sessions folder for Markdown files."
        );
        let rows = whole(&s);
        assert!(rows[0].starts_with("▲  "));
        let s = go(&m, now.clone(), &["down", " ", "up", " ", "enter"]);
        assert_ne!(s.q, Q::Tools);
        let s = go(&m, now.clone(), &[" ", "enter"]);
        assert_eq!(
            s.tool_err.as_ref().map(|e| e.1.1.clone()),
            Some("bilbo already uses Codex's sessions folder for other files.".to_owned())
        );
        assert_ne!(
            go(&m, now.clone(), &[" ", "down", " ", "enter"]).q,
            Q::Tools
        );
        let mut ask = now;
        ask.ask = true;
        let s = go(&m, ask, &["enter"]);
        assert_eq!(s.q, Q::Notes);
    }

    #[test]
    fn an_account_in_force_that_is_no_row_gets_one() {
        let m = world();
        let mut now = m.now(false);
        now.model.in_force = InForce::Login("openai");
        let s = go(&m, now.clone(), &["enter", "n", "y"]);
        assert_eq!(s.accounts().len(), 4);
        assert_eq!(s.way, 0);
        let rows = whole(&s);
        assert!(rows.contains(&"│  ◉ Your Codex login (your current setting)  ‹".to_owned()));
        let s = go(&m, now, &["enter", "n", "y", "enter"]);
        assert_eq!(s.q, Q::Apply);
        assert!(plan::lines(&s).contains(&"Use gpt-6.1-sol with your Codex login".to_owned()));
        let mut login = m.now(false);
        login.model.login_found = false;
        login.model.in_force = InForce::Login("anthropic");
        let s = go(&m, login, &["enter", "n", "y"]);
        assert_eq!(s.accounts().len(), 3);
        assert_eq!(
            s.accounts()[0].text,
            "Your Claude Code login (your current setting)"
        );
        assert_eq!(s.way, 0);
        let mut none = m.now(false);
        none.model.provider = None;
        let s = go(&m, none, &["enter", "n", "y"]);
        assert_eq!(s.accounts().len(), 3);
        assert_eq!(s.way, 0);
        let mut found = m.now(false);
        found.model.in_force = InForce::Login("anthropic");
        let s = go(&m, found, &["enter", "n", "y"]);
        assert_eq!(s.accounts().len(), 3);
        assert_eq!(
            s.accounts()[0].text,
            "Your Claude Code login (uses your Claude plan)"
        );
        assert_eq!(s.way, 0);
    }

    #[test]
    fn the_models_case_is_one_of_five() {
        let m = world();
        let sends = |set: &dyn Fn(&mut super::Now), keys: &[&str]| {
            let mut now = m.now(false);
            set(&mut now);
            lines_of(&m, now, keys)
        };
        let nothing = "Send nothing to a model".to_owned();
        assert!(sends(&|_| {}, &["enter", "n", "n"]).contains(&nothing));
        assert!(sends(&|n| n.model.enabled = false, &["enter", "n", "n"]).contains(&nothing));
        let later = sends(&|_| {}, &["enter", "n", "y", "down", "enter", "enter"]);
        assert!(later.contains(&"Send nothing to Anthropic until you add your API key".to_owned()));
        let none = |set: &dyn Fn(&mut super::Now)| {
            sends(
                &|n| {
                    n.model.undecided = false;
                    set(n);
                },
                &[],
            )
        };
        assert!(none(&|n| n.model.enabled = true).contains(&nothing));
        assert!(
            none(&|n| {
                n.model.enabled = true;
                n.model.provider = Some("anthropic".to_owned());
            })
            .contains(&nothing)
        );
        let config = none(&|n| {
            n.model.enabled = true;
            n.model.provider = Some("anthropic".to_owned());
            n.model.all = vec!["session".to_owned()];
            n.model.in_force = InForce::Api("anthropic");
        });
        assert!(config.contains(&"Send text from your finished Claude Code, Codex and Antigravity sessions to Anthropic for AI notes".to_owned()));
        assert!(config.contains(&"Use claude-sonnet-5-5 with your Anthropic API key".to_owned()));
        assert!(!config.contains(&nothing));
        assert!(
            sends(&|_| {}, &["enter", "n", "y", "enter"])
                .iter()
                .any(|l| l.starts_with("Use claude-sonnet-5-5"))
        );

        let person = sends(
            &|n| {
                n.model.undecided = false;
                n.model.enabled = true;
                n.model.provider = Some("anthropic".to_owned());
                n.model.all = vec!["session".to_owned()];
                n.model.in_force = InForce::Api("anthropic");
                n.model.providers[0].command = Command::Own;
            },
            &[],
        );
        assert!(person.contains(&"Send text from your finished Claude Code, Codex and Antigravity sessions to Anthropic for AI notes".to_owned()));
        assert!(person.contains(&"Use claude-sonnet-5-5 with your Anthropic API key".to_owned()));
        assert!(!person.contains(&nothing));

        let send =
            "Send text from your finished Claude Code, Codex and Antigravity sessions to Anthropic for AI notes"
                .to_owned();
        let usage = "Use claude-sonnet-5-5 with your Anthropic API key".to_owned();
        let nothing_line = vec![nothing.clone()];
        assert_eq!(
            model_part(&sends(&|_| {}, &["enter", "n", "n"])),
            nothing_line
        );
        assert_eq!(
            model_part(&later),
            vec!["Send nothing to Anthropic until you add your API key".to_owned()]
        );
        assert_eq!(model_part(&none(&|n| n.model.enabled = true)), nothing_line);
        assert_eq!(
            model_part(&none(&|n| {
                n.model.enabled = true;
                n.model.provider = Some("anthropic".to_owned());
            })),
            nothing_line
        );
        assert_eq!(model_part(&config), vec![send.clone(), usage.clone()]);
        assert_eq!(model_part(&person), vec![send, usage]);
    }

    #[test]
    fn the_send_lines_by_the_three_lists() {
        let m = world();
        let lines = |all: &[&str], names: &[&str], not_in: &[&str], ask: bool| {
            let mut now = m.now(false);
            now.model.undecided = false;
            now.model.enabled = true;
            now.model.provider = Some("anthropic".to_owned());
            now.model.in_force = InForce::Api("anthropic");
            now.model.all = all.iter().map(|s| (*s).to_owned()).collect();
            now.model.names = names.iter().map(|s| (*s).to_owned()).collect();
            now.model.not_in = not_in.iter().map(|s| (*s).to_owned()).collect();
            let keys: &[&str] = if ask {
                &["enter", "n", "y", "down", "enter", "enter"]
            } else {
                &[]
            };
            lines_of(&m, now, keys)
        };
        let a = lines(&["markdown"], &[], &[], false);
        assert!(
            a.contains(&"Your settings also allow Markdown text to go to Anthropic".to_owned())
        );
        assert!(a.iter().any(|l| l.starts_with("Use ")));
        let b = lines(&["session"], &["x", "y"], &[], false);
        assert!(
            b.contains(&"Also send Anthropic text selected in your settings (x and y)".to_owned())
        );
        let c = lines(&[], &["x", "y", "z"], &["w"], false);
        assert!(c.contains(
            &"Send Anthropic text selected in your settings for AI notes (3 names)".to_owned()
        ));
        assert!(c.contains(&"Leave out anything you excluded in your settings".to_owned()));
        assert!(c.last().is_some_and(
            |l| l == "Check every 30 minutes for selected text that still needs AI notes"
        ));
        let d = lines(&["session"], &[], &[], false);
        assert!(!d.iter().any(|l| l.contains("selected in your settings")));
        let _ = Probed::Nothing;

        let part = |lines: Vec<String>| -> Vec<String> {
            let at = lines
                .iter()
                .position(|l| l.starts_with("Save the notes"))
                .unwrap_or(0);
            lines[at + 1..]
                .iter()
                .take_while(|l| !l.starts_with("Check"))
                .cloned()
                .collect()
        };
        let send = "Send text from your finished Claude Code, Codex and Antigravity sessions to Anthropic for AI notes";
        let usage = "Use claude-sonnet-5-5 with your Anthropic API key";
        let strings =
            |items: &[&str]| -> Vec<String> { items.iter().map(|s| (*s).to_owned()).collect() };
        assert_eq!(
            part(lines(&["session"], &[], &[], false)),
            strings(&[send, usage])
        );
        assert_eq!(
            part(lines(&["session"], &["a"], &[], false)),
            strings(&[
                send,
                "Also send Anthropic text selected in your settings (a)",
                usage
            ])
        );
        assert_eq!(
            part(lines(&[], &["a"], &[], false)),
            strings(&[
                "Send Anthropic text selected in your settings for AI notes (a)",
                usage
            ])
        );
        assert_eq!(
            part(lines(&["session", "markdown"], &[], &["n"], false)),
            strings(&[
                send,
                "Your settings also allow Markdown text to go to Anthropic",
                "Leave out anything you excluded in your settings",
                usage
            ])
        );
        assert_eq!(
            part(lines(
                &["markdown", "session"],
                &["a", "b", "c"],
                &["n"],
                false
            )),
            strings(&[
                send,
                "Also send Anthropic text selected in your settings (3 names)",
                "Your settings also allow Markdown text to go to Anthropic",
                "Leave out anything you excluded in your settings",
                usage
            ])
        );
        assert_eq!(
            part(lines(&["markdown"], &[], &[], false)),
            strings(&[
                "Your settings also allow Markdown text to go to Anthropic",
                usage
            ])
        );
        let mut elsewhere = m.now(false);
        elsewhere.declares = true;
        elsewhere
            .tools
            .iter_mut()
            .for_each(|t| t.switch = Decided::Set);
        elsewhere.tools.iter_mut().for_each(|t| t.enabled = false);
        elsewhere.tables = vec![table("/Users/you/elsewhere", Some("session"))];
        elsewhere.model.undecided = false;
        elsewhere.model.enabled = true;
        elsewhere.model.provider = Some("anthropic".to_owned());
        elsewhere.model.in_force = InForce::Api("anthropic");
        elsewhere.model.all = vec!["session".to_owned()];
        assert_eq!(
            part(plan::lines(&go(&m, elsewhere.clone(), &[]))),
            strings(&[
                "Send text from your finished sessions to Anthropic for AI notes",
                usage
            ])
        );
        assert_eq!(
            plan::lines(&go(&m, elsewhere, &[]))
                .last()
                .map(String::as_str),
            Some("Check every 30 minutes for finished sessions that still need notes")
        );

        let provider = "Anthropic";
        let ses =
            "Send text from your finished Claude Code, Codex and Antigravity sessions to Anthropic for AI notes"
                .to_owned();
        let usage2 = "Use claude-sonnet-5-5 with your Anthropic API key".to_owned();
        for scope in [true, false] {
            for names in [false, true] {
                for markdown in [false, true] {
                    for exclusion in [false, true] {
                        let all: Vec<&str> = match (scope, markdown) {
                            (true, true) => vec!["session", "markdown"],
                            (true, false) => vec!["session"],
                            (false, true) => vec!["markdown"],
                            (false, false) => vec![],
                        };
                        let named: &[&str] = if names { &["a"] } else { &[] };
                        let not_in: &[&str] = if exclusion { &["n"] } else { &[] };
                        let got = lines(&all, named, not_in, false);
                        let mut want: Vec<String> = Vec::new();
                        if scope {
                            want.push(ses.clone());
                            if names {
                                want.push(format!(
                                    "Also send {provider} text selected in your settings (a)"
                                ));
                            }
                        } else if names {
                            want.push(format!(
                                "Send {provider} text selected in your settings for AI notes (a)"
                            ));
                        }
                        if markdown {
                            want.push(format!(
                                "Your settings also allow Markdown text to go to {provider}"
                            ));
                        }
                        let nothing = !scope && !names && !markdown;
                        if nothing {
                            want = vec!["Send nothing to a model".to_owned()];
                        } else {
                            if exclusion {
                                want.push(
                                    "Leave out anything you excluded in your settings".to_owned(),
                                );
                            }
                            want.push(usage2.clone());
                        }
                        assert_eq!(
                            model_part(&got),
                            want,
                            "{scope} {names} {markdown} {exclusion}"
                        );
                        let timer = got.last().cloned().unwrap_or_default();
                        let expected_timer = if nothing {
                            "Check for new sessions every 10 minutes".to_owned()
                        } else if scope {
                            "Check every 30 minutes for finished Claude Code, Codex and Antigravity sessions that still need notes".to_owned()
                        } else {
                            "Check every 30 minutes for selected text that still needs AI notes"
                                .to_owned()
                        };
                        assert_eq!(
                            timer, expected_timer,
                            "{scope} {names} {markdown} {exclusion}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_focus_is_what_must_show_together() {
        let m = world();
        let f = render(&m.to_add(&["~/Fi"]), &plain_view());
        let rows = &f.open[f.focus.clone()];
        assert_eq!(rows.len(), 3);
        assert!(rows[0].contains("~/Fi"));
        assert!(rows[1].contains("Field Notes/"));
        let f = render(&m.to_add(&["x", "enter"]), &plain_view());
        assert_eq!(f.open[f.focus.clone()].len(), 3);
        let f = render(&m.to_list(&[]), &plain_view());
        assert_eq!(f.open[f.focus.clone()].len(), 1);
        assert!(f.open[f.focus.start].contains("~/vault"));
        let f = render(&m.go(&["enter"]), &plain_view());
        assert!(f.open[f.focus.clone()][0].contains("Yes / "));
        let mut now = m.now(false);
        now.declares = true;
        now.tables = vec![table("/Users/you/.claude/projects", Some("markdown"))];
        let f = render(&go(&m, now, &["enter"]), &plain_view());
        assert_eq!(f.open[f.focus.clone()].len(), 3);
    }

    #[test]
    fn a_value_from_the_machine_is_drawn_in_its_safe_form() {
        let m = world();
        let odd = "/Users/you/a\u{202e}b";
        m.probes
            .borrow_mut()
            .insert(at(odd), Probed::Folder(at(odd)));
        *m.suggestions.borrow_mut() = Some(found(&[odd]));
        let s = m.go(&["enter", "y"]);
        let f = render(&s, &plain_view());
        assert!(f.open.iter().any(|r| r.contains("~/a\\u{202e}b")));
        assert!(f.open.iter().all(|r| !r.contains('\u{202e}')));
        let s = m.go(&["enter", "y", "enter", "n"]);
        let f = render(&s, &plain_view());
        let all: String = f
            .history
            .iter()
            .flatten()
            .chain(f.open.iter())
            .cloned()
            .collect();
        assert!(all.contains("\\u{202e}") && !all.contains('\u{202e}'));
    }

    #[test]
    fn ask_starts_each_screen_from_what_is_set() {
        let m = world();
        let mut now = m.now(true);
        now.tools[1].enabled = false;
        now.declares = true;
        now.tables = vec![
            table("/Users/you/work", Some("markdown")),
            table("/Users/you/.claude/projects", Some("session")),
        ];
        now.model.enabled = true;
        now.model.in_force = InForce::Api("openai");
        now.model.provider = Some("openai".to_owned());
        let s = go(&m, now.clone(), &[]);
        assert_eq!(
            s.rows.iter().map(|r| r.on).collect::<Vec<_>>(),
            [true, false, true]
        );
        let s = go(&m, now.clone(), &["enter"]);
        assert_eq!(s.q, Q::Notes);
        assert!(s.yes);
        let s = go(&m, now.clone(), &["enter", "enter"]);
        assert_eq!(s.rows[0].path, Some(at("/Users/you/work")));
        assert!(s.rows[0].on);
        assert!(s.rows.iter().skip(1).all(|row| !row.on));
        let s = go(&m, now.clone(), &["enter", "n"]);
        assert!(s.yes);
        let s = go(&m, now, &["enter", "n", "y"]);
        assert_eq!(s.way, 2);
    }

    #[test]
    fn a_screen_shows_only_when_it_is_due() {
        let m = world();
        let q = |ask: bool, set: &dyn Fn(&mut super::Now)| {
            let mut now = m.now(ask);
            set(&mut now);
            go(&m, now, &[]).q
        };
        assert_eq!(q(false, &|_| {}), Q::Tools);
        assert_eq!(
            q(false, &|n| n
                .tools
                .iter_mut()
                .for_each(|t| t.switch = Decided::Set)),
            Q::Notes
        );
        assert_eq!(
            q(true, &|n| n
                .tools
                .iter_mut()
                .for_each(|t| t.switch = Decided::Set)),
            Q::Tools
        );
        assert_eq!(
            q(true, &|n| n
                .tools
                .iter_mut()
                .for_each(|t| t.switch = Decided::Variable {
                    name: "V".to_owned()
                })),
            Q::Notes
        );
        let decided = |ask: bool| {
            let mut now = m.now(ask);
            now.tools.iter_mut().for_each(|t| t.switch = Decided::Set);
            now.declares = true;
            now.model.undecided = false;
            go(&m, now, &[]).q
        };
        assert_eq!(decided(false), Q::Apply);
        assert_eq!(decided(true), Q::Tools);
        let ask_notes = {
            let mut now = m.now(true);
            now.tools.iter_mut().for_each(|t| {
                t.switch = Decided::Variable {
                    name: "V".to_owned(),
                }
            });
            now.declares = true;
            go(&m, now, &[]).q
        };
        assert_eq!(ask_notes, Q::Notes);
    }

    #[test]
    fn the_models_question_is_skipped_with_the_sentence_for_what_is_checked() {
        let m = world();
        let none = go(
            &m,
            m.now(false),
            &[" ", "down", " ", "down", " ", "enter", "n"],
        );
        assert_eq!(none.q, Q::Apply);
        assert!(
            whole(&none)
                .contains(&"●  No tool is checked, so setup skips the AI notes part.".to_owned())
        );
        assert!(
            history(&none)
                .iter()
                .all(|row| !row.contains("Should a model"))
        );
        let mut ask = m.now(true);
        ask.declares = true;
        ask.tables = vec![table("/Users/you/Notes", Some("markdown"))];
        for tool in &mut ask.tools {
            tool.found = tool.word == "agy";
        }
        let left = go(&m, ask, &["enter", "enter", "enter"]);
        assert_eq!(left.q, Q::Apply);
        assert!(
            whole(&left).contains(
                &"●  bilbo isn't set to keep any sessions, so setup skips the AI notes part."
                    .to_owned()
            )
        );
        assert!(
            history(&left)
                .iter()
                .all(|row| !row.contains("Should a model"))
        );
    }

    #[test]
    fn what_is_said_of_sessions_follows_the_list() {
        let m = world();
        let say = |now: super::Now, keys: &[&str]| {
            let s = go(&m, now, keys);
            (s.clone(), whole(&s).join("\n"))
        };
        let (_, first) = say(m.now(false), &[" ", "down", " ", "down", " ", "enter", "n"]);
        assert!(first.contains("●  No tool is checked, so setup skips the AI notes part."));
        let first_state = go(
            &m,
            m.now(false),
            &[" ", "down", " ", "down", " ", "enter", "n"],
        );
        let mut second = m.now(false);
        second.declares = true;
        second.tables = plan::follows(&first_state).list;
        let on = first_state.on();
        second.tools.iter_mut().for_each(|t| {
            t.switch = Decided::Set;
            t.enabled = on.contains(&t.word);
        });
        let (again_state, _) = say(second, &[]);
        assert_eq!(again_state.q, Q::Apply);
        assert_eq!(
            whole(&again_state)[0],
            "●  No tool is checked, so setup skips the AI notes part."
        );
        assert!(again_state.model.is_none());
        let mut left = m.now(true);
        left.declares = true;
        left.tools.iter_mut().for_each(|t| t.switch = Decided::Set);
        let (s, said) = say(left, &["enter", "n"]);
        assert!(said.contains(
            "●  bilbo isn't set to keep any sessions, so setup skips the AI notes part."
        ));
        assert!(s.model.is_none());
        for (path, kind, line) in [
            (
                "/Users/you/elsewhere",
                Some("session"),
                "Keep a copy of sessions from other places your settings name",
            ),
            (
                "/Users/you/one.jsonl",
                Some("session"),
                "Keep a copy of sessions from other places your settings name",
            ),
            (
                "/Users/you/loose",
                None,
                "Keep a copy of any sessions found in other places your settings name",
            ),
        ] {
            let mut now = m.now(false);
            now.declares = true;
            now.tools.iter_mut().for_each(|t| t.switch = Decided::Set);
            now.tables = vec![Table {
                path: at(path),
                kind: kind.map(str::to_owned),
                folder: !path.ends_with(".jsonl"),
                guarded: false,
            }];
            let (s, said) = say(now.clone(), &[]);
            assert_eq!(s.q, Q::Model, "{path}");
            assert!(
                said.contains(
                    "│  sessions to Anthropic or OpenAI, with the account you pick next."
                )
            );
            assert!(!said.contains("Claude Code and"));
            let boxed = plan::lines(&go(&m, now, &["n"]));
            assert_eq!(boxed[2], line, "{path}");
            assert!(!boxed.contains(&"Collect no new sessions".to_owned()));
        }
    }

    #[test]
    fn the_reasons_by_kind() {
        let m = world();
        *m.suggestions.borrow_mut() = Some(Vec::new());
        let reason = |text: &str, flags: Flags| {
            let m = Machine::new(flags);
            *m.suggestions.borrow_mut() = Some(Vec::new());
            go(&m, m.now(false), &["enter", "y", "down", text, "enter"])
                .err
                .map(|r| (r.0, r.1))
        };
        let pair = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
        let flags = Flags::default();
        assert_eq!(
            reason("notes", flags),
            pair(
                "Start the full path with / or ~/",
                "For example, ~/Field Notes"
            )
        );
        assert_eq!(
            reason("~/Notes/todo.md", flags),
            pair("That's a file.", "To search its folder, enter ~/Notes")
        );
        assert_eq!(
            reason("~", flags),
            pair(
                "Choose a folder inside your home folder.",
                "Type a folder name after ~/ and press Enter."
            )
        );
        assert_eq!(
            reason("~/", flags).map(|r| r.0),
            Some("Choose a folder inside your home folder.".to_owned())
        );
        assert_eq!(
            reason("~/nope", flags),
            pair(
                "There's no folder at that path.",
                "Check the spelling and try again."
            )
        );
        let guarded = "macOS can block background access there.";
        assert_eq!(
            reason("~/Downloads/x", flags),
            pair("Choose a folder outside ~/Downloads.", guarded)
        );
        assert_eq!(
            reason("/Volumes/x", flags),
            pair("Choose a folder outside /Volumes.", guarded)
        );
        assert_eq!(
            reason("~/Library/Mobile Documents", flags),
            pair("Choose a folder outside iCloud Drive.", guarded)
        );
        assert_eq!(
            reason("~/Desktop", flags),
            pair("Choose a folder outside ~/Desktop.", guarded)
        );
        assert_eq!(reason("~/Library", flags), None);
        let none = Flags {
            missing: false,
            no_folders: true,
        };
        assert_eq!(
            reason("~/vault", none).map(|r| r.0),
            Some("There's no folder at that path.".to_owned())
        );
        assert_eq!(
            reason("~/Notes/todo.md", none).map(|r| r.0),
            Some("There's no folder at that path.".to_owned())
        );
    }
}
