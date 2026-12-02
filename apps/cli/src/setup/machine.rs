use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::draw;
use super::folders::Listing;
use super::screen::{
    Command, Decided, InForce, Input, Job, KeyEnd, Linked, Looks, ModelNow, Now, Place, Probed,
    Provider, Scheduler, State, Suggested, Table, ToolNow, start, step,
};
use crate::console::keys::Key;
use crate::console::view::View;

pub const HOME: &str = "/Users/you";
const DIRS: [&str; 19] = [
    "Desktop",
    "Developer",
    "Developer/garden",
    "Developer/shed",
    "Developer/website",
    "Documents",
    "Documents/vault",
    "Downloads",
    "Field Notes",
    "Field Trips",
    "Library",
    "Library/Mobile Documents",
    "Music",
    "Notes",
    "Pictures",
    "vault",
    "work",
    "work/notes",
    "work/site",
];
const HIDDEN: [&str; 2] = [".config", ".local"];
const GUARDED: [(&str, &str); 5] = [
    ("/Users/you/Documents", "~/Documents"),
    ("/Users/you/Desktop", "~/Desktop"),
    ("/Users/you/Downloads", "~/Downloads"),
    ("/Users/you/Library/Mobile Documents", "iCloud Drive"),
    ("/Volumes", "/Volumes"),
];

#[derive(Debug, Clone, Copy, Default)]
pub struct Flags {
    pub missing: bool,
    pub no_folders: bool,
}

pub struct Machine {
    pub flags: Flags,
    pub key_end: Cell<KeyEnd>,
    pub key_ends: RefCell<BTreeMap<String, KeyEnd>>,
    pub asked_probe: Cell<usize>,
    pub probed: RefCell<Vec<PathBuf>>,
    pub probes: RefCell<BTreeMap<PathBuf, Probed>>,
    pub links: RefCell<BTreeMap<PathBuf, PathBuf>>,
    pub suggestions: RefCell<Option<Vec<Suggested>>>,
    pub strict: Cell<bool>,
    pub key_asked: Cell<usize>,
    pub links_asked: Cell<usize>,
    pub links_log: RefCell<Vec<PathBuf>>,
    pub links_failed: RefCell<Vec<PathBuf>>,
}

impl Machine {
    pub fn new(flags: Flags) -> Machine {
        Machine {
            flags,
            key_end: Cell::new(KeyEnd::Nothing),
            key_ends: RefCell::new(BTreeMap::new()),
            asked_probe: Cell::new(0),
            probed: RefCell::new(Vec::new()),
            probes: RefCell::new(BTreeMap::new()),
            links: RefCell::new(BTreeMap::new()),
            suggestions: RefCell::new(None),
            strict: Cell::new(false),
            key_asked: Cell::new(0),
            links_asked: Cell::new(0),
            links_log: RefCell::new(Vec::new()),
            links_failed: RefCell::new(Vec::new()),
        }
    }

    pub fn dirs(&self) -> BTreeSet<PathBuf> {
        let gone = ["vault", "Notes"];
        DIRS.iter()
            .chain(HIDDEN.iter())
            .filter(|d| !(self.flags.no_folders && gone.contains(d)))
            .map(|d| PathBuf::from(format!("{HOME}/{d}")))
            .collect()
    }

    pub fn files(&self) -> BTreeSet<PathBuf> {
        if self.flags.no_folders {
            BTreeSet::new()
        } else {
            BTreeSet::from([PathBuf::from(format!("{HOME}/Notes/todo.md"))])
        }
    }

