use std::path::PathBuf;

use super::folders::shown;
use super::landing::{Keep, Keyed, Landing, Made, Saved, Stop};
use super::screen::{Account, Command, KeyDone, KeyState, Place, Scheduler, State, Table};
use super::texts::{self, minutes, name_of};
use super::view::KeyLine;
use crate::console::frame::Block;

pub fn place(s: &State) -> Place {
    account(s).map_or(Place::Keychain, |account| account.place)
}

pub fn account(s: &State) -> Option<Account> {
    if s.model == Some(true) {
        return s.accounts().get(s.way).cloned();
    }
    s.now
        .model
        .extra()
        .or_else(|| s.now.model.accounts().into_iter().find(|a| a.in_force))
}

pub fn written(s: &State, word: &str) -> bool {
    let listed = s.listed().iter().any(|tool| tool.word == word);
    if !listed {
        return false;
    }
    if !s.now.ask {
        return true;
    }
    let enabled = s
        .now
        .tools
        .iter()
        .any(|tool| tool.word == word && tool.enabled);
    s.sel.contains(&word_static(word)) != enabled
}

fn word_static(word: &str) -> &'static str {
    texts::TOOLS
        .iter()
        .find(|w| **w == word)
        .copied()
        .unwrap_or("")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Followed {
    pub owed: bool,
    pub list: Vec<Table>,
}

fn same(held: &Table, other: &Table) -> bool {
    held.path == other.path && held.kind == other.kind
}

fn alike(first: &[Table], second: &[Table]) -> bool {
    first
        .iter()
        .all(|held| second.iter().any(|t| same(held, t)))
        && second
            .iter()
            .all(|held| first.iter().any(|t| same(held, t)))
}

fn applied(s: &State, mut list: Vec<Table>, every: bool) -> Vec<Table> {
    let now = &s.now;
    let on = s.on();
    let session = now.session.as_str();
    let markdown = now.markdown.as_str();
    for tool in now.tools.iter().filter(|tool| tool.found) {
        let Some(folder) = &tool.sessions else {
            continue;
        };
        if !(every || written(s, tool.word)) {
            continue;
        }
        let there = |list: &Vec<Table>| {
            list.iter()
                .any(|t| &t.path == folder && t.kind.as_deref() == Some(session))
        };
        if on.contains(&tool.word) {
            if !there(&list) {
                list.push(Table {
                    path: folder.clone(),
                    kind: Some(session.to_owned()),
                    folder: true,
                    guarded: false,
                });
            }
        } else {
            list.retain(|t| !(&t.path == folder && t.kind.as_deref() == Some(session)));
        }
    }
    for path in &s.chosen {
        if !list
            .iter()
            .any(|t| &t.path == path && t.kind.as_deref() == Some(markdown))
        {
            list.push(Table {
                path: path.clone(),
                kind: Some(markdown.to_owned()),
                folder: true,
                guarded: false,
            });
        }
    }
    for path in &s.dropped {
        list.retain(|t| !(&t.path == path && t.kind.as_deref() == Some(markdown)));
    }
    if let Some(notes) = &now.notes
        && !list.iter().any(|t| &t.path == notes)
    {
        list.push(Table {
            path: notes.clone(),
            kind: Some(markdown.to_owned()),
            folder: true,
            guarded: false,
        });
    }
    list
}

