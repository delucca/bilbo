use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use bilbo_derive::keys::{ENABLED, IN};
use bilbo_entries::follows::Follow;
use bilbo_llm::keys::PROVIDER;
use bilbo_settings::edit::{self, Declared, Value};
use bilbo_settings::error::Error;
use bilbo_settings::key::Origin;

use super::ask::{Ai, Answers, Now, Spelled};
use super::question;
use crate::console::message::Message;
use crate::console::outcome::Failure;
use crate::console::settings::{self, FOLLOW, Group, KindKey, SETUP_NOTES, Settings};

const LIST: &str = FOLLOW.about.name;
const INLINE: &str = "it declares follow as an inline array";

pub struct Read {
    pub present: bool,
    pub bytes: Vec<u8>,
}

pub type Verify<'a> = dyn Fn(&Settings) -> Result<(), Failure> + 'a;
pub type Decide<'a> = dyn Fn(Option<&Path>, bool, &[Follow]) -> Option<PathBuf> + 'a;
pub type Vars<'a> = dyn Fn(&str) -> Option<OsString> + 'a;

pub struct Request<'a> {
    pub now: &'a Now,
    pub answers: &'a Answers,
    pub config: &'a Path,
    pub read: &'a Read,
    pub table: &'a dyn Fn(&Follow) -> String,
    pub decide: &'a Decide<'a>,
    pub verify: &'a Verify<'a>,
    pub run: &'a Vars<'a>,
    pub unit: &'a Vars<'a>,
    pub kinds: &'a [&'static KindKey],
    pub groups: &'a [&'static Group],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub config: PathBuf,
    pub reason: String,
    pub details: Vec<String>,
}