    pub fn listing(&self, folder: &Path) -> Listing {
        let mut names: Vec<String> = self
            .dirs()
            .iter()
            .filter(|dir| dir.parent() == Some(folder) && self.kept_out(dir).is_none())
            .filter_map(|dir| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        names.sort();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        Listing::under(folder, &names, false)
    }

    pub fn now(&self, ask: bool) -> Now {
        let word = |w: &'static str, sessions: Option<&str>| ToolNow {
            word: w,
            found: !(self.flags.missing && w == "agy"),
            enabled: true,
            switch: Decided::Undecided,
            sessions: sessions.map(PathBuf::from),
        };
        Now {
            ask,
            home: PathBuf::from(HOME),
            config: PathBuf::from("/Users/you/.config/bilbo/config.toml"),
            root: PathBuf::from("/Users/you/.local/share/bilbo"),
            root_id: PathBuf::from("/Users/you/.local/share/bilbo"),
            default_notes: PathBuf::from("/Users/you/.local/share/bilbo/notes"),
            notes: Some(PathBuf::from("/Users/you/.local/share/bilbo/notes")),
            session: "session".to_owned(),
            markdown: "markdown".to_owned(),
            tools: vec![
                word("claude", Some("/Users/you/.claude/projects")),
                word("codex", Some("/Users/you/.codex/sessions")),
                word("agy", Some("/Users/you/.gemini/antigravity-cli/brain")),
            ],
            declares: false,
            tables: Vec::<Table>::new(),
            model: ModelNow {
                undecided: true,
                variable: None,
                enabled: false,
                provider: None,
                all: Vec::new(),
                names: Vec::new(),
                not_in: Vec::new(),
                login_found: true,
                in_force: InForce::Nothing,
                providers: vec![
                    Provider {
                        word: "anthropic",
                        model: "claude-sonnet-5-5".to_owned(),
                        command: Command::Empty,
                        place: Place::Keychain,
                    },
                    Provider {
                        word: "openai",
                        model: "gpt-6.1-sol".to_owned(),
                        command: Command::Empty,
                        place: Place::Keychain,
                    },
                ],
            },
            refresh: 10,
            derive: 30,
            scheduler: Scheduler::Found,
            most: 5,
            names: 2000,
            suggested: true,
        }
    }
}

impl Looks for Machine {
    fn kept_out(&self, path: &Path) -> Option<String> {
        let low = path.to_string_lossy().to_lowercase();
        GUARDED.iter().find_map(|(place, name)| {
            let place = place.to_lowercase();
            (low == place || low.starts_with(&format!("{place}/"))).then(|| (*name).to_owned())
        })
    }

    fn link(&self, path: &Path) -> Linked {
        self.links_asked.set(self.links_asked.get() + 1);
        self.links_log.borrow_mut().push(path.to_path_buf());
        if self
            .links_failed
            .borrow()
            .iter()
            .any(|failed| failed == path)
        {
            return Linked::Unknown;
        }
        self.links
            .borrow()
            .get(path)
            .cloned()
            .map_or(Linked::No, Linked::To)
    }

    fn probe(&self, path: &Path) -> Probed {
        assert!(
            !self.strict.get(),
            "the disk was asked about {}",
            path.display()
        );
        self.asked_probe.set(self.asked_probe.get() + 1);
        self.probed.borrow_mut().push(path.to_path_buf());
        if let Some(answer) = self.probes.borrow().get(path) {
            return answer.clone();
        }
        if self.dirs().contains(path) {
            Probed::Folder(path.to_path_buf())
        } else if self.files().contains(path) {
            Probed::File(path.parent().map(Path::to_path_buf).unwrap_or_default())
        } else {
            Probed::Nothing
        }
    }

    fn canonical(&self, path: &Path) -> PathBuf {
        path.to_path_buf()
    }

    fn found(&self) -> Vec<Suggested> {
        if let Some(own) = self.suggestions.borrow().clone() {
            return own;
        }
        if self.flags.no_folders {
            return Vec::new();
        }
        vec![
            Suggested {
                path: PathBuf::from(format!("{HOME}/Documents/vault")),
                hint: Some("Obsidian vault".to_owned()),
            },
            Suggested {
                path: PathBuf::from(format!("{HOME}/vault")),
                hint: Some("Obsidian vault".to_owned()),
            },
            Suggested {
                path: PathBuf::from(format!("{HOME}/Notes")),
                hint: None,
            },
        ]
    }
}

impl Machine {
    pub fn key_end(&self, provider: &str) -> KeyEnd {
        self.key_asked.set(self.key_asked.get() + 1);
        self.key_ends
            .borrow()
            .get(provider)
            .copied()
            .unwrap_or_else(|| self.key_end.get())
    }
}

pub fn keys_of(part: &str) -> Vec<Key> {
    match part {
        "up" => vec![Key::Up],
        "down" => vec![Key::Down],
        "left" => vec![Key::Left],
        "right" => vec![Key::Right],
        "enter" => vec![Key::Enter],
        "backspace" => vec![Key::Backspace],
        "esc" => vec![Key::Esc],
        "ctrl-c" => vec![Key::CtrlC],
        "ctrl-d" => vec![Key::CtrlD],
        "tab" => vec![Key::Tab],
        text => text.chars().map(Key::Char).collect(),
    }
}