pub fn follows(s: &State) -> Followed {
    let now = &s.now;
    if !now.declares && !now.ask {
        return Followed {
            owed: true,
            list: applied(s, Vec::new(), true),
        };
    }
    let natural = applied(s, now.tables.clone(), false);
    if alike(&natural, &now.tables) {
        return Followed {
            owed: false,
            list: now.tables.clone(),
        };
    }
    Followed {
        owed: true,
        list: if now.declares {
            natural
        } else {
            applied(s, Vec::new(), true)
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sessions {
    pub names: Vec<String>,
    pub more: bool,
    pub maybe: bool,
}

impl Sessions {
    pub fn any(&self) -> bool {
        !self.names.is_empty() || self.more || self.maybe
    }
}

pub fn known_tables(s: &State) -> Vec<Table> {
    let mut list = follows(s).list;
    for tool in &s.now.tools {
        let Some(folder) = &tool.sessions else {
            continue;
        };
        if !list.iter().any(|t| &t.path == folder) {
            list.push(Table {
                path: folder.clone(),
                kind: Some(s.now.session.clone()),
                folder: true,
                guarded: false,
            });
        }
    }
    list
}

pub fn sessions(s: &State) -> Sessions {
    let list = follows(s).list;
    let now = &s.now;
    let session = Some(now.session.as_str());
    let mut names = Vec::new();
    let mut at_tools: Vec<&PathBuf> = Vec::new();
    for tool in &now.tools {
        let Some(folder) = &tool.sessions else {
            continue;
        };
        at_tools.push(folder);
        if list
            .iter()
            .any(|t| &t.path == folder && t.kind.as_deref() == session)
        {
            names.push(name_of(tool.word).to_owned());
        }
    }
    let more = list
        .iter()
        .any(|t| t.kind.as_deref() == session && !at_tools.contains(&&t.path));
    let maybe = list.iter().any(|t| t.kind.is_none());
    Sessions { names, more, maybe }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Off,
    Later,
    NoProvider,
    NothingNamed,
    Sends,
}

pub fn case(s: &State) -> Case {
    case_from(s, s.model)
}

fn case_from(s: &State, answer: Option<bool>) -> Case {
    let model = &s.now.model;
    match answer {
        Some(false) => Case::Off,
        Some(true) => {
            let api = account(s).is_some_and(|a| a.api);
            if api && s.key == Some(KeyDone::Later) {
                Case::Later
            } else {
                Case::Sends
            }
        }
        None => {
            if !model.enabled {
                Case::Off
            } else if model.provider.is_none() {
                Case::NoProvider
            } else if model.all.is_empty() && model.names.is_empty() {
                Case::NothingNamed
            } else {
                Case::Sends
            }
        }
    }
}

pub fn selection(names: &[String]) -> String {
    texts::selection_words(names)
}

pub fn kind_name(s: &State, kind: &str) -> String {
    if kind == s.now.markdown {
        texts::MARKDOWN.to_owned()
    } else {
        kind.to_owned()
    }
}

fn model_lines(s: &State, kept: &[String]) -> Vec<String> {
    let model = &s.now.model;
    let provider = account(s).map_or_else(String::new, |a| a.provider);
    let mut out = Vec::new();
    match case(s) {
        Case::Off | Case::NoProvider | Case::NothingNamed => {
            out.push(texts::SEND_NOTHING.to_owned());
        }
        Case::Later => out.push(texts::send_until(&provider)),
        Case::Sends => {
            let sessions_in = s.model == Some(true) || model.all.contains(&s.now.session);
            let names = &model.names;
            if sessions_in {
                out.push(texts::send_sessions(&provider, kept));
                if !names.is_empty() {
                    out.push(texts::also_send(&provider, &selection(names)));
                }
            } else if !names.is_empty() {
                out.push(texts::send_selected(&provider, &selection(names)));
            }
            for kind in model.all.iter().filter(|kind| **kind != s.now.session) {
                out.push(texts::also_allow(&kind_name(s, kind), &provider));
            }
            if !model.not_in.is_empty() {
                out.push(texts::LEAVE_OUT.to_owned());
            }
            if let Some(account) = account(s) {
                out.push(texts::use_line(&account.model, &account.using));
            }
        }
    }
    out
}

pub fn lines(s: &State) -> Vec<String> {
    let now = &s.now;
    let on = s.on();
    let on_names: Vec<String> = on.iter().map(|w| name_of(w).to_owned()).collect();
    let sessions = sessions(s);
    let list = follows(s).list;
    let folders: Vec<String> = list
        .iter()
        .filter(|t| {
            t.kind.as_deref() == Some(now.markdown.as_str())
                && t.folder
                && !t.guarded
                && now.notes.as_ref() != Some(&t.path)
        })
        .map(|t| shown(&now.home, &t.path))
        .fold(Vec::new(), |mut found, path| {
            if !found.contains(&path) {
                found.push(path);
            }
            found
        });
    let mut out = vec![if on_names.is_empty() {
        texts::SKIP_PLUGIN.to_owned()
    } else {
        texts::add_bilbo(&on_names)
    }];
    if on.contains(&"codex") {
        out.push(texts::ALLOW_CODEX.to_owned());
    }
    if sessions.any() {
        if !sessions.names.is_empty() {
            out.push(texts::keep_copy(&sessions.names));
        }
        if sessions.more {
            out.push(texts::KEEP_MORE.to_owned());
        }
        if sessions.maybe {
            out.push(texts::KEEP_MAYBE.to_owned());
        }
    } else {
        out.push(texts::NO_NEW_SESSIONS.to_owned());
    }
    if !folders.is_empty() {
        out.push(texts::search_notes(&folders));
    }
    if let Some(notes) = &now.notes {
        out.push(texts::save_notes(&shown(&now.home, notes)));
    }
    out.extend(model_lines(s, &sessions.names));
    if s.key == Some(KeyDone::Entered) {
        let provider = account(s).map_or_else(String::new, |a| a.provider);
        out.push(texts::plan_key(&provider, &place(s), &now.home));
    }
    match &now.scheduler {
        Scheduler::Found => {
            out.push(texts::refresh_line(
                &minutes(now.refresh),
                sessions.any(),
                !folders.is_empty(),
            ));
            if case(s) == Case::Sends {
                let sessions_in = s.model == Some(true) || now.model.all.contains(&now.session);
                out.push(texts::derive_line(now.derive, &sessions.names, sessions_in));
            }
        }
        Scheduler::NoProgram(program) => out.push(texts::no_timer_program(program)),
        Scheduler::NoSystem => out.push(texts::NO_TIMER_SYSTEM.to_owned()),
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub blocks: Vec<Block>,
    pub steps: bool,
    pub exit: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hands {
    Typed,
    Keep,
    Later { takes_out_command: bool },
    Login,
}

pub fn hands(s: &State) -> Option<Hands> {
    if s.model != Some(true) {
        return None;
    }
    if !account(s).is_some_and(|a| a.api) {
        return Some(Hands::Login);
    }
    match s.key {
        Some(KeyDone::Entered) => Some(Hands::Typed),
        Some(KeyDone::Kept) => Some(Hands::Keep),
        Some(KeyDone::Later) => Some(Hands::Later {
            takes_out_command: account(s).is_some_and(|a| a.command == Command::Setup),
        }),
        None => None,
    }
}

pub fn place_of(s: &State) -> String {
    texts::place_words(&place(s), &s.now.home)
}

fn key_failed(s: &State, keep: &Keep) -> Option<Block> {
    let (head, words, first) = match keep {
        Keep::Kept => return None,
        Keep::NotSaved(words) => (texts::KEY_NOT_SAVED, words, true),
        Keep::Unconfirmed(words) => (texts::KEY_NOT_CONFIRMED, words, false),
    };
    let mut details = vec![words.clone()];
    if first && place(s) == Place::Keyring {
        details.push(texts::KEYRING_LOCKED.to_owned());
    }
    if s.key_state == Some(KeyState::Came) {
        details.push(texts::key_may_have_changed(&place_of(s)));
    }
    details.push(texts::SETTINGS_SAME.to_owned());
    details.extend(texts::TRY_AGAIN.map(str::to_owned));
    Some(Block::Failure {
        head: head.to_owned(),
        details,
    })
}

pub fn by_hand(s: &State, lines: &[String], key: &Keyed) -> Vec<String> {
    let mut out = lines.to_vec();
    match key {
        Keyed::Untyped => {}
        Keyed::Kept(keep) => out.push(key_detail(s, keep)),
        Keyed::Unkept => out.push(texts::BY_HAND_NOT_SAVED.to_owned()),
    }
    out
}

pub fn after_yes(s: &State, landed: &Landing) -> Said {
    let mut blocks = Vec::new();
    let config = shown(&s.now.home, &s.now.config);
    match landed {
        Landing::Stopped { row, key, .. } => {
            if matches!(row, Stop::Refused | Stop::WriteFailed)
                && let Keyed::Kept(keep) = key
                && *keep != Keep::Kept
                && let Some(block) = key_failed(s, keep)
            {
                blocks.push(block);
            }
            blocks.push(Block::Shut(texts::STOPPED.to_owned()));
            Said {
                blocks,
                steps: false,
                exit: if *row == Stop::BuildRefused {
                    None
                } else {
                    Some(2)
                },
            }
        }
        Landing::Written { made, saved } => {
            let (unsynced, unchanged) = match saved {
                Saved::Written { unsynced, .. } => (unsynced, false),
                Saved::Nothing => (&None, true),
            };
            let failed = match made {
                Made::Typed(keep) if *keep != Keep::Kept => Some(keep),
                _ => None,
            };
            if let Some(keep) = failed
                && let Some(block) = key_failed(s, keep)
            {
                blocks.push(block);
            }
            if unchanged {
                blocks.push(Block::Saved(texts::not_changed(&config)));
            } else {
                blocks.push(Block::Saved(texts::saved(&config)));
                if let Some(error) = unsynced {
                    blocks.push(Block::Warning {
                        head: texts::UNSYNCED.to_owned(),
                        why: error.clone(),
                    });
                }
            }
            Said {
                blocks,
                steps: true,
                exit: Some(i32::from(failed.is_some())),
            }
        }
    }
}

pub fn finish(failed: bool, tools: &[String]) -> Block {
    Block::End(if failed {
        texts::UNFINISHED.to_owned()
    } else {
        texts::done(tools)
    })
}

pub fn key_detail(s: &State, keep: &Keep) -> String {
    match keep {
        Keep::Kept => texts::key_saved_in(&place_of(s)),
        Keep::NotSaved(_) => texts::BY_HAND_NOT_SAVED.to_owned(),
        Keep::Unconfirmed(_) => texts::BY_HAND_NOT_CONFIRMED.to_owned(),
    }
}

pub fn report_case(s: &State, keep: Option<&Keep>) -> Case {
    let lost = s.key == Some(KeyDone::Entered) && keep.is_some_and(|keep| *keep != Keep::Kept);
    if lost { case_from(s, None) } else { case(s) }
}

pub fn key_line(s: &State, keep: Option<&Keep>) -> Option<KeyLine> {
    match s.key? {
        KeyDone::Entered => match keep? {
            Keep::NotSaved(words) | Keep::Unconfirmed(words) => {
                Some(KeyLine::Failed(words.clone()))
            }
            Keep::Kept => Some(KeyLine::Saved(place(s))),
        },
        KeyDone::Later => Some(KeyLine::Later),
        KeyDone::Kept => Some(KeyLine::Held(s.key_state.unwrap_or(KeyState::None))),
    }
}

#[cfg(test)]
mod tests {
    use super::lines;
    use crate::console::frame::Block;
    use crate::setup::machine::closed;
    use crate::setup::machine::{Flags, Machine, history, lines as text, whole};
    use crate::setup::screen::Q;

    const WALK: [&str; 14] = [
        "down", " ", "enter", "y", "down", " ", "down", "~/Fi", "tab", "enter", "enter", "y",
        "enter", "enter",
    ];

    const DIM: &str = "
┌  bilbo setup
│
◇  Which tools should bilbo work with?
│  Claude Code, Antigravity
│
●  Your agents can search Markdown notes you already keep, such as an Obsidian
│  vault. bilbo reads the folders you choose and never writes there.
│
◇  Search your own notes too?
│  Yes
│
▲  Setup skipped ~/Documents/vault.
│  macOS can block background access to folders in ~/Documents.
│
◇  Which folders should bilbo search?
│  ~/vault, ~/Field Notes
│
●  An AI model can read your finished sessions and write notes about them for
│  later sessions. If you say yes, bilbo sends the text of all your finished
│  Claude Code and Antigravity sessions to Anthropic or OpenAI, with the account
│  you pick next.
│
◇  Should a model write notes about your sessions?
│  Yes
│
◇  Which account should bilbo use for the model?
│  Your Claude Code login (uses your Claude plan)
│
●  bilbo will use claude-sonnet-5-5.
│
";
    const BOX: &str = "
◇  Setup will ────────────────────────────────────────────────────────────────╮
│                                                                             │
│  Add bilbo to Claude Code and Antigravity                                   │
│  Keep a copy of your Claude Code and Antigravity sessions on this machine   │
│  Search your notes in ~/vault and ~/Field Notes, and never change them      │
│  Save the notes your agents write in ~/.local/share/bilbo/notes             │
│  Send text from your finished Claude Code and Antigravity sessions to       │
│    Anthropic for AI notes                                                   │
│  Use claude-sonnet-5-5 with your Claude Code login                          │
│  Check every 10 minutes for new sessions and changes in your notes folders  │
│  Check every 30 minutes for finished Claude Code and Antigravity sessions   │
│    that still need notes                                                    │
│                                                                             │
├─────────────────────────────────────────────────────────────────────────────╯
│
";
    const END: &str = "
◇  Apply these changes?
│  Yes
│
◆  Saved your settings in ~/.config/bilbo/config.toml
│
└  Done. Start a new session in Claude Code and Antigravity to use bilbo.
";

    fn plan(keys: &[&str]) -> Vec<String> {
        let m = Machine::new(Flags::default());
        lines(&m.go(keys))
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn the_whole_walk_of_the_design() {
        let m = Machine::new(Flags::default());
        let s = m.go(&WALK[..13]);
        assert_eq!(s.q, Q::Apply);
        let expected: Vec<String> = text(
            "
●  bilbo will use claude-sonnet-5-5.
│
",
        )
        .into_iter()
        .chain(text(BOX))
        .chain(text(
            "
◈  Apply these changes?
│  ◉ Yes / ○ No
└  ←→ choose · enter confirm
",
        ))
        .collect();
        assert_eq!(whole(&s), expected);
    }

    #[test]
    fn the_whole_screen_at_the_end() {
        let m = Machine::new(Flags::default());
        let mut s = m.go(&WALK);
        closed(&mut s, &strings(&["Claude Code", "Antigravity"]));
        let expected: Vec<String> = text(DIM)
            .into_iter()
            .chain(text(BOX))
            .chain(text(END))
            .collect();
        assert_eq!(history(&s), expected);
        assert_eq!(
            s.chosen,
            vec![
                std::path::PathBuf::from("/Users/you/vault"),
                std::path::PathBuf::from("/Users/you/Field Notes")
            ]
        );
    }

    #[test]
    fn a_no_cancels_with_the_line() {
        let m = Machine::new(Flags::default());
        let s = m.go(&[&WALK[..13], &["n"][..]].concat());
        assert!(s.ended);
        let done = history(&s);
        assert_eq!(
            done[done.len() - 4..],
            text(
                "
◇  Apply these changes?
│  No
│
└  Cancelled. Nothing changed.
"
            )
        );
        assert!(m.go(&[&WALK[..13], &["left", "enter"][..]].concat()).ended);
        assert_eq!(
            m.go(&[&WALK[..13], &["left", "right", "enter"][..]].concat())
                .q,
            Q::Run
        );
    }

    #[test]
    fn the_plan_lines_by_the_answers() {
        assert_eq!(
            plan(&["enter", "n", "n"]),
            strings(&[
                "Add bilbo to Claude Code, Codex and Antigravity",
                "Allow Codex to run the plugin's two commands automatically",
                "Keep a copy of your Claude Code, Codex and Antigravity sessions on this machine",
                "Save the notes your agents write in ~/.local/share/bilbo/notes",
                "Send nothing to a model",
                "Check for new sessions every 10 minutes",
            ])
        );
        assert_eq!(
            plan(&[" ", "down", " ", "down", " ", "enter", "n", "n"]),
            strings(&[
                "Skip plugin installation",
                "Collect no new sessions",
                "Save the notes your agents write in ~/.local/share/bilbo/notes",
                "Send nothing to a model",
                "Schedule a check for changes every 10 minutes",
            ])
        );
        assert_eq!(
            plan(&[" ", "enter", "n", "n"])[2],
            "Keep a copy of your Codex and Antigravity sessions on this machine"
        );
        assert_eq!(
            plan(&["enter", "y", "enter", "n", "n"])[3],
            "Search your notes in ~/vault and ~/Notes, and never change them"
        );
        assert_eq!(
            plan(&["enter", "y", "down", " ", "enter", "n", "n"])[3],
            "Search your notes in ~/vault, and never change them"
        );
        let three = plan(&[
            "enter",
            "y",
            "down",
            "down",
            "~/Field Notes",
            "enter",
            "enter",
            "n",
            "n",
        ]);
        assert_eq!(
            three[3],
            "Search your notes in 3 folders, and never change them"
        );
        assert_eq!(
            three[three.len() - 1],
            "Check every 10 minutes for new sessions and changes in your notes folders"
        );
    }

    #[test]
    fn the_box_keeps_antigravitys_sessions_as_the_other_tools() {
        assert!(
            plan(&[" ", "down", " ", "enter", "n", "n"])
                .contains(&"Keep a copy of your Antigravity sessions on this machine".to_owned())
        );
        assert!(
            plan(&["enter", "n", "n"])
                .iter()
                .all(|line| !line.starts_with("Leave Antigravity"))
        );
    }

    #[test]
    fn a_declared_list_gains_antigravitys_table_only_when_its_box_is_written() {
        use std::path::PathBuf;

        use super::follows;
        use crate::setup::machine::go;
        use crate::setup::screen::{Decided, Table};

        let m = Machine::new(Flags::default());
        let table = |path: &str| Table {
            path: PathBuf::from(path),
            kind: Some("session".to_owned()),
            folder: true,
            guarded: false,
        };
        let two = vec![
            table("/Users/you/.claude/projects"),
            table("/Users/you/.codex/sessions"),
        ];
        let three = [
            two.clone(),
            vec![table("/Users/you/.gemini/antigravity-cli/brain")],
        ]
        .concat();
        let decided = |ask: bool, agy_on: bool, agy_set: bool| {
            let mut now = m.now(ask);
            now.notes = None;
            now.declares = true;
            now.tables = two.clone();
            for tool in &mut now.tools {
                let agy = tool.word == "agy";
                tool.enabled = !agy || agy_on;
                tool.switch = if agy && !agy_set {
                    Decided::Undecided
                } else {
                    Decided::Set
                };
            }
            now
        };
        let kept = follows(&go(&m, decided(true, true, true), &["enter"]));
        assert_eq!((kept.owed, kept.list), (false, two.clone()));
        let added = follows(&go(
            &m,
            decided(true, false, true),
            &["down", "down", " ", "enter"],
        ));
        assert_eq!((added.owed, added.list), (true, three.clone()));
        let plain = follows(&go(&m, decided(false, true, true), &[]));
        assert_eq!((plain.owed, plain.list), (false, two.clone()));
        let first = follows(&go(&m, decided(false, true, false), &["enter"]));
        assert_eq!((first.owed, first.list), (true, three));
    }

    #[test]
    fn the_timer_lines() {
        assert_eq!(
            plan(&[" ", "down", " ", "down", " ", "enter", "y", "enter", "n"])
                .last()
                .map(String::as_str),
            Some("Check your notes folders for changes every 10 minutes")
        );
        assert_eq!(
            plan(&[" ", "down", " ", "down", " ", "enter", "n"])
                .last()
                .map(String::as_str),
            Some("Schedule a check for changes every 10 minutes")
        );
    }

    #[test]
    fn the_model_lines() {
        let login = plan(&["enter", "n", "y", "enter"]);
        let at = login
            .iter()
            .position(|l| l == "Send text from your finished Claude Code, Codex and Antigravity sessions to Anthropic for AI notes")
            .expect("the sessions line");
        assert_eq!(
            login[at + 1],
            "Use claude-sonnet-5-5 with your Claude Code login"
        );
        assert_eq!(
            login.last().map(String::as_str),
            Some(
                "Check every 30 minutes for finished Claude Code, Codex and Antigravity sessions that still need notes"
            )
        );
        assert!(plan(&[" ", "enter", "n", "y", "enter"]).contains(
            &"Send text from your finished Codex and Antigravity sessions to Anthropic for AI notes".to_owned()
        ));
        assert!(
            plan(&["down", " ", "enter", "n", "y", "enter"]).contains(
                &"Send text from your finished Claude Code and Antigravity sessions to Anthropic for AI notes"
                    .to_owned()
            )
        );
    }

    #[test]
    fn the_key_lines() {
        let keyed = plan(&[
            "down", " ", "enter", "n", "y", "down", "enter", "k", "enter",
        ]);
        let at = keyed
            .iter()
            .position(|l| {
                l == "Send text from your finished Claude Code and Antigravity sessions to Anthropic for AI notes"
            })
            .expect("the sessions line");
        assert_eq!(
            keyed[at..at + 3],
            [
                "Send text from your finished Claude Code and Antigravity sessions to Anthropic for AI notes",
                "Use claude-sonnet-5-5 with your Anthropic API key",
                "Save your Anthropic API key in your macOS keychain"
            ]
        );
        let nokey = plan(&["enter", "n", "y", "down", "enter", "enter"]);
        assert!(nokey.contains(&"Send nothing to Anthropic until you add your API key".to_owned()));
        assert!(!nokey.iter().any(|l| l.contains("keychain")
            || l.starts_with("Send text")
            || l.starts_with("Check every 30")));
        let openai = plan(&["enter", "n", "y", "up", "enter", "k", "enter"]);
        for line in [
            "Send text from your finished Claude Code, Codex and Antigravity sessions to OpenAI for AI notes",
            "Use gpt-6.1-sol with your OpenAI API key",
            "Save your OpenAI API key in your macOS keychain",
            "Check every 30 minutes for finished Claude Code, Codex and Antigravity sessions that still need notes",
        ] {
            assert!(openai.contains(&line.to_owned()), "{line}");
        }
    }

    #[test]
    fn the_steps_under_the_spinner() {
        use crate::setup::screen::Place;
        use crate::setup::{spoken, texts};
        let said: Vec<Option<String>> = [
            "notes",
            "claude",
            "codex",
            "codex-hooks",
            "agy",
            "refresh-timer",
            "derive-timer",
            "api-key",
        ]
        .into_iter()
        .map(spoken)
        .collect();
        let strings = |items: &[&str]| {
            items
                .iter()
                .map(|item| Some((*item).to_owned()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            said,
            [
                strings(&[
                    "Preparing the folder for your agents' notes",
                    "Adding bilbo to Claude Code",
                    "Adding bilbo to Codex",
                    "Allowing Codex to run the plugin's two commands automatically",
                    "Adding bilbo to Antigravity",
                    "Scheduling the background checks",
                ]),
                vec![None, None]
            ]
            .concat()
        );
        assert_eq!(
            texts::spin_key(&Place::Keychain),
            "Saving your API key in the keychain"
        );
    }

    #[test]
    fn the_frames_last_line() {
        let m = Machine::new(Flags::default());
        let mut s = m.go(&[" ", "down", " ", "down", " ", "enter", "n", "n"]);
        closed(&mut s, &[]);
        assert_eq!(history(&s).last().map(String::as_str), Some("└  Done."));
        let mut s = m.go(&["enter", "n", "n"]);
        closed(&mut s, &strings(&["Claude Code", "Codex", "Antigravity"]));
        let every = history(&s).last().cloned().unwrap_or_default();
        assert_eq!(
            every,
            "└  Done. Start a new session in Claude Code, Codex and Antigravity to use bilbo."
        );
        assert!(every.chars().count() <= 80);
        assert!(matches!(s.hist.last(), Some(Block::End(_))));
    }

    mod after {
        use crate::console::frame::Block;
        use crate::setup::landing::{Keep, Keyed, Landing, Made, Refusal, Save, Saved, Stopped};
        use crate::setup::machine::{Flags, Machine, plain_view};
        use crate::setup::plan::{
            Case, Hands, Said, after_yes, finish, key_detail, key_line, report_case,
        };
        use crate::setup::screen::{Command, InForce, KeyDone, KeyEnd, Place, State};
        use crate::setup::view::KeyLine;

        const TYPED: [&str; 8] = ["enter", "n", "y", "down", "enter", "k", "enter", "enter"];

        fn state(
            m: &Machine,
            set: &dyn Fn(&mut crate::setup::screen::Now),
            keys: &[&str],
        ) -> State {
            let mut now = m.now(false);
            set(&mut now);
            crate::setup::machine::go(m, now, keys)
        }

        fn after(s: &State, landed: &Landing) -> Said {
            after_yes(s, landed)
        }

        fn rows(said: &Said) -> Vec<String> {
            said.blocks
                .iter()
                .flat_map(|block| block.lines(&plain_view()))
                .collect()
        }

        fn landed(row: Save, keep: Option<Keep>) -> Landing {
            match row.stop() {
                Some(row) => Landing::Stopped {
                    row,
                    key: keep.map_or(Keyed::Unkept, Keyed::Kept),
                    why: Stopped::Changed,
                },
                None => Landing::Written {
                    made: keep.map_or(Made::Untyped, Made::Typed),
                    saved: Saved::Written {
                        config: "/c".into(),
                        bytes: Vec::new(),
                        unsynced: None,
                        followed: None,
                    },
                },
            }
        }

        fn stored(m: &Machine, end: KeyEnd, place: &Place) -> State {
            m.key_end.set(end);
            state(
                m,
                &|n| {
                    n.model.providers[0].command = Command::Setup;
                    n.model.providers[0].place = place.clone();
                },
                &TYPED,
            )
        }

        #[test]
        fn what_is_said_after_the_yes_by_the_row_and_the_keys_end() {
            let m = Machine::new(Flags::default());
            let first = Keep::NotSaved(
                "security add-generic-password failed: it exited with 45".to_owned(),
            );
            let second = Keep::Unconfirmed(
                "bilbo couldn't read back the same key from your macOS keychain".to_owned(),
            );
            let tail = [
                "│  Your AI notes settings haven't changed.",
                "│  To try again, run",
                "│  bilbo setup --ask",
                "│",
            ];
            let saved = ["◆  Saved your settings in ~/.config/bilbo/config.toml", "│"];
            let maybe = "│  The key in your macOS keychain may have changed.";
            for (end, came) in [(KeyEnd::Came, true), (KeyEnd::Nothing, false)] {
                let s = stored(&m, end, &Place::Keychain);
                for (keep, head, words) in [
                    (
                        &first,
                        "▲  bilbo couldn't save your API key.",
                        "│  security add-generic-password failed: it exited with 45",
                    ),
                    (
                        &second,
                        "▲  bilbo couldn't confirm your API key was saved.",
                        "│  bilbo couldn't read back the same key from your macOS keychain",
                    ),
                ] {
                    let said = after(&s, &landed(Save::Written, Some(keep.clone())));
                    let mut expected = vec![head, words];
                    if came {
                        expected.push(maybe);
                    }
                    expected.extend(tail);
                    expected.extend(saved);
                    let expected: Vec<String> =
                        expected.iter().map(|row| (*row).to_owned()).collect();
                    assert_eq!(rows(&said), expected, "{head} {came}");
                    assert!(said.steps);
                    assert_eq!(said.exit, Some(1));
                    for row in [Save::Refused, Save::WriteFailed] {
                        let stop = after(&s, &landed(row, Some(keep.clone())));
                        let mut expected = vec![head, words];
                        if came {
                            expected.push(maybe);
                        }
                        expected.extend(tail);
                        expected.push("└  Setup stopped.");
                        let expected: Vec<String> =
                            expected.iter().map(|row| (*row).to_owned()).collect();
                        assert_eq!(rows(&stop), expected, "{row:?} {head} {came}");
                        assert!(!stop.steps);
                        assert_eq!(stop.exit, Some(2));
                        let by_hand = key_detail(&s, keep);
                        assert!(by_hand.starts_with(if head.contains("confirm") {
                            "bilbo couldn't confirm your API key was saved: "
                        } else {
                            "your API key was not saved: "
                        }));
                    }
                }
                let kept = after(&s, &landed(Save::Written, Some(Keep::Kept)));
                assert_eq!(rows(&kept), saved);
                assert_eq!(kept.exit, Some(0));
                assert_eq!(
                    key_detail(&s, &Keep::Kept),
                    "your API key is saved in your macOS keychain"
                );
            }
            let typed = stored(&m, KeyEnd::Nothing, &Place::Keychain);
            for row in [Save::Refused, Save::NoLock, Save::Changed] {
                let said = after(&typed, &landed(row, None));
                assert_eq!(rows(&said), ["└  Setup stopped."], "{row:?}");
                assert_eq!(said.exit, Some(2));
            }
            assert_eq!(key_line(&typed, None), None);
            let login = state(&m, &|_| {}, &["enter", "n", "y", "enter", "enter"]);
            for row in [
                Save::BuildRefused,
                Save::NoLock,
                Save::Changed,
                Save::Refused,
                Save::WriteFailed,
            ] {
                let said = after(&login, &landed(row, None));
                assert_eq!(rows(&said), ["└  Setup stopped."], "{row:?}");
                assert!(!said.steps);
                assert_eq!(
                    said.exit,
                    if row == Save::BuildRefused {
                        None
                    } else {
                        Some(2)
                    }
                );
                assert!(
                    !crate::setup::plan::lines(&login)
                        .iter()
                        .any(|l| l.contains("API key"))
                );
                assert_eq!(
                    crate::setup::plan::by_hand(&login, &[], &Keyed::Untyped),
                    Vec::<String>::new()
                );
                assert_eq!(
                    crate::setup::plan::by_hand(&login, &[], &Keyed::Kept(Keep::Kept)),
                    ["your API key is saved in your macOS keychain"]
                );
            }
            assert_eq!(key_line(&login, None), None);
            let keyring = stored(&m, KeyEnd::Nothing, &Place::Keyring);
            let got = rows(&after(
                &keyring,
                &landed(Save::Written, Some(first.clone())),
            ));
            assert_eq!(
                got[2],
                "│  Your login keyring may be locked or not set up yet."
            );
            let got = rows(&after(
                &keyring,
                &landed(Save::Written, Some(second.clone())),
            ));
            assert!(!got.iter().any(|row| row.contains("may be locked")));
            let s = stored(&m, KeyEnd::Nothing, &Place::Keychain);
            let unsynced = Landing::Written {
                made: Made::Typed(Keep::Kept),
                saved: Saved::Written {
                    config: "/c".into(),
                    bytes: Vec::new(),
                    unsynced: Some("fsync: no space".to_owned()),
                    followed: None,
                },
            };
            assert_eq!(
                rows(&after(&s, &unsynced)),
                [
                    "◆  Saved your settings in ~/.config/bilbo/config.toml",
                    "│",
                    "▲  Your settings are saved, but a crash could undo this change.",
                    "│  fsync: no space",
                    "│"
                ]
            );
            let same = Landing::Written {
                made: Made::Typed(Keep::Kept),
                saved: Saved::Nothing,
            };
            assert_eq!(
                rows(&after(&s, &same)),
                ["◆  No setting changed in ~/.config/bilbo/config.toml", "│"]
            );
            assert!(
                matches!(&finish(false, &["Claude Code".to_owned()]), Block::End(text) if text == "Done. Start a new session in Claude Code to use bilbo.")
            );
            assert!(
                matches!(&finish(true, &[]), Block::End(text) if text == "Setup couldn't finish.")
            );
            assert_eq!(
                key_detail(&s, &first),
                "your API key was not saved: run bilbo setup --ask once these are set"
            );
            assert_eq!(
                key_detail(&s, &second),
                "bilbo couldn't confirm your API key was saved: run bilbo setup --ask once these are set"
            );
            let _ = (KeyDone::Kept, Hands::Typed);

            let kept_lines = [
                "setup.agy.enabled = false",
                "derive.enabled = true",
                "llm.provider = \"anthropic\"",
                "llm.anthropic.via = \"api\"",
                "llm.anthropic.api.key_command = [\"one\"]",
            ];
            let lost_lines = ["setup.agy.enabled = false"];
            let head = [
                "▲  bilbo couldn't save your API key.",
                "│  security add-generic-password failed: it exited with 45",
                "│  Your AI notes settings haven't changed.",
                "│  To try again, run",
                "│  bilbo setup --ask",
                "│",
            ];
            for row in [Save::Refused, Save::WriteFailed] {
                for (keep, chosen, detail, head) in [
                    (
                        Keep::Kept,
                        &kept_lines[..],
                        "your API key is saved in your macOS keychain",
                        &[][..],
                    ),
                    (
                        Keep::NotSaved(
                            "security add-generic-password failed: it exited with 45".to_owned(),
                        ),
                        &lost_lines[..],
                        "your API key was not saved: run bilbo setup --ask once these are set",
                        &head[..],
                    ),
                ] {
                    let s = stored(&m, KeyEnd::Nothing, &Place::Keychain);
                    let reason = if row == Save::Refused {
                        "it is a symbolic link"
                    } else {
                        "the disk said no"
                    };
                    let landing = Landing::Stopped {
                        row: row.stop().expect("a stop"),
                        key: Keyed::Kept(keep),
                        why: Stopped::Refused(Refusal {
                            config: "/home/me/.config/bilbo/config.toml".into(),
                            reason: reason.to_owned(),
                            details: chosen.iter().map(|line| (*line).to_owned()).collect(),
                            toml: Vec::new(),
                        }),
                    };
                    let said = after(&s, &landing);
                    let Landing::Stopped {
                        why: Stopped::Refused(mut refusal),
                        key,
                        ..
                    } = landing
                    else {
                        panic!("{row:?}: a refusal");
                    };
                    refusal.details = crate::setup::plan::by_hand(&s, &refusal.details, &key);
                    let mut got = rows(&said);
                    got.extend(refusal.message().plain_lines());
                    let mut want: Vec<String> =
                        head.iter().map(|line| (*line).to_owned()).collect();
                    want.push("└  Setup stopped.".to_owned());
                    want.push(format!(
                        "bilbo: cannot save the answers in /home/me/.config/bilbo/config.toml: {reason}; set them by hand:"
                    ));
                    want.extend(chosen.iter().map(|line| format!("bilbo: {line}")));
                    want.push(format!("bilbo: {detail}"));
                    assert_eq!(got, want, "{row:?}");
                    assert_eq!(said.exit, Some(2));
                }
            }
        }

        #[test]
        fn the_report_says_of_the_model_what_was_written() {
            let m = Machine::new(Flags::default());
            let lost = Keep::NotSaved("the store said no".to_owned());
            let first = state(&m, &|_| {}, &TYPED);
            assert_eq!(report_case(&first, Some(&lost)), Case::Off);
            assert_eq!(
                key_line(&first, Some(&lost)),
                Some(KeyLine::Failed("the store said no".to_owned()))
            );
            assert_eq!(report_case(&first, Some(&Keep::Kept)), Case::Sends);
            assert_eq!(
                key_line(&first, Some(&Keep::Kept)),
                Some(KeyLine::Saved(Place::Keychain))
            );
            let sends = |n: &mut crate::setup::screen::Now| {
                n.model.enabled = true;
                n.model.provider = Some("anthropic".to_owned());
                n.model.all = vec!["session".to_owned()];
                n.model.in_force = InForce::Login("anthropic");
            };
            let other = state(&m, &sends, &TYPED);
            assert_eq!(report_case(&other, Some(&lost)), Case::Sends);
            let later = state(
                &m,
                &|_| {},
                &["enter", "n", "y", "down", "enter", "enter", "enter"],
            );
            assert_eq!(report_case(&later, None), Case::Later);
            assert_eq!(key_line(&later, None), Some(KeyLine::Later));
            let file = state(
                &m,
                &|n| {
                    n.model.providers[0].place = Place::File {
                        path: "/Users/you/.local/state/bilbo/keys/anthropic".into(),
                        lacks: "keyring",
                    }
                },
                &TYPED,
            );
            assert_eq!(
                key_line(&file, Some(&Keep::Kept)),
                Some(KeyLine::Saved(Place::File {
                    path: "/Users/you/.local/state/bilbo/keys/anthropic".into(),
                    lacks: "keyring"
                }))
            );
            assert_eq!(
                Hands::Typed,
                crate::setup::plan::hands(&first).expect("typed")
            );
        }
    }
}