impl Refusal {
    pub fn message(&self) -> Message {
        question::refused(&self.config, &self.reason, &self.details)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saved {
    Nothing,
    Written {
        config: PathBuf,
        bytes: Vec<u8>,
        unsynced: Option<String>,
        followed: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    Changed,
    Refused(Refusal),
    Failed(Failure),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saving {
    Locking,
    Held,
    Read,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub bytes: Option<Vec<u8>>,
    pub planned: Vec<Follow>,
    pub followed: Option<PathBuf>,
    pub lines: Vec<String>,
}

struct Intent {
    keys: Vec<(&'static str, String)>,
    removals: Vec<usize>,
    additions: Vec<Follow>,
    planned: Vec<Follow>,
    touch: bool,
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
        keys.push((
            now.notes.key,
            (SETUP_NOTES.show)(&Some(chosen.canonical.clone())),
        ));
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
            if !offer.via_now {
                keys.push((offer.via_key, offer.via.clone()));
            }
            if let (Some(program), Some(tool)) = (&ai.program, &offer.tool)
                && tool.program != *program
            {
                keys.push((tool.key, (tool.show)(program)));
            }
            if let Some(names) = &ai.names
                && *names != now.ai.names
            {
                keys.push((now.ai.names_key, (IN.show)(names)));
            }
            if let (Some(command), Some(way)) = (&ai.command, &offer.command)
                && *command != way.value
            {
                keys.push((way.key, (way.show)(command)));
            }
        }
    }
    keys
}

fn empties(intent: &Intent, declared: Declared) -> bool {
    intent.touch
        && intent.planned.is_empty()
        && match declared {
            Declared::No => true,
            Declared::Tables(count) => intent.removals.len() == count,
            Declared::Otherwise => false,
        }
}

fn details(request: &Request<'_>, intent: &Intent, declared: Declared, empty: bool) -> Vec<String> {
    let now = request.now;
    let mut lines: Vec<String> = intent
        .keys
        .iter()
        .map(|(key, value)| format!("{key} = {value}"))
        .collect();
    if empty {
        lines.push(format!("{LIST} = {}", (FOLLOW.show)(&Vec::new())));
    }
    for at in intent
        .removals
        .iter()
        .filter(|_| !matches!(declared, Declared::No))
    {
        let held = &now.list[*at];
        let kind = held.kind.as_deref().unwrap_or("none");
        let path = held.path.display();
        lines.push(match declared {
            Declared::Otherwise => {
                format!("take out of the follow array the item of {path}, kind {kind}")
            }
            _ => format!("take out the [[follow]] table of {path}, kind {kind}"),
        });
    }
    if !intent.additions.is_empty() || (matches!(declared, Declared::No) && intent.touch) {
        let follows: &[Follow] = if matches!(declared, Declared::No) {
            &intent.planned
        } else {
            &intent.additions
        };
        if matches!(declared, Declared::Otherwise) {
            lines.push("add this table to its follow array:".to_owned());
            lines.extend(follows.iter().map(settings::inline_follow));
        } else if !follows.is_empty() {
            lines.push("add these lines to it:".to_owned());
            let tables: Vec<String> = follows
                .iter()
                .map(|follow| (request.table)(follow))
                .collect();
            lines.push(tables.join("\n").trim_end().to_owned());
        }
    }
    lines
}

pub fn build(request: &Request<'_>) -> Result<Built, Refusal> {
    let now = request.now;
    let Answers {
        asked: _,
        switches,
        sessions,
        folders,
        notes,
        ai,
    } = request.answers;
    let mut removals: Vec<usize> = Vec::new();
    let mut additions: Vec<Follow> = Vec::new();
    for (index, session) in sessions.iter().enumerate() {
        if session.addition() {
            additions.push(Follow {
                path: now.sessions[index].path.clone(),
                kind: Some(now.session.clone()),
            });
        }
        if session.removal() {
            removals.extend(session.places.iter().copied());
        }
    }
    removals.sort_unstable();
    removals.dedup();
    additions.extend(folders.iter().map(|folder| Follow {
        path: folder.canonical.clone(),
        kind: Some(now.markdown.clone()),
    }));
    let mut planned: Vec<Follow> = now
        .list
        .iter()
        .enumerate()
        .filter(|(at, _)| !removals.contains(at))
        .map(|(_, held)| held.clone())
        .collect();
    planned.extend(additions.iter().cloned());
    let keys = keys(now, switches, notes.as_ref(), ai.as_ref());
    let defaults = matches!(now.follow, Origin::Default) && !now.ask && !sessions.is_empty();
    let listed = !removals.is_empty() || !additions.is_empty() || defaults;
    if keys.is_empty() && !listed {
        return Ok(Built {
            bytes: None,
            planned,
            followed: None,
            lines: Vec::new(),
        });
    }
    let destination = notes
        .as_ref()
        .map(|spelled| spelled.given.clone())
        .or_else(|| now.notes.destination.clone());
    let decided = notes.is_some() || !matches!(now.notes.origin, Origin::Default);
    let follow = (request.decide)(destination.as_deref(), decided, &planned);
    let followed = follow.clone();
    if let Some(path) = follow {
        let follow = Follow {
            path,
            kind: Some(now.markdown.clone()),
        };
        additions.push(follow.clone());
        planned.push(follow);
    }
    let intent = Intent {
        keys,
        removals,
        additions,
        planned,
        touch: listed || followed.is_some(),
    };
    let refuse = |reason: String, declared: Declared| Refusal {
        config: request.config.to_path_buf(),
        reason,
        details: details(request, &intent, declared, empties(&intent, declared)),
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
            Declared::No => {
                if !intent.planned.is_empty() {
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
    let lines = details(request, &intent, declared, empty);
    Ok(Built {
        bytes: Some(bytes),
        planned: intent.planned,
        followed,
        lines,
    })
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
    save_with(request, &mut |_| {})
}

pub fn save_with(request: &Request<'_>, hook: &mut dyn FnMut(Saving)) -> Result<Saved, Stopped> {
    let built = build(request).map_err(Stopped::Refused)?;
    let Built {
        bytes,
        planned,
        followed,
        lines,
    } = built;
    let Some(bytes) = bytes else {
        return Ok(Saved::Nothing);
    };
    let config = request.config;
    let refuse = |reason: String| {
        Stopped::Refused(Refusal {
            config: config.to_path_buf(),
            reason,
            details: lines.clone(),
        })
    };
    edit::check(config).map_err(refuse)?;
    let (seen, _) = views(
        &bytes,
        config,
        request.run,
        request.unit,
        request.kinds,
        request.groups,
    )
    .map_err(|error| refuse(error.to_string()))?;
    if seen.follow.value != planned {
        return Err(refuse(format!("{LIST}: {}", edit::Failed::Changed)));
    }
    (request.verify)(&seen).map_err(Stopped::Failed)?;
    hook(Saving::Locking);
    let lock = edit::lock_file(config).map_err(|error| refuse(error.to_string()))?;
    lock.lock().map_err(|error| refuse(error.to_string()))?;
    hook(Saving::Held);
    let present = edit::check(config).map_err(refuse)?;
    let current = edit::read(config).map_err(refuse)?;
    if present != request.read.present || current != request.read.bytes {
        return Err(Stopped::Changed);
    }
    hook(Saving::Read);
    let unsynced = edit::replace(config, &bytes).map_err(|error| refuse(error.to_string()))?;
    Ok(Saved::Written {
        config: config.to_path_buf(),
        bytes,
        unsynced,
        followed,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use bilbo_entries::follows::Follow;
    use bilbo_llm::model::Way;
    use bilbo_settings::key::{Origin, quote};

    use super::{Built, Read, Refusal, Request, build, views};
    use crate::console::settings::{SETUP_AGY_ENABLED, SETUP_CLAUDE_ENABLED, SETUP_CODEX_ENABLED};
    use crate::setup::ask::{
        Ai, AiNow, Answers, CommandWay, NotesNow, Now, Offer, Session, SessionNow, Spelled,
        ToolNow, ToolWay,
    };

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
            text: String::new(),
            provider,
            way,
            via_key: if provider == "anthropic" {
                "llm.anthropic.via"
            } else {
                "llm.openai.via"
            },
            via: quote(way.word()),
            via_now: way == Way::Api,
            model_key: "llm.anthropic.model",
            model: "claude-sonnet-5-5".to_owned(),
            now: false,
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
            found: true,
            enabled: true,
            origin: Origin::Default,
        };
        Now {
            ask: false,
            root: path("/home/me/.local/share/bilbo/store"),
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
            list: vec![held(CLAUDE, "session"), held(CODEX, "session")],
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
                    offer("anthropic", Way::Tool, None),
                    offer("anthropic", Way::Api, Some("llm.anthropic.api.key_command")),
                    offer("openai", Way::Api, Some("llm.openai.api.key_command")),
                ],
                way: None,
            },
        }
    }

    fn followed(now: &mut Now) {
        now.follow = file(1);
        now.list.push(held(OWN, "markdown"));
    }

    fn sessions(taken: [bool; 2], held: [bool; 2]) -> Vec<Session> {
        let session = |index: usize, canonical: &str| Session {
            taken: taken[index],
            places: if held[index] { vec![index] } else { Vec::new() },
            canonical: path(canonical),
        };
        vec![session(0, CLAUDE), session(1, CODEX)]
    }

    fn asked() -> Answers {
        Answers {
            asked: true,
            ..Answers::default()
        }
    }

    type Asked = (Option<PathBuf>, bool, Vec<Follow>);

    enum Plans {
        Nothing,
        At(&'static str),
        Unfollowed,
    }

    struct Double {
        plans: Plans,
        asked: RefCell<Vec<Asked>>,
    }

    impl Double {
        fn new(plans: Plans) -> Double {
            Double {
                plans,
                asked: RefCell::new(Vec::new()),
            }
        }

        fn answer(
            &self,
            destination: Option<&Path>,
            decided: bool,
            list: &[Follow],
        ) -> Option<PathBuf> {
            self.asked.borrow_mut().push((
                destination.map(Path::to_path_buf),
                decided,
                list.to_vec(),
            ));
            match self.plans {
                Plans::Nothing => None,
                Plans::At(text) => Some(path(text)),
                Plans::Unfollowed => destination
                    .filter(|folder| list.iter().all(|follow| follow.path != *folder))
                    .map(Path::to_path_buf),
            }
        }
    }

    fn built_by(
        read: &str,
        now: &Now,
        answers: &Answers,
        double: &Double,
    ) -> Result<Built, Refusal> {
        let read = Read {
            present: true,
            bytes: read.as_bytes().to_vec(),
        };
        build(&Request {
            now,
            answers,
            config: Path::new("/c.toml"),
            read: &read,
            table: &crate::remember::save::table,
            decide: &|destination, decided, list| double.answer(destination, decided, list),
            verify: &|_| Ok(()),
            run: &|_| None,
            unit: &|_| None,
            kinds: &[],
            groups: &[],
        })
    }

    fn built(read: &str, now: &Now, answers: &Answers) -> Result<Built, Refusal> {
        built_by(read, now, answers, &Double::new(Plans::Unfollowed))
    }

    fn text_by(read: &str, now: &Now, answers: &Answers, double: &Double) -> String {
        let made = built_by(read, now, answers, double).expect("built");
        String::from_utf8(made.bytes.expect("bytes")).expect("utf8")
    }

    fn text(read: &str, now: &Now, answers: &Answers) -> String {
        text_by(read, now, answers, &Double::new(Plans::Unfollowed))
    }

    const OWN_TABLE: &str =
        "[[follow]]\npath = \"/home/me/.local/share/bilbo/notes\"\nkind = \"markdown\"\n";

    fn login() -> Ai {
        Ai {
            enabled: true,
            offer: Some(0),
            program: Some("/home/me/.local/bin/claude".to_owned()),
            names: Some(vec!["garden".to_owned()]),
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
            "[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = true\n\n[setup.agy]\nenabled = false\n\n[setup]\nnotes = \"/home/me/.local/share/bilbo/notes\"\n\n[derive]\nenabled = true\nin = [\"garden\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"tool\"\n\n[llm.anthropic.tool]\nprogram = '/home/me/.local/bin/claude'\n"
        );
        let api = Answers {
            ai: Some(Ai {
                enabled: true,
                offer: Some(1),
                program: None,
                names: None,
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
        now.ai.names = vec!["garden".to_owned(), "shed".to_owned()];
        now.ai.names_set = true;
        let answers = Answers {
            switches: vec![("setup.claude.enabled", true)],
            ai: Some(Ai {
                enabled: true,
                offer: Some(1),
                program: None,
                names: Some(vec!["garden".to_owned(), "shed".to_owned()]),
                command: None,
            }),
            ..asked()
        };
        let after = text_by(read, &now, &answers, &Double::new(Plans::Nothing));
        assert_eq!(
            after,
            "# mine\n[llm]\nprovider = 'anthropic' # why\n\n[derive]\n# names\nin = [\n  'garden', # one\n  \"shed\", # two\n]\nenabled = true\n\n[setup.claude]\nenabled = true\n"
        );
    }

    #[test]
    fn an_answer_equal_to_what_is_in_force_writes_nothing() {
        let read = "# mine\n[derive]\n# why\nin = [\n  'garden', # one\n  \"shed\",\n]\nenabled = true\n[llm]\nprovider = \"anthropic\"\n";
        let mut now = now();
        followed(&mut now);
        now.ask = true;
        now.ai.enabled = true;
        now.ai.undecided = false;
        now.ai.provider = "anthropic".to_owned();
        now.ai.offers[1].via_now = true;
        now.ai.names = vec!["garden".to_owned(), "shed".to_owned()];
        now.ai.names_set = true;
        let same = Ai {
            enabled: true,
            offer: Some(1),
            program: None,
            names: Some(vec!["garden".to_owned(), "shed".to_owned()]),
            command: None,
        };
        let answers = Answers {
            ai: Some(same.clone()),
            ..asked()
        };
        assert_eq!(built(read, &now, &answers).expect("built").bytes, None);
        let more = Answers {
            ai: Some(Ai {
                names: Some(vec![
                    "garden".to_owned(),
                    "shed".to_owned(),
                    "yard".to_owned(),
                ]),
                ..same
            }),
            ..asked()
        };
        let after = text(read, &now, &more);
        assert_eq!(
            after,
            read.replace(
                "[\n  'garden', # one\n  \"shed\",\n]",
                "[\"garden\", \"shed\", \"yard\"]"
            )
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
            sessions: sessions([true, true], [true, true]),
            folders: vec![spelled("/home/me/vault")],
            ..asked()
        };
        let after = text("", &now, &both);
        assert_eq!(
            after,
            "[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/home/me/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/home/me/vault\"\nkind = \"markdown\"\n"
        );
        let none = Answers {
            sessions: sessions([false, false], [true, true]),
            folders: vec![spelled("/home/me/vault")],
            ..asked()
        };
        let after = text("", &now, &none);
        assert_eq!(tables(&after), 1);
        assert!(after.contains("vault"));
        let mut own = now.clone();
        own.notes.destination = Some(path(OWN));
        let only = Answers {
            sessions: sessions([false, false], [true, true]),
            ..asked()
        };
        let after = text("", &own, &only);
        assert_eq!(after, OWN_TABLE);
        let mut asking = own.clone();
        asking.ask = true;
        let kept = Answers {
            sessions: sessions([true, true], [true, true]),
            ..asked()
        };
        assert_eq!(built("", &asking, &kept).expect("built").bytes, None);
        let more = Answers {
            sessions: sessions([true, true], [true, true]),
            switches: vec![("setup.agy.enabled", false)],
            ..asked()
        };
        let after = text("", &asking, &more);
        assert_eq!(tables(&after), 3);
        let silent = Answers {
            sessions: sessions([true, true], [true, true]),
            ..asked()
        };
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
            sessions: vec![
                Session {
                    taken: true,
                    places: vec![1],
                    canonical: path(CLAUDE),
                },
                Session {
                    taken: false,
                    places: vec![2],
                    canonical: path(CODEX),
                },
            ],
            folders: vec![spelled("/home/me/vault")],
            ..asked()
        };
        assert_eq!(
            text(read, &now, &answers),
            "# top\n[store]\nseal_at = 1\n\n[[follow]]\npath = \"/home/me/shed\"\nkind = \"markdown\"\n\n[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n\n# the codex one\n\n[[follow]]\npath = \"/home/me/vault\"\nkind = \"markdown\"\n"
        );
        {
            let read_apart = "# top\n[store]\nseal_at = 1\n\n[[follow]]\npath = \"/home/me/shed\"\nkind = \"markdown\"\n\n[[follow]]\npath = '/home/me/claude-link'\nkind = 'session'\n\n# the codex one\n[[follow]]\npath = \"/home/me/.codex/sessions\"\nkind = \"session\"\n";
            let session = |place: usize, canonical: &str| Session {
                taken: false,
                places: vec![place],
                canonical: path(canonical),
            };
            let mut apart = now.clone();
            apart.list[1] = held("/home/me/claude-link", "session");
            let answers = Answers {
                sessions: vec![session(1, CLAUDE), session(2, CODEX)],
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
            folders: vec![spelled("/home/me/vault")],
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
            folders: vec![spelled("/home/me/vault")],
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
            sessions: sessions([true, false], [true, true]),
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
            sessions: sessions([false, false], [true, true]),
            ..asked()
        };
        assert!(text("", &now, &none).contains("follow = []"));
        let mut only = now.clone();
        only.follow = file(1);
        only.list = vec![held(CLAUDE, "session")];
        only.ask = true;
        let read = "[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n";
        let last = Answers {
            sessions: vec![Session {
                taken: false,
                places: vec![0],
                canonical: path(CLAUDE),
            }],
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
    fn the_notes_folders_follow_rides_with_any_save() {
        let read = "[[follow]]\npath = \"/home/me/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/home/me/.codex/sessions\"\nkind = \"session\"\n";
        let mut now = now();
        now.follow = file(1);
        let answers = Answers {
            switches: vec![("setup.agy.enabled", false)],
            sessions: sessions([true, false], [true, true]),
            ..asked()
        };
        let plans = Double::new(Plans::At("/home/me/other-notes"));
        let after = text_by(read, &now, &answers, &plans);
        assert!(
            after.ends_with("[[follow]]\npath = \"/home/me/other-notes\"\nkind = \"markdown\"\n"),
            "{after}"
        );
        assert!(!after.contains(".codex"), "{after}");
        assert_eq!(
            *plans.asked.borrow(),
            [(
                Some(path(OWN)),
                false,
                vec![Follow {
                    path: path(CLAUDE),
                    kind: Some("session".to_owned())
                }]
            )]
        );
        let none = Double::new(Plans::Nothing);
        let after = text_by(read, &now, &answers, &none);
        assert!(!after.contains("bilbo/notes"));
        assert!(
            built_by(read, &now, &answers, &none)
                .expect("built")
                .bytes
                .is_some()
        );

        let mut asking = now.clone();
        asking.ask = true;
        let kept = Answers {
            sessions: sessions([true, true], [true, true]),
            ..asked()
        };
        let plans = Double::new(Plans::At(OWN));
        let made = built_by(read, &asking, &kept, &plans).expect("built");
        assert_eq!(made.bytes, None);
        assert!(plans.asked.borrow().is_empty());
        let inline = "follow = [{ path = \"/home/me/.claude/projects\", kind = \"session\" }]\n";
        let made = built_by(inline, &asking, &kept, &plans).expect("no refusal");
        assert_eq!(made.bytes, None);
        assert!(plans.asked.borrow().is_empty());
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
        let answers = Answers {
            switches: vec![("setup.agy.enabled", false)],
            ..asked()
        };
        let made = built(read, &now, &answers).expect("built");
        assert!(made.bytes.is_some());
        assert_eq!(made.followed, Some(path(OWN)));

        let made = built_by(read, &now, &answers, &Double::new(Plans::Nothing)).expect("built");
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
            sessions: sessions([true, false], [true, true]),
            folders: vec![spelled("/home/me/vault")],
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
        let mut fresh = now.clone();
        fresh.follow = Origin::Default;
        let ends_empty = Answers {
            sessions: sessions([false, false], [true, true]),
            ..asked()
        };
        assert_eq!(
            built("", &fresh, &ends_empty).expect("built").lines,
            ["follow = []"]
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
}