pub fn feed(s: State, looks: &Machine, input: Input) -> State {
    let (next, request) = step(s, looks, input);
    settle(next, looks, request)
}

pub fn settle(mut s: State, looks: &Machine, request: Option<PathBuf>) -> State {
    if let Some(folder) = request {
        let listing = looks.listing(&folder);
        s = step(s, looks, Input::Listing(folder, listing)).0;
    }
    match s.job.take() {
        Some(Job::Probe(id, path)) => {
            let answer = match looks.link(&path) {
                Linked::Unknown => Probed::Unreadable,
                Linked::To(target) => {
                    match super::folders::leads_into_guard(&|at| looks.kept_out(at), &path, &target)
                    {
                        Some(place) => Probed::Guarded(place),
                        None => looks.probe(&path),
                    }
                }
                Linked::No => looks.probe(&path),
            };
            s = step(s, looks, Input::Probed(id, path, answer)).0;
        }
        Some(Job::Key(id, provider)) => {
            let end = looks.key_end(&provider);
            s = step(s, looks, Input::Keyed(id, provider, end)).0;
        }
        None => {}
    }
    s
}

pub fn go(looks: &Machine, now: Now, parts: &[&str]) -> State {
    let mut s = start(Arc::new(now), looks);
    for part in parts {
        for key in keys_of(part) {
            s = feed(s, looks, Input::Key(key));
        }
    }
    s
}

pub fn plain_view() -> View {
    View {
        terminal: true,
        human: true,
        paint: false,
        unicode: true,
        columns: 80,
        home: None,
    }
}

pub fn whole(s: &State) -> Vec<String> {
    let frame = draw::render(s, &plain_view());
    let mut rows = frame.open.clone();
    if let Some(cursor) = &frame.cursor {
        let row = &rows[cursor.row];
        let at = cursor.before.chars().count();
        let head: String = row.chars().take(at).collect();
        let rest: String = row.chars().skip(at).collect();
        rows[cursor.row] = format!("{head}▏{rest}");
    }
    rows
}

pub fn history(s: &State) -> Vec<String> {
    draw::render(s, &plain_view())
        .history
        .into_iter()
        .flatten()
        .collect()
}

pub fn lines(text: &str) -> Vec<String> {
    text.trim_matches('\n')
        .split('\n')
        .map(str::to_owned)
        .collect()
}

pub fn opened(s: &State) -> Vec<String> {
    let rows = whole(s);
    let ask = super::screen::ask_of(s);
    let at = rows
        .iter()
        .position(|row| {
            (row.starts_with("◈  ") || row.starts_with("▲  "))
                && row[5..].ends_with(&ask)
                && row.chars().skip(3).collect::<String>() == ask
        })
        .expect("the open question");
    rows[at..].to_vec()
}

pub fn since(s: &State, first: &str) -> Vec<String> {
    let done = history(s);
    let at = done.iter().rposition(|row| row == first).expect("the line");
    done[at..].iter().cloned().chain(whole(s)).collect()
}

impl Machine {
    pub fn go(&self, parts: &[&str]) -> State {
        go(self, self.now(false), parts)
    }

    pub fn to_list(&self, parts: &[&str]) -> State {
        let mut all = vec!["enter", "y"];
        all.extend_from_slice(parts);
        self.go(&all)
    }

    pub fn to_add(&self, parts: &[&str]) -> State {
        let mut all = vec!["enter", "y", "down", "down"];
        all.extend_from_slice(parts);
        self.go(&all)
    }

    pub fn to_key(&self, provider: &str, parts: &[&str]) -> State {
        let mut all = vec!["enter", "n", "y", provider, "enter"];
        all.extend_from_slice(parts);
        self.go(&all)
    }
}

pub fn closed(s: &mut State, tools: &[String]) {
    use super::landing::{Landing, Made, Saved};
    let landed = Landing::Written {
        made: Made::Untyped,
        saved: Saved::Written {
            config: s.now.config.clone(),
            bytes: Vec::new(),
            unsynced: None,
            followed: None,
        },
    };
    let said = super::plan::after_yes(s, &landed);
    s.hist.extend(said.blocks);
    s.hist.push(super::plan::finish(false, tools));
}
