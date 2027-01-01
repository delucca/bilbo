mod agy;
mod claude;
mod codex;
mod dialect;
mod json;
mod packed;
mod render;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::files::{Files, Node};
use crate::kind::{Claim, Claims, Kind, Proposal, Refusal};
use crate::reader::{Passage, Reader};
use bilbo_settings::file::File;
use bilbo_settings::key::{About, Default, Key, Source};
use bilbo_settings::size;
use bilbo_store::id::Id;

use crate::session::dialect::Dialect;
use crate::session::json::Value;

const NAME: &str = "session";

/// What this kind renders: the passages, the preface and the entry's labels; changes with any change to that.
pub const RENDER: &str = "3";

pub const UNPACK_FLOOR: Key<usize> = Key {
    about: About {
        name: "session.unpack_floor",
        variable: Some("BILBO_SESSION_UNPACK_FLOOR"),
        default: Default::Toml(r#""128 MiB""#),
        allowed: "between 8 MiB and 2 GiB",
        doc: "The count a packed session file may always unpack to, whatever it takes on disk: its bytes, plus what keeping each line holds. A run holds about twice this to keep such a file, so lower it where memory is short.",
    },
    parse: |value| {
        size::read(value)
            .filter(|bytes| (8 * size::MIB..=2 * size::GIB).contains(bytes))
            .and_then(|bytes| usize::try_from(bytes).ok())
            .ok_or_else(|| value.refuse())
    },
    show: |bytes| size::show(u64::try_from(*bytes).unwrap_or(u64::MAX)),
};

pub const UNPACK_RATIO: Key<usize> = Key {
    about: About {
        name: "session.unpack_ratio",
        variable: Some("BILBO_SESSION_UNPACK_RATIO"),
        default: Default::Toml("256"),
        allowed: "a whole number from 64 to 4096",
        doc: "How many times its size on disk a packed session file may unpack to, counted the same way, when that is more than session.unpack_floor. A session packs to a few tens of times less.",
    },
    parse: |value| {
        value
            .integer()
            .and_then(|ratio| usize::try_from(ratio).ok())
            .filter(|ratio| (64..=4096).contains(ratio))
            .ok_or_else(|| value.refuse())
    },
    show: ToString::to_string,
};

pub const UNPACK_WINDOW: Key<usize> = Key {
    about: About {
        name: "session.unpack_window",
        variable: Some("BILBO_SESSION_UNPACK_WINDOW"),
        default: Default::Toml(r#""128 MiB""#),
        allowed: "a power of two between 8 MiB and 2 GiB",
        doc: "The largest window a packed session file may ask the unpacker to hold, whatever session.unpack_floor and session.unpack_ratio allow: a file that asks for more is refused. By default zstd itself refuses more than 128 MiB.",
    },
    parse: |value| {
        size::read(value)
            .filter(|bytes| (8 * size::MIB..=2 * size::GIB).contains(bytes))
            .filter(|bytes| bytes.is_power_of_two())
            .and_then(|bytes| usize::try_from(bytes).ok())
            .ok_or_else(|| value.refuse())
    },
    show: |bytes| size::show(u64::try_from(*bytes).unwrap_or(u64::MAX)),
};

pub const WIDE_FIELDS: Key<usize> = Key {
    about: About {
        name: "session.wide_fields",
        variable: Some("BILBO_SESSION_WIDE_FIELDS"),
        default: Default::Toml("32"),
        allowed: "a whole number from 1 to 4096",
        doc: "The fields a JSON object of a session record may hold before bilbo looks each key up in a table instead of comparing it with every field read so far. It changes no passage: only how fast a record with many fields is read.",
    },
    parse: |value| {
        value
            .integer()
            .and_then(|fields| usize::try_from(fields).ok())
            .filter(|fields| (1..=4096).contains(fields))
            .ok_or_else(|| value.refuse())
    },
    show: ToString::to_string,
};

#[derive(Debug, Clone, Copy)]
pub struct Session {
    unpack_floor: u64,
    unpack_ratio: u64,
    unpack_window: u32,
    wide_fields: usize,
}

impl Session {
    pub fn new(
        unpack_floor: usize,
        unpack_ratio: usize,
        unpack_window: usize,
        wide_fields: usize,
    ) -> Self {
        Self {
            unpack_floor: u64::try_from(unpack_floor).unwrap_or(u64::MAX),
            unpack_ratio: u64::try_from(unpack_ratio).unwrap_or(u64::MAX),
            unpack_window: unpack_window.checked_ilog2().unwrap_or(0),
            wide_fields,
        }
    }
}

impl std::default::Default for Session {
    fn default() -> Self {
        let file = File::default();
        let source = Source {
            var: &|_| None,
            file: &file,
        };
        let floor = UNPACK_FLOOR
            .resolve(&source)
            .expect("the default is a literal its key's unit test parses");
        let ratio = UNPACK_RATIO
            .resolve(&source)
            .expect("the default is a literal its key's unit test parses");
        let window = UNPACK_WINDOW
            .resolve(&source)
            .expect("the default is a literal its key's unit test parses");
        let wide = WIDE_FIELDS
            .resolve(&source)
            .expect("the default is a literal its key's unit test parses");
        Self::new(floor.value, ratio.value, window.value, wide.value)
    }
}

impl Reader for Session {
    fn kind(&self) -> &'static str {
        NAME
    }

    fn passages(&self, records: &[&[u8]]) -> Vec<Passage> {
        match dialect::sniff(records.iter().copied(), self.wide_fields) {
            Some(Dialect::ClaudeCode | Dialect::Cursor) => {
                claude::read::passages(records, self.wide_fields)
            }
            Some(Dialect::Codex) => codex::read::passages(records, self.wide_fields),
            Some(Dialect::Agy) => agy::read::passages(records, self.wide_fields),
            None => Vec::new(),
        }
    }

    fn appends_only(&self) -> bool {
        true
    }

    fn entry_labels(&self, records: &[&[u8]]) -> Vec<String> {
        match dialect::sniff(records.iter().copied(), self.wide_fields) {
            Some(Dialect::ClaudeCode | Dialect::Cursor) => {
                claude::read::labels(records, self.wide_fields)
            }
            Some(Dialect::Codex) => codex::read::labels(records, self.wide_fields),
            Some(Dialect::Agy) | None => Vec::new(),
        }
    }

    fn preface(&self, records: &[&[u8]]) -> Option<String> {
        let started = records
            .iter()
            .filter_map(|record| json::parse(record, self.wide_fields).filter(Value::is_dict))
            .find_map(|record| {
                let stamp = if agy::dialect(&record).is_some() {
                    agy::CREATED_AT
                } else {
                    "timestamp"
                };
                render::time(record.get(stamp))
            });
        Some(match started {
            Some(time) => format!("Session started {} UTC:", render::minute(time)),
            None => "Session date unknown:".to_owned(),
        })
    }
}

impl Kind for Session {
    fn name(&self) -> &'static str {
        NAME
    }

    fn claims(&self, files: &dyn Files, target: &Path) -> Claims {
        let mut walk = Walk::default();
        match files.node(target) {
            Ok(Node::File) => walk.file(target),
            Ok(Node::Folder) => {
                if let Some(conversation) = agy::conversation_on_path(target) {
                    walk.conversation(files, conversation);
                }
                let below = target.ancestors().any(claude::is_subagents);
                walk.folder(files, target, below);
            }
            Ok(Node::Other) => {}
            Err(error) => walk.gone(files, target, &error),
        }
        walk.finish(files)
    }

    fn split(&self, bytes: &[u8]) -> Result<Vec<usize>, Refusal> {
        let complete = bytes
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map_or(0, |last| last + 1);
        if let Err(error) = std::str::from_utf8(&bytes[..complete]) {
            return Err(Refusal(format!("not UTF-8 (byte {})", error.valid_up_to())));
        }
        let lines = || bytes[..complete].split_inclusive(|&byte| byte == b'\n');
        if complete > 0 && dialect::sniff(lines(), self.wide_fields).is_none() {
            return Err(Refusal(
                "no line is a Claude Code, Codex or Cursor record".to_owned(),
            ));
        }
        Ok(lines()
            .scan(0, |end, line| {
                *end += line.len();
                Some(*end)
            })
            .collect())
    }

    fn unpack(&self, file: &Path, bytes: Vec<u8>) -> Result<Vec<u8>, Refusal> {
        if packed::plain(file).is_some() {
            packed::unpack(
                &bytes,
                packed::bound(bytes.len(), self.unpack_floor, self.unpack_ratio),
                self.unpack_window,
            )
        } else {
            Ok(bytes)
        }
    }

    fn gives_id(&self) -> bool {
        false
    }

    fn propose(
        &self,
        claim: &Claim,
        _bytes: &[u8],
        kept: &dyn Fn(&Path) -> Option<Id>,
    ) -> Proposal {
        Proposal {
            id: None,
            id_label: claim.belongs_to().and_then(kept),
        }
    }
}

enum Slot {
    Session(Claim),
    Subagent(Claim),
    Agy(Claim, PathBuf),
}

#[derive(Default)]
struct Walk {
    slots: Vec<Slot>,
    seen: HashSet<PathBuf>,
    refused: Vec<(PathBuf, String)>,
}

fn is_gone(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
    )
}

impl Walk {
    fn file(&mut self, path: &Path) {
        if let Some(conversation) = agy::conversation_of(path) {
            return self.transcript(path, conversation);
        }
        let label = packed::plain(path).unwrap_or_else(|| path.to_path_buf());
        let session = claude::session_of(&label);
        if !(session.is_some() || is_session_name(&label)) || !self.seen.insert(label.clone()) {
            return;
        }
        let claim = Claim::file(label.clone()).or(packed::beside(&label));
        self.slots.push(match session {
            Some(session) => {
                let packed = packed::beside(&session);
                Slot::Subagent(claim.belonging_to(session).owner_or(packed))
            }
            None => Slot::Session(claim),
        });
    }

    fn transcript(&mut self, path: &Path, conversation: &Path) {
        if self.seen.insert(path.to_path_buf()) {
            self.slots.push(Slot::Agy(
                Claim::file(path.to_path_buf()),
                conversation.to_path_buf(),
            ));
        }
    }

    fn asked<T>(&mut self, path: &Path, answer: std::io::Result<T>) -> Option<T> {
        match answer {
            Ok(found) => Some(found),
            Err(error) => {
                if !is_gone(&error) {
                    self.refuse(path, &error);
                }
                None
            }
        }
    }

    fn looked(&mut self, files: &dyn Files, path: &Path) -> Option<Node> {
        self.asked(path, files.node(path))
    }

    fn listed(&mut self, files: &dyn Files, folder: &Path) -> Option<Vec<OsString>> {
        self.asked(folder, files.list(folder))
    }

    fn conversation(&mut self, files: &dyn Files, conversation: &Path) {
        let logs = conversation.join(agy::SYSTEM).join(agy::LOGS);
        let transcript = agy::transcript_of(conversation);
        for (path, wanted) in [
            (conversation.join(agy::SYSTEM), Node::Folder),
            (logs, Node::Folder),
            (transcript.clone(), Node::File),
        ] {
            if self.looked(files, &path) != Some(wanted) {
                return;
            }
        }
        self.transcript(&transcript, conversation);
    }

    fn links(&mut self, files: &dyn Files, group: &Path) -> HashMap<String, PathBuf> {
        let mut links = HashMap::new();
        for name in self.listed(files, group).unwrap_or_default() {
            let folder = group.join(&name);
            let system = folder.join(agy::SYSTEM);
            let subagents = system.join(agy::SUBAGENTS);
            if !agy::is_conversation(&folder)
                || [&folder, &system, &subagents]
                    .into_iter()
                    .any(|path| self.looked(files, path) != Some(Node::Folder))
            {
                continue;
            }
            for marker in self.listed(files, &subagents).unwrap_or_default() {
                if let Some(child) = agy::child(&marker)
                    && self.looked(files, &subagents.join(&marker)) == Some(Node::File)
                {
                    links.entry(child).or_insert_with(|| folder.clone());
                }
            }
        }
        links
    }

    fn finish(mut self, files: &dyn Files) -> Claims {
        let mut groups: Vec<(PathBuf, HashMap<String, PathBuf>)> = Vec::new();
        let conversations: Vec<PathBuf> = self
            .slots
            .iter()
            .filter_map(|slot| match slot {
                Slot::Agy(_, conversation) => Some(conversation.clone()),
                _ => None,
            })
            .collect();
        for conversation in &conversations {
            let Some(group) = conversation.parent() else {
                continue;
            };
            if !groups.iter().any(|(held, _)| held == group) {
                let links = self.links(files, group);
                groups.push((group.to_path_buf(), links));
            }
        }
        let mut sessions = Vec::new();
        let mut subagents = Vec::new();
        for slot in std::mem::take(&mut self.slots) {
            match slot {
                Slot::Session(claim) => sessions.push(claim),
                Slot::Subagent(claim) => subagents.push(claim),
                Slot::Agy(claim, conversation) => {
                    let links = conversation
                        .parent()
                        .and_then(|group| groups.iter().find(|(held, _)| held == group))
                        .map(|(_, links)| links);
                    match links.and_then(|links| Some((links, top(links, &conversation)?))) {
                        Some((links, top)) => {
                            let claim = claim.belonging_to(agy::transcript_of(&top));
                            subagents.push(
                                above(links, &conversation).fold(claim, |claim, held| {
                                    claim.owner_or(agy::transcript_of(held))
                                }),
                            );
                        }
                        None => sessions.push(claim),
                    }
                }
            }
        }
        sessions.append(&mut subagents);
        Claims {
            entries: sessions,
            refused: self.refused,
        }
    }

    fn gone(&mut self, files: &dyn Files, path: &Path, error: &std::io::Error) {
        if error.kind() == std::io::ErrorKind::NotFound {
            let label = packed::plain(path).unwrap_or_else(|| path.to_path_buf());
            let other = packed::sibling(path);
            if (claude::session_of(&label).is_some() || is_session_name(&label))
                && matches!(files.node(&other), Ok(Node::File))
            {
                return self.file(&other);
            }
        }
        self.refuse(path, error);
    }

    fn folder(&mut self, files: &dyn Files, folder: &Path, below_subagents: bool) {
        let names = match files.list(folder) {
            Ok(names) => names,
            Err(error) => return self.refuse(folder, &error),
        };
        if agy::is_conversation(folder) && names.iter().any(|name| name == agy::SYSTEM) {
            self.conversation(files, folder);
        }
        for name in names {
            let bytes = name.as_encoded_bytes();
            if bytes.first() == Some(&b'.')
                || (!below_subagents && claude::SKIPPED.iter().any(|skip| skip.as_bytes() == bytes))
            {
                continue;
            }
            let path = folder.join(&name);
            match files.node(&path) {
                Ok(Node::File) => self.file(&path),
                Ok(Node::Folder) => {
                    let below = below_subagents || claude::is_subagents(&path);
                    self.folder(files, &path, below);
                }
                Ok(Node::Other) => {}
                Err(error) => self.gone(files, &path, &error),
            }
        }
    }

    fn refuse(&mut self, path: &Path, error: &std::io::Error) {
        self.refused.push((
            path.to_path_buf(),
            format!("cannot read: {}", bilbo_settings::fault::words(error)),
        ));
    }
}

fn top(links: &HashMap<String, PathBuf>, conversation: &Path) -> Option<PathBuf> {
    let mut at = agy::id_of(conversation)?;
    let mut passed = vec![at.clone()];
    let mut top = conversation;
    while let Some(parent) = links.get(&at) {
        at = agy::id_of(parent)?;
        if passed.contains(&at) {
            return None;
        }
        passed.push(at.clone());
        top = parent;
    }
    (passed.len() > 1).then(|| top.to_path_buf())
}

fn above<'l>(
    links: &'l HashMap<String, PathBuf>,
    conversation: &Path,
) -> impl Iterator<Item = &'l PathBuf> {
    let first = agy::id_of(conversation).and_then(|id| links.get(&id));
    std::iter::successors(first, |held| links.get(&agy::id_of(held)?))
}

fn is_session_name(label: &Path) -> bool {
    label
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".jsonl"))
        .is_some_and(|stem| {
            let stem = stem.as_bytes();
            stem.len() >= 36 && is_uuid(&stem[stem.len() - 36..])
        })
}

fn is_uuid(bytes: &[u8]) -> bool {
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(at, &byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::Write;
    use std::path::{Path, PathBuf};

    use crate::files::{Call, Files, Memory, Node, Turning};
    use crate::kind::{Kind, Proposal, Refusal};
    use crate::reader::{MAX_ENTRY_LABEL_BYTES, MAX_ENTRY_LABELS, Passage, Reader};
    use bilbo_store::id::Id;

    use bilbo_settings::file::File;
    use bilbo_settings::key::Source;

    #[test]
    fn a_file_that_is_gone_keeps_its_entry() {
        assert!(!Session::default().withdraws_gone());
    }

    use super::{Session, UNPACK_FLOOR, UNPACK_RATIO, UNPACK_WINDOW, WIDE_FIELDS, is_uuid, packed};

    const CLAUDE: &[u8] =
        include_bytes!("../../fixtures/session/5c3a9e1f-0b7d-4c2e-9a41-7f2d8e6b1c03.jsonl");
    const SUBAGENT: &[u8] = include_bytes!("../../fixtures/session/agent-ad63c2b3c9e7a4b3d.jsonl");
    const META: &[u8] = include_bytes!("../../fixtures/session/agent-ad63c2b3c9e7a4b3d.meta.json");
    const CODEX: &[u8] = include_bytes!(
        "../../fixtures/session/rollout-2026-11-06T09-10-00-019a4f2e-7c1d-7b3a-9e55-2d8c41f0a6b7.jsonl"
    );
    const CODEX_PACKED: &[u8] = include_bytes!(
        "../../fixtures/session/rollout-2026-11-06T09-10-00-019a4f2e-7c1d-7b3a-9e55-2d8c41f0a6b7.jsonl.zst"
    );
    const CURSOR: &[u8] = include_bytes!("../../fixtures/session/cursor-session.jsonl");
    const AGY: &[u8] = include_bytes!("../../fixtures/session/agy-conversation.jsonl");
    const AGY_SUBAGENT: &[u8] = include_bytes!("../../fixtures/session/agy-subagent.jsonl");
    const NONE: &[u8] = include_bytes!("../../fixtures/session/not-a-session.jsonl");
    const NOT_UTF8: &[u8] = include_bytes!("../../fixtures/session/not-utf8.jsonl");

    const MAIN: &str = "5c3a9e1f-0b7d-4c2e-9a41-7f2d8e6b1c03";
    const OTHER: &str = "0e1d2c3b-4a59-4687-b6a5-a4b3c2d1e0f9";

    fn claimed(files: &dyn Files, target: &str) -> Vec<String> {
        Session::default()
            .claims(files, Path::new(target))
            .entries
            .iter()
            .map(|claim| claim.label().to_str().unwrap_or_default().to_owned())
            .collect()
    }

    fn projects() -> Memory {
        let p = "/h/.claude/projects";
        Memory::new()
            .file(format!("{p}/-h-src-garden/{MAIN}.jsonl"), CLAUDE)
            .file(
                format!("{p}/-h-src-garden/{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.jsonl"),
                SUBAGENT,
            )
            .file(
                format!("{p}/-h-src-garden/{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.meta.json"),
                META,
            )
            .file(
                format!("{p}/-h-src-garden/{MAIN}/subagents/workflows/wf_1/agent-b2.jsonl"),
                SUBAGENT,
            )
            .file(
                format!("{p}/-h-src-garden/{MAIN}/subagents/workflows/wf_1/agent-b2.meta.json"),
                META,
            )
            .file(
                format!("{p}/-h-src-garden/{MAIN}/subagents/workflows/wf_1/journal.jsonl"),
                NONE,
            )
            .file(
                format!("{p}/-h-src-garden/{MAIN}/tool-results/toolu_1.txt"),
                "out",
            )
            .file(
                format!("{p}/-h-src-garden/{MAIN}/tool-results/{OTHER}.jsonl"),
                CLAUDE,
            )
            .file(format!("{p}/-h-src-garden/{MAIN}/workflows/run.json"), "{}")
            .file(
                format!("{p}/-h-src-garden/{MAIN}/workflows/{OTHER}.jsonl"),
                CLAUDE,
            )
            .file(format!("{p}/-h-src-garden/memory/MEMORY.md"), "- a memory")
            .file(format!("{p}/-h-src-garden/memory/{OTHER}.jsonl"), CLAUDE)
            .file(format!("{p}/-h-src-garden/.hidden/{OTHER}.jsonl"), CLAUDE)
            .file(format!("{p}/-h-src-garden/.{OTHER}.jsonl"), CLAUDE)
            .file(format!("{p}/-h-src-garden/notes.jsonl"), NONE)
            .other(format!("{p}/-h-src-garden/{OTHER}.jsonl"))
            .file(format!("{p}/-h-src-tools/{OTHER}.jsonl"), CLAUDE)
    }

    #[test]
    fn a_projects_folder_gives_its_sessions_then_their_subagents_workflow_runs_included() {
        let p = "/h/.claude/projects";
        assert_eq!(
            claimed(&projects(), p),
            [
                format!("{p}/-h-src-garden/{MAIN}.jsonl"),
                format!("{p}/-h-src-tools/{OTHER}.jsonl"),
                format!("{p}/-h-src-garden/{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.jsonl"),
                format!("{p}/-h-src-garden/{MAIN}/subagents/workflows/wf_1/agent-b2.jsonl"),
            ]
        );
        let subagents = format!("{p}/-h-src-garden/{MAIN}/subagents/workflows");
        assert_eq!(
            claimed(&projects(), &subagents),
            [format!("{subagents}/wf_1/agent-b2.jsonl")],
            "a target below subagents/ skips nothing"
        );
        assert!(
            Session::default()
                .claims(&projects(), Path::new(p))
                .refused
                .is_empty()
        );
    }

    #[test]
    fn a_sessions_folder_gives_every_rollout_under_its_date_folders() {
        let s = "/h/.codex/sessions";
        let files = Memory::new()
            .file(
                format!("{s}/2026/11/06/rollout-2026-11-06T09-10-00-{OTHER}.jsonl"),
                CODEX,
            )
            .file(
                format!("{s}/2026/10/31/rollout-2026-10-31T23-59-59-{MAIN}.jsonl"),
                CODEX,
            )
            .file(format!("{s}/2026/10/31/notes.txt"), "x")
            .folder(format!("{s}/2026/12"));
        assert_eq!(
            claimed(&files, s),
            [
                format!("{s}/2026/10/31/rollout-2026-10-31T23-59-59-{MAIN}.jsonl"),
                format!("{s}/2026/11/06/rollout-2026-11-06T09-10-00-{OTHER}.jsonl"),
            ]
        );
    }

    #[test]
    fn a_named_file_is_claimed_only_when_its_name_is_a_sessions() {
        let files = projects().file(format!("/c/2026-02-14T233343Z--{OTHER}.jsonl"), CLAUDE);
        let p = "/h/.claude/projects/-h-src-garden";
        for (target, taken) in [
            (format!("{p}/{MAIN}.jsonl"), true),
            (
                format!("{p}/{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.jsonl"),
                true,
            ),
            (format!("/c/2026-02-14T233343Z--{OTHER}.jsonl"), true),
            (
                format!("{p}/{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.meta.json"),
                false,
            ),
            (format!("{p}/notes.jsonl"), false),
            (format!("{p}/memory/MEMORY.md"), false),
        ] {
            assert_eq!(
                claimed(&files, &target).len(),
                usize::from(taken),
                "{target}"
            );
        }
    }

    #[test]
    fn an_unreadable_folder_is_refused_and_the_walk_goes_on() {
        let files = projects().unreadable("/h/.claude/projects/-h-locked", Node::Folder);
        let claims = Session::default().claims(&files, Path::new("/h/.claude/projects"));
        assert_eq!(claims.entries.len(), 4);
        assert_eq!(claims.refused.len(), 1);
        assert_eq!(
            claims.refused[0].0,
            Path::new("/h/.claude/projects/-h-locked")
        );
        assert!(claims.refused[0].1.starts_with("cannot read: "));
        assert_eq!(
            Session::default()
                .claims(&Memory::new(), Path::new("/nope"))
                .refused
                .len(),
            1
        );
    }

    #[test]
    fn each_line_is_a_record_and_the_records_join_back_to_the_file() {
        for bytes in [CLAUDE, SUBAGENT, CODEX, CURSOR, AGY, AGY_SUBAGENT] {
            let ends = Session::default().split(bytes).expect("a session");
            assert_eq!(ends.last().copied(), Some(bytes.len()));
            assert_eq!(ends.len(), bytes.iter().filter(|&&b| b == b'\n').count());
        }
        assert_eq!(Session::default().split(b""), Ok(vec![]));
    }

    /// A departure from the eval's render, which read a lone carriage return as a line end.
    #[test]
    fn a_lone_carriage_return_does_not_end_a_record() {
        use crate::reader::Reader;
        let entry =
            |text: &str| format!("{{\"type\":\"user\",\"message\":{{\"content\":\"{text}\"}}}}");
        let bytes = format!("{}\r{}\n{}\r\n", entry("a"), entry("b"), entry("c")).into_bytes();
        let ends = Session::default().split(&bytes).expect("a session");
        assert_eq!(ends.len(), 2);
        let records: Vec<&[u8]> = bytes.split_inclusive(|&byte| byte == b'\n').collect();
        let read: Vec<(u64, String)> = Session::default()
            .passages(&records)
            .into_iter()
            .map(|passage| (passage.range.first, passage.text))
            .collect();
        assert_eq!(read, [(2, "user: c".to_owned())]);
    }

    #[test]
    fn a_line_still_being_written_is_left_for_a_later_run() {
        let grown = [CURSOR, b"{\"role\":\"user\",\"mess"].concat();
        assert_eq!(
            Session::default().split(&grown),
            Session::default().split(CURSOR)
        );
        assert_eq!(Session::default().split(b"{\"role\":\"us"), Ok(vec![]));
        let cut_char = [
            CURSOR,
            "{\"role\":\"é".as_bytes().split_last().expect("bytes").1,
        ]
        .concat();
        assert_eq!(
            Session::default().split(&cut_char),
            Session::default().split(CURSOR)
        );
    }

    #[test]
    fn a_file_that_is_not_utf8_or_not_a_session_is_refused() {
        assert_eq!(
            Session::default().split(NOT_UTF8),
            Err(Refusal(format!(
                "not UTF-8 (byte {})",
                NOT_UTF8
                    .iter()
                    .position(|&b| b == 0xff)
                    .expect("a bad byte")
            )))
        );
        assert_eq!(
            Session::default().split(NONE),
            Err(Refusal(
                "no line is a Claude Code, Codex or Cursor record".to_owned()
            ))
        );
        let one_bad_line = [b"not json\n", CODEX].concat();
        assert_eq!(
            Session::default()
                .split(&one_bad_line)
                .map(|ends| ends.len()),
            Ok(1 + CODEX.iter().filter(|&&b| b == b'\n').count())
        );
    }

    #[test]
    fn a_subagent_proposes_its_sessions_entry_as_its_id_label() {
        let held = Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DE").expect("id");
        let asked = RefCell::new(Vec::new());
        let kept = |path: &Path| {
            asked.borrow_mut().push(path.to_path_buf());
            Some(held)
        };
        let p = "/h/.claude/projects/-h-src-garden";
        let claims = Session::default().claims(&projects(), Path::new("/h/.claude/projects"));
        let claim = |name: &str| {
            claims
                .entries
                .iter()
                .find(|claim| claim.label().ends_with(name))
                .expect("a claim")
        };
        let session = format!("{p}/{MAIN}.jsonl");
        let subagent = claim("agent-ad63c2b3c9e7a4b3d.jsonl");
        assert_eq!(subagent.belongs_to(), Some(Path::new(&session)));
        assert_eq!(
            Session::default().propose(subagent, SUBAGENT, &kept),
            Proposal {
                id: None,
                id_label: Some(held)
            }
        );
        assert_eq!(*asked.borrow(), [PathBuf::from(&session)]);
        assert_eq!(
            Session::default().propose(subagent, SUBAGENT, &|_| None),
            Proposal::default()
        );
        assert_eq!(
            claim("agent-b2.jsonl").belongs_to(),
            Some(Path::new(&session))
        );
        let main = claim(&format!("{MAIN}.jsonl"));
        assert_eq!(main.belongs_to(), None);
        assert_eq!(claim(&format!("{OTHER}.jsonl")).belongs_to(), None);
        asked.borrow_mut().clear();
        assert_eq!(
            Session::default().propose(main, CLAUDE, &kept),
            Proposal::default()
        );
        assert!(asked.borrow().is_empty());
    }

    #[test]
    fn a_claim_made_of_a_subagents_path_alone_proposes_no_id_label() {
        let path = format!(
            "/h/.claude/projects/-h-src-garden/{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.jsonl"
        );
        let held = Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DE").expect("id");
        assert_eq!(
            Session::default().propose(
                &crate::kind::Claim::file(PathBuf::from(path)),
                SUBAGENT,
                &|_| Some(held)
            ),
            Proposal::default()
        );
    }

    #[test]
    fn a_uuid_is_8_4_4_4_12_hex_digits() {
        assert!(is_uuid(MAIN.as_bytes()));
        assert!(is_uuid(MAIN.to_uppercase().as_bytes()));
        assert!(!is_uuid(&MAIN.as_bytes()[1..]));
        assert!(!is_uuid(MAIN.replace('-', "_").as_bytes()));
        assert!(!is_uuid(MAIN.replace('c', "g").as_bytes()));
    }

    #[test]
    fn a_session_is_read_by_the_dialect_its_records_show() {
        use crate::reader::Reader;
        let first = |bytes: &[u8]| {
            let records: Vec<&[u8]> = bytes.split_inclusive(|&byte| byte == b'\n').collect();
            Session::default()
                .passages(&records)
                .first()
                .map(|passage| (passage.range.first, passage.text.clone()))
        };
        assert_eq!(Reader::kind(&Session::default()), Session::default().name());
        assert_eq!(
            first(CLAUDE),
            Some((
                2,
                "user: Plant the tomatoes in the north bed and log the commit.".to_owned()
            ))
        );
        assert_eq!(
            first(SUBAGENT),
            Some((1, "user: Count the seed packets in the shed.".to_owned()))
        );
        assert_eq!(
            first(CURSOR),
            Some((1, "user: Rename the trellis module.".to_owned()))
        );
        assert_eq!(
            first(CODEX),
            Some((
                3,
                "user: Water the beans, then show me the bed.\nuser: [input_image]".to_owned()
            ))
        );
        assert_eq!(
            first(AGY),
            Some((
                1,
                "user: Mulch the north bed, then tell me how many bags are left in the shed.\n\nUse the bark mulch."
                    .to_owned()
            ))
        );
        assert_eq!(first(NONE), None);
        assert_eq!(first(b""), None);
        assert_eq!(first(NOT_UTF8), None);
    }

    #[test]
    fn a_session_whose_only_evidence_is_odd_still_reaches_its_reader() {
        use crate::reader::Reader;
        let texts = |bytes: &[u8]| -> Vec<String> {
            let records: Vec<&[u8]> = bytes.split_inclusive(|&byte| byte == b'\n').collect();
            assert!(
                Session::default().split(bytes).is_ok(),
                "the file is claimed"
            );
            Session::default()
                .passages(&records)
                .into_iter()
                .map(|passage| passage.text)
                .collect()
        };
        let null_type = b"{\"type\":null,\"role\":\"user\",\"message\":{\"content\":\"hello\"}}\n";
        assert_eq!(texts(null_type), ["user: hello"]);
        let nan = b"{\"type\":\"user\",\"n\":NaN,\"message\":{\"content\":\"hello\"}}\n";
        assert_eq!(texts(nan), ["user: hello"]);
        let prelude = [b"{\"type\":\"garbage\"}\n".as_slice(), CODEX].concat();
        assert_eq!(
            texts(&prelude)[0],
            "user: Water the beans, then show me the bed.\nuser: [input_image]",
            "an unknown line first does not hide a Codex session"
        );
        for weak in [
            b"{\"type\":null,\"role\":\"garbage\"}\n".as_slice(),
            b"{\"type\":\"user\",\"n\":NaN}\n",
        ] {
            assert_eq!(
                texts(&[weak, CODEX].concat())[0],
                "user: Water the beans, then show me the bed.\nuser: [input_image]",
                "{}",
                String::from_utf8_lossy(weak)
            );
        }
    }

    struct Dice(u64);

    impl Dice {
        fn below(&mut self, bound: usize) -> usize {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            let drawn = self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33;
            usize::try_from(drawn).unwrap_or(0) % bound.max(1)
        }

        fn byte(&mut self) -> u8 {
            const OFTEN: &[u8] = b"{}[]\",:\\ \n\r#-=>`~|0159eEuNI\xff\xc3\x80";
            if self.below(3) == 0 {
                u8::try_from(self.below(256)).unwrap_or(0)
            } else {
                OFTEN[self.below(OFTEN.len())]
            }
        }

        fn bytes(&mut self, most: usize) -> Vec<u8> {
            (0..self.below(most)).map(|_| self.byte()).collect()
        }

        fn spoiled(&mut self, line: &[u8]) -> Vec<u8> {
            let mut line = line.to_vec();
            for _ in 0..=self.below(3) {
                let at = self.below(line.len());
                match self.below(7) {
                    0 if !line.is_empty() => line[at] = self.byte(),
                    1 if !line.is_empty() => {
                        line.remove(at);
                    }
                    2 => line.insert(at, self.byte()),
                    3 => line.truncate(at),
                    4 => {
                        let run = vec![self.byte(); self.below(300)];
                        line.splice(at..at, run);
                    }
                    5 => {
                        const PARTS: [&[u8]; 10] = [
                            b"\\u",
                            b"\\uab\xe2\x82\xac",
                            b"\\ud800",
                            b"NaN",
                            b"1e400",
                            b"[[[[[[[[",
                            b"\"\\",
                            b"\n---\n",
                            b"```",
                            b"> - ",
                        ];
                        let part = PARTS[self.below(PARTS.len())];
                        line.splice(at..at, part.iter().copied());
                    }
                    _ => {
                        let end = (at + self.below(40)).min(line.len());
                        let again = line[at..end].to_vec();
                        line.splice(at..at, again);
                    }
                }
            }
            line
        }
    }

    fn sound(passages: &[Passage], records: usize, case: usize) {
        let mut next = 1;
        for passage in passages {
            let range = passage.range;
            assert!(
                range.first >= next && range.count > 0,
                "case {case}: {range:?}"
            );
            next = range.first + range.count;
            assert!(
                next - 1 <= records as u64,
                "case {case}: {range:?} of {records}"
            );
            assert_eq!(passage.ends.len() as u64, range.count, "case {case}");
            assert_eq!(
                passage.ends.last(),
                Some(&passage.text.len()),
                "case {case}"
            );
            assert!(passage.ends.is_sorted(), "case {case}");
            let starts = passage.pieces.iter().map(|piece| piece.start);
            assert!(
                passage
                    .ends
                    .iter()
                    .copied()
                    .chain(starts)
                    .all(|at| passage.text.is_char_boundary(at)),
                "case {case}"
            );
            assert!(
                passage.pieces.iter().map(|piece| piece.start).is_sorted(),
                "case {case}"
            );
            assert!(
                passage.pieces.first().is_none_or(|piece| piece.start == 0),
                "case {case}"
            );
        }
    }

    #[test]
    fn no_record_makes_a_reader_panic_or_leave_its_generation() {
        use crate::reader::Reader;
        let lines: Vec<&[u8]> = [
            CLAUDE,
            SUBAGENT,
            CODEX,
            CURSOR,
            AGY,
            AGY_SUBAGENT,
            NONE,
            NOT_UTF8,
        ]
        .into_iter()
        .flat_map(|file| file.split_inclusive(|&byte| byte == b'\n'))
        .collect();
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
        let mut rendered = 0;
        for case in 0..4000 {
            let records: Vec<Vec<u8>> = (0..dice.below(7))
                .map(|_| match dice.below(5) {
                    0 => dice.bytes(80),
                    1 => lines[dice.below(lines.len())].to_vec(),
                    _ => {
                        let line = lines[dice.below(lines.len())];
                        dice.spoiled(line)
                    }
                })
                .collect();
            let records: Vec<&[u8]> = records.iter().map(Vec::as_slice).collect();
            for passages in [
                Session::default().passages(&records),
                crate::session::claude::read::passages(&records, 32),
                crate::session::codex::read::passages(&records, 32),
                crate::session::agy::read::passages(&records, 32),
            ] {
                sound(&passages, records.len(), case);
                assert!(passages.iter().all(|passage| passage.range.count == 1));
                rendered += passages.len();
            }
        }
        assert!(
            rendered > 2000,
            "the cases still reach the renders: {rendered}"
        );
    }

    fn preface(text: &str) -> Option<String> {
        let records: Vec<&[u8]> = text.split_inclusive('\n').map(str::as_bytes).collect();
        Session::default().preface(&records)
    }

    fn stamped(timestamp: &str) -> String {
        format!("{{\"timestamp\":\"{timestamp}\",\"type\":\"summary\"}}\n")
    }

    #[test]
    fn the_preface_is_the_first_stamped_record_also_one_that_renders_nothing() {
        let text = format!(
            "{}{}{}",
            stamped("2026-11-07T16:39:59Z"),
            r#"{"type":"user","timestamp":"2026-11-07T16:45:00Z","message":{"role":"user","content":"hello"}}"#.to_owned() + "\n",
            stamped("2026-11-08T01:00:00Z"),
        );
        let records: Vec<&[u8]> = text.split_inclusive('\n').map(str::as_bytes).collect();
        let first = Session::default().passages(&records);
        assert_eq!(first.len(), 1);
        assert_eq!(
            first[0].range.first, 2,
            "the first passage is the second record"
        );
        assert_eq!(
            Session::default().preface(&records).as_deref(),
            Some("Session started 2026-11-07 16:39 UTC:")
        );
    }

    #[test]
    fn a_session_with_no_timestamp_says_its_date_is_unknown() {
        let unknown = Some("Session date unknown:".to_owned());
        for text in [
            "",
            "{\"type\":\"user\"}\n",
            "{\"timestamp\":\"yesterday\"}\n",
            "{\"timestamp\":\"\"}\n{\"timestamp\":null}\n{\"timestamp\":5}\n",
            "[1,2]\nnot json\n\"2026-11-07T16:39:12Z\"\n",
            "{\"timestamp\":\"1969-12-31T23:59:59Z\"}\n",
        ] {
            assert_eq!(preface(text), unknown, "{text:?}");
        }
        assert_eq!(
            preface("{\"timestamp\":\"nope\"}\n{\"timestamp\":\"2026-11-07T16:39:12Z\"}\n")
                .as_deref(),
            Some("Session started 2026-11-07 16:39 UTC:"),
            "an unreadable stamp is passed over"
        );
    }

    #[test]
    fn the_preface_is_utc_to_the_minute() {
        for (stamp, line) in [
            ("2026-11-07T16:39:12Z", "2026-11-07 16:39"),
            ("2026-11-07T16:39:59.999Z", "2026-11-07 16:39"),
            ("2026-11-07T16:39:00.000Z", "2026-11-07 16:39"),
            ("2026-11-07T16:39:12+02:00", "2026-11-07 14:39"),
            ("2026-11-07T16:39:12-07:00", "2026-11-07 23:39"),
            ("2026-11-07T00:10:00+02:00", "2026-11-06 22:10"),
            ("2026-11-07T16:39:12", "2026-11-07 16:39"),
            ("2026-11-07 16:39:12.5", "2026-11-07 16:39"),
            ("2024-02-29T23:59:59Z", "2024-02-29 23:59"),
            ("2024-02-28T23:30:00-01:00", "2024-02-29 00:30"),
            ("2025-12-31T23:59:59Z", "2025-12-31 23:59"),
            ("2025-12-31T23:59:59-00:01", "2026-01-01 00:00"),
            ("1970-01-01T00:00:00Z", "1970-01-01 00:00"),
            ("2100-03-01T00:00:00Z", "2100-03-01 00:00"),
        ] {
            assert_eq!(
                preface(&stamped(stamp)),
                Some(format!("Session started {line} UTC:")),
                "{stamp}"
            );
        }
    }

    #[test]
    fn both_dialects_and_cursor_give_the_same_line_for_the_same_first_timestamp() {
        let same = |fixture: &[u8]| {
            let records: Vec<&[u8]> = fixture.split_inclusive(|&byte| byte == b'\n').collect();
            Session::default().preface(&records)
        };
        assert_eq!(
            same(CLAUDE).as_deref(),
            Some("Session started 2026-11-02 10:06 UTC:")
        );
        assert_eq!(
            same(SUBAGENT).as_deref(),
            Some("Session started 2026-11-02 10:01 UTC:")
        );
        assert_eq!(
            same(CODEX).as_deref(),
            Some("Session started 2026-11-06 09:10 UTC:")
        );
        assert_eq!(same(CURSOR).as_deref(), Some("Session date unknown:"));
        assert_eq!(
            same(AGY).as_deref(),
            Some("Session started 2026-11-08 09:00 UTC:")
        );
        let moved = |fixture: &[u8], from: &str, to: &str| {
            let text = String::from_utf8(fixture.to_vec())
                .expect("utf-8")
                .replacen(from, to, 1);
            same(text.as_bytes())
        };
        assert_eq!(
            moved(
                CLAUDE,
                "2026-11-02T10:06:00.000Z",
                "2026-11-09T04:05:06.000Z"
            ),
            moved(
                CODEX,
                "2026-11-06T09:10:00.000Z",
                "2026-11-09T04:05:06.000Z"
            ),
        );
        assert_eq!(
            moved(AGY, "2026-11-08T09:00:00Z", "2026-11-09T04:05:06.000Z"),
            moved(
                CODEX,
                "2026-11-06T09:10:00.000Z",
                "2026-11-09T04:05:06.000Z"
            ),
        );
    }

    #[test]
    fn the_preface_reads_created_at_for_an_agy_session_alone() {
        let said = Some("Session date unknown:".to_owned());
        assert_eq!(
            preface(
                "{\"type\":\"user\",\"created_at\":\"2026-11-08T09:00:00Z\",\"message\":{\"content\":\"x\"}}\n"
            ),
            said
        );
        assert_eq!(
            preface(
                "{\"type\":\"USER_INPUT\",\"step_index\":0,\"timestamp\":\"2026-11-08T09:00:00Z\",\"content\":\"x\"}\n"
            ),
            said
        );
    }

    #[test]
    fn the_first_passages_time_is_not_the_prefaces_when_a_silent_record_leads() {
        use crate::reader::Reader;
        let text = concat!(
            "{\"type\":\"SYSTEM_MESSAGE\",\"step_index\":0,\"source\":\"SYSTEM_SDK\",\"created_at\":\"2026-11-08T09:00:00Z\",\"content\":\"hook\"}\n",
            "{\"type\":\"USER_INPUT\",\"step_index\":1,\"created_at\":\"2026-11-08T09:05:00Z\",\"content\":\"<USER_REQUEST>hi</USER_REQUEST>\"}\n",
        );
        let records: Vec<&[u8]> = text.split_inclusive('\n').map(str::as_bytes).collect();
        let passages = Session::default().passages(&records);
        assert_eq!(passages.len(), 1);
        assert_eq!(passages[0].range.first, 2);
        assert_eq!(
            passages[0].at,
            crate::session::render::time(Some(&crate::session::json::Value::Str(
                "2026-11-08T09:05:00Z".to_owned()
            )))
        );
        assert_eq!(
            preface(text).as_deref(),
            Some("Session started 2026-11-08 09:00 UTC:")
        );
    }

    #[test]
    fn an_agy_session_gives_no_entry_label() {
        use crate::reader::Reader;
        let records: Vec<&[u8]> = AGY.split_inclusive(|&byte| byte == b'\n').collect();
        assert!(Session::default().entry_labels(&records).is_empty());
    }

    #[test]
    fn the_kind_is_named_session() {
        assert_eq!(Session::default().name(), "session");
    }

    const SESSIONS: &str = "/h/.codex/sessions/2026/11/06";

    fn rollout() -> String {
        format!("{SESSIONS}/rollout-2026-11-06T09-10-00-{OTHER}.jsonl")
    }

    fn entries(files: &dyn Files, target: &str) -> Vec<(PathBuf, Vec<PathBuf>)> {
        Session::default()
            .claims(files, Path::new(target))
            .entries
            .into_iter()
            .map(|claim| (claim.label().to_path_buf(), claim.files().to_vec()))
            .collect()
    }

    #[test]
    fn a_packed_rollout_is_claimed_under_its_plain_path() {
        let files = Memory::new().file(format!("{}.zst", rollout()), CODEX_PACKED);
        let claims = Session::default().claims(&files, Path::new(SESSIONS));
        assert_eq!(claims.entries.len(), 1);
        assert_eq!(claims.entries[0].label(), Path::new(&rollout()));
        assert!(claims.refused.is_empty());
    }

    #[test]
    fn a_rollout_has_one_label_whether_plain_or_packed() {
        let plain = Memory::new().file(rollout(), CODEX);
        let packed = Memory::new().file(format!("{}.zst", rollout()), CODEX_PACKED);
        assert_eq!(entries(&plain, SESSIONS), entries(&packed, SESSIONS));
    }

    #[test]
    fn a_rollout_in_both_forms_is_one_claim_plain_first() {
        let files = Memory::new()
            .file(rollout(), CODEX)
            .file(format!("{}.zst", rollout()), CODEX_PACKED);
        assert_eq!(
            entries(&files, SESSIONS),
            [(
                PathBuf::from(rollout()),
                vec![
                    PathBuf::from(rollout()),
                    PathBuf::from(format!("{}.zst", rollout()))
                ]
            )]
        );
    }

    #[test]
    fn every_claim_names_its_plain_file_then_its_packed_one() {
        let p = "/h/.claude/projects/-h-src-garden";
        let subagent = format!("{p}/{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.jsonl");
        let files = projects().file(rollout(), CODEX);
        for target in [format!("{p}/{MAIN}.jsonl"), subagent, rollout()] {
            let claims = entries(&files, &target);
            assert_eq!(
                claims,
                [(
                    PathBuf::from(&target),
                    vec![
                        PathBuf::from(&target),
                        PathBuf::from(format!("{target}.zst"))
                    ]
                )],
                "{target}"
            );
        }
    }

    #[test]
    fn a_packed_session_of_any_name_form_and_a_packed_subagent_are_claimed() {
        let p = "/h/.claude/projects/-h-src-garden";
        let files = Memory::new()
            .file(format!("{p}/{MAIN}.jsonl.zst"), "z")
            .file(format!("/c/2026-02-14T233343Z--{OTHER}.jsonl.zst"), "z")
            .file(
                format!("{p}/{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.jsonl.zst"),
                "z",
            )
            .file(format!("{p}/notes.jsonl.zst"), "z")
            .file(format!("{p}/x.zst"), "z");
        for (target, taken) in [
            (format!("{p}/{MAIN}.jsonl.zst"), true),
            (format!("/c/2026-02-14T233343Z--{OTHER}.jsonl.zst"), true),
            (
                format!("{p}/{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.jsonl.zst"),
                true,
            ),
            (format!("{p}/notes.jsonl.zst"), false),
            (format!("{p}/x.zst"), false),
        ] {
            assert_eq!(
                claimed(&files, &target).len(),
                usize::from(taken),
                "{target}"
            );
        }
        assert_eq!(
            claimed(&files, p).len(),
            2,
            "the folder walk finds the same"
        );
    }

    #[test]
    fn a_named_packed_file_is_claimed_as_its_rollout() {
        let files = Memory::new().file(format!("{}.zst", rollout()), CODEX_PACKED);
        assert_eq!(claimed(&files, &format!("{}.zst", rollout())), [rollout()]);
    }

    #[test]
    fn a_rollout_that_changes_form_between_the_listing_and_the_look_is_claimed() {
        let plain = || Memory::new().file(rollout(), CODEX);
        let packed = || Memory::new().file(format!("{}.zst", rollout()), CODEX_PACKED);
        for (before, after) in [(plain(), packed()), (packed(), plain())] {
            let files = Turning::new(before, after, Call::List, SESSIONS);
            let claims = Session::default().claims(&files, Path::new(SESSIONS));
            assert_eq!(claims.entries.len(), 1);
            assert_eq!(claims.entries[0].label(), Path::new(&rollout()));
            assert!(claims.refused.is_empty());
        }
    }

    #[test]
    fn a_name_whose_node_cannot_be_read_is_refused_and_its_other_form_is_not_claimed() {
        let files = Memory::new()
            .denied(rollout())
            .file(format!("{}.zst", rollout()), CODEX_PACKED);
        let claims = Session::default().claims(&files, Path::new(&rollout()));
        assert!(claims.entries.is_empty());
        assert_eq!(claims.refused.len(), 1);
        assert_eq!(claims.refused[0].0, Path::new(&rollout()));
        assert_eq!(claims.refused[0].1, "cannot read: permission denied");
    }

    #[test]
    fn a_named_rollout_that_is_gone_is_claimed_through_its_other_form() {
        let packed = Memory::new().file(format!("{}.zst", rollout()), CODEX_PACKED);
        let plain = Memory::new().file(rollout(), CODEX);
        for (files, target) in [(&packed, rollout()), (&plain, format!("{}.zst", rollout()))] {
            let claims = Session::default().claims(files, Path::new(&target));
            assert_eq!(claims.entries.len(), 1, "{target}");
            assert_eq!(claims.entries[0].label(), Path::new(&rollout()));
            assert!(claims.refused.is_empty());
        }
    }

    #[test]
    fn a_name_that_is_gone_with_no_other_form_is_refused_as_before() {
        let p = "/h/.claude/projects/-h-src-garden";
        let files = Memory::new().other(format!("{}.zst", rollout())).folder(p);
        for target in [
            rollout(),
            format!("{p}/{MAIN}.jsonl"),
            format!("{p}/notes.jsonl"),
        ] {
            let claims = Session::default().claims(&files, Path::new(&target));
            assert!(claims.entries.is_empty(), "{target}");
            assert_eq!(claims.refused.len(), 1, "{target}");
            assert!(claims.refused[0].1.starts_with("cannot read: "));
        }
    }

    #[test]
    fn codexs_temporary_files_are_not_claimed() {
        let files = Memory::new()
            .file(format!("{SESSIONS}/rollout-compress-ab12.tmp"), "z")
            .file(format!("{SESSIONS}/.rollout-materialize-ab12"), "z");
        let claims = Session::default().claims(&files, Path::new(SESSIONS));
        assert!(claims.entries.is_empty());
        assert!(claims.refused.is_empty());
    }

    #[test]
    fn the_packed_fixtures_unpack_to_the_plain_ones_byte_for_byte() {
        const OTHER_PLAIN: &[u8] = include_bytes!(
            "../../fixtures/session/rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl"
        );
        const OTHER_PACKED: &[u8] = include_bytes!(
            "../../fixtures/session/rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl.zst"
        );
        for (plain, packed) in [(CODEX, CODEX_PACKED), (OTHER_PLAIN, OTHER_PACKED)] {
            assert_eq!(
                packed::unpack(packed, packed::bound(packed.len(), 128 << 20, 256), 27)
                    .expect("unpacks"),
                plain
            );
        }
    }

    #[test]
    fn a_packed_file_is_unpacked_and_a_plain_one_handed_on_as_read() {
        assert_eq!(
            Session::default().unpack(
                Path::new(&format!("{}.zst", rollout())),
                CODEX_PACKED.to_vec()
            ),
            Ok(CODEX.to_vec())
        );
        assert_eq!(
            Session::default().unpack(Path::new(&rollout()), CODEX_PACKED.to_vec()),
            Ok(CODEX_PACKED.to_vec())
        );
    }

    #[test]
    fn a_file_that_is_not_zstd_or_is_cut_short_is_refused() {
        let file = PathBuf::from(format!("{}.zst", rollout()));
        for bytes in [
            b"not zstd at all".to_vec(),
            CODEX_PACKED[..CODEX_PACKED.len() / 2].to_vec(),
        ] {
            let refusal = Session::default()
                .unpack(&file, bytes)
                .expect_err("refused");
            assert!(refusal.0.starts_with("cannot unpack: "), "{}", refusal.0);
        }
    }

    fn lines(bytes: &[u8]) -> u64 {
        u64::try_from(bytes.iter().filter(|&&byte| byte == b'\n').count()).expect("fits")
    }

    #[test]
    fn a_file_of_exactly_the_bound_passes_and_one_byte_more_is_refused() {
        let limit = u64::try_from(CODEX.len()).expect("fits") + 64 * lines(CODEX);
        assert_eq!(
            packed::unpack(CODEX_PACKED, limit, 27).expect("passes"),
            CODEX
        );
        assert_eq!(
            packed::unpack(CODEX_PACKED, limit - 1, 27),
            Err(Refusal(format!(
                "would hold more than {} bytes unpacked",
                limit - 1
            )))
        );
    }

    #[test]
    fn unpacking_stops_at_the_bound_and_never_reaches_what_follows() {
        let mut bytes = CODEX_PACKED.to_vec();
        bytes.extend_from_slice(b"not zstd at all");
        assert_eq!(
            packed::unpack(&bytes, 16, 27),
            Err(Refusal("would hold more than 16 bytes unpacked".to_owned()))
        );
    }

    #[test]
    fn the_bound_counts_what_keeping_holds_for_every_line() {
        let many = zstd::bulk::compress(&b"x\n".repeat(100), 3).expect("packs");
        assert!(packed::unpack(&many, 6600, 27).is_ok());
        assert!(packed::unpack(&many, 6599, 27).is_err());
        let one = zstd::bulk::compress(&[&[b'x'; 199][..], b"\n"].concat(), 3).expect("packs");
        assert!(packed::unpack(&one, 264, 27).is_ok());
        assert!(packed::unpack(&one, 263, 27).is_err());
    }

    #[test]
    fn the_bound_is_the_floor_or_the_ratio_times_the_packed_size_whichever_is_more() {
        assert_eq!(packed::bound(0, 128 << 20, 256), 128 << 20);
        assert_eq!(packed::bound(1 << 19, 128 << 20, 256), 128 << 20);
        assert_eq!(
            packed::bound((1 << 19) + 1, 128 << 20, 256),
            (128 << 20) + 256
        );
        assert_eq!(packed::bound(usize::MAX, 128 << 20, 256), u64::MAX);
        assert_eq!(packed::bound(0, 8 << 20, 64), 8 << 20);
        assert_eq!(packed::bound(1 << 17, 8 << 20, 64), 8 << 20);
        assert_eq!(packed::bound((1 << 17) + 1, 8 << 20, 64), (8 << 20) + 64);
    }

    #[test]
    fn a_small_file_made_to_hold_far_more_than_its_size_is_refused() {
        let first = CODEX
            .split_inclusive(|&byte| byte == b'\n')
            .next()
            .expect("a line");
        let bomb = |ends: usize| {
            let mut bytes = first.to_vec();
            bytes.resize(first.len() + ends, b'\n');
            bytes
        };
        let name = PathBuf::from(format!("{}.zst", rollout()));
        let refusal = Refusal("would hold more than 134217728 bytes unpacked".to_owned());
        for ends in [14 << 20, 2 << 20] {
            let packed = zstd::bulk::compress(&bomb(ends), 3).expect("packs");
            assert!(packed.len() < 64 << 10);
            assert_eq!(
                Session::default().unpack(&name, packed).err(),
                Some(refusal.clone())
            );
        }
        let packed = zstd::bulk::compress(&bomb(1 << 20), 3).expect("packs");
        let unpacked = Session::default().unpack(&name, packed);
        assert!(
            unpacked == Ok(bomb(1 << 20)),
            "{:?}",
            unpacked.map(|bytes| bytes.len())
        );
    }

    #[test]
    fn a_frame_that_asks_for_a_window_over_the_ceiling_is_refused() {
        let refusal = packed::unpack(&frame(28), 128 << 20, 27).expect_err("refused");
        assert!(refusal.0.starts_with("cannot unpack: "), "{}", refusal.0);
        assert_eq!(
            packed::unpack(&frame(27), 128 << 20, 27).expect("unpacks"),
            b"some bytes\nsome more bytes\n"
        );
        assert_eq!(
            packed::unpack(&frame(24), 128 << 20, 24).expect("unpacks"),
            b"some bytes\nsome more bytes\n"
        );
        let refusal = packed::unpack(&frame(25), 128 << 20, 24).expect_err("refused");
        assert!(refusal.0.starts_with("cannot unpack: "), "{}", refusal.0);
    }

    fn frame(window_log: u32) -> Vec<u8> {
        let mut packed = Vec::new();
        let mut encoder = zstd::stream::write::Encoder::new(&mut packed, 3).expect("encoder");
        encoder.window_log(window_log).expect("window");
        encoder.write_all(b"some bytes\n").expect("first");
        encoder.write_all(b"some more bytes\n").expect("second");
        encoder.finish().expect("finish");
        packed
    }

    #[test]
    fn a_frame_may_ask_for_a_window_up_to_the_bound_and_no_less_than_8_mib() {
        for (limit, fits, too_big) in [
            (8 << 20, 23, 24),
            (12 << 20, 24, 25),
            (1000, 23, 24),
            (2 << 30, 27, 28),
        ] {
            assert!(packed::unpack(&frame(fits), limit, 27).is_ok(), "{limit}");
            let refusal = packed::unpack(&frame(too_big), limit, 27).expect_err("refused");
            assert!(refusal.0.starts_with("cannot unpack: "), "{}", refusal.0);
        }
    }

    fn setting<T>(
        key: &bilbo_settings::key::Key<T>,
        env: Option<&str>,
        text: &str,
    ) -> Result<T, String> {
        let file = File::parse(Path::new("/c/config.toml"), text.as_bytes()).expect("toml");
        let var = |name: &str| {
            (Some(name) == key.about.variable)
                .then(|| env.map(Into::into))
                .flatten()
        };
        key.resolve(&Source {
            var: &var,
            file: &file,
        })
        .map(|resolved| resolved.value)
        .map_err(|error| error.to_string())
    }

    #[test]
    fn the_unpack_floor_is_8_mib_to_2_gib_and_defaults_to_128_mib() {
        assert_eq!(setting(&UNPACK_FLOOR, None, ""), Ok(134_217_728));
        assert_eq!(
            setting(&UNPACK_FLOOR, None, "session.unpack_floor = \"16 MiB\""),
            Ok(16 << 20)
        );
        assert_eq!(
            setting(
                &UNPACK_FLOOR,
                Some("9 MiB"),
                "session.unpack_floor = \"16 MiB\""
            ),
            Ok(9 << 20)
        );
        for (text, bytes) in [("8 MiB", 8 << 20), ("2 GiB", 2 << 30), ("8388608", 8 << 20)] {
            assert_eq!(setting(&UNPACK_FLOOR, Some(text), ""), Ok(bytes), "{text}");
        }
        for text in ["7 MiB", "8388607", "3 GiB", "8 MB", "0", "-5", "wide"] {
            assert_eq!(
                setting(&UNPACK_FLOOR, Some(text), ""),
                Err(format!(
                    "BILBO_SESSION_UNPACK_FLOOR must be between 8 MiB and 2 GiB, got \"{text}\""
                )),
                "{text}"
            );
        }
        assert_eq!(
            setting(&UNPACK_FLOOR, None, "session.unpack_floor = \"7 MiB\""),
            Err("/c/config.toml:1: session.unpack_floor must be between 8 MiB and 2 GiB, got \"7 MiB\"".to_owned())
        );
    }

    #[test]
    fn the_unpack_ratio_is_64_to_4096_and_defaults_to_256() {
        assert_eq!(setting(&UNPACK_RATIO, None, ""), Ok(256));
        assert_eq!(setting(&UNPACK_RATIO, Some("64"), ""), Ok(64));
        assert_eq!(setting(&UNPACK_RATIO, Some("4096"), ""), Ok(4096));
        for text in ["63", "4097", "0", "-5", "wide", "64.5"] {
            assert_eq!(
                setting(&UNPACK_RATIO, Some(text), ""),
                Err(format!(
                    "BILBO_SESSION_UNPACK_RATIO must be a whole number from 64 to 4096, got \"{text}\""
                )),
                "{text}"
            );
        }
        assert_eq!(
            setting(&UNPACK_RATIO, None, "session.unpack_ratio = 4097"),
            Err("/c/config.toml:1: session.unpack_ratio must be a whole number from 64 to 4096, got 4097".to_owned())
        );
    }

    #[test]
    fn the_unpack_window_is_a_power_of_two_from_8_mib_to_2_gib_and_defaults_to_128_mib() {
        assert_eq!(setting(&UNPACK_WINDOW, None, ""), Ok(134_217_728));
        assert_eq!(
            setting(&UNPACK_WINDOW, None, "session.unpack_window = \"16 MiB\""),
            Ok(16 << 20)
        );
        assert_eq!(
            setting(
                &UNPACK_WINDOW,
                Some("32 MiB"),
                "session.unpack_window = \"16 MiB\""
            ),
            Ok(32 << 20)
        );
        for (text, bytes) in [("8 MiB", 8 << 20), ("2 GiB", 2 << 30), ("8388608", 8 << 20)] {
            assert_eq!(setting(&UNPACK_WINDOW, Some(text), ""), Ok(bytes), "{text}");
        }
        for text in ["100 MiB", "12 MiB", "4 MiB", "4 GiB", "0"] {
            assert_eq!(
                setting(&UNPACK_WINDOW, Some(text), ""),
                Err(format!(
                    "BILBO_SESSION_UNPACK_WINDOW must be a power of two between 8 MiB and 2 GiB, got \"{text}\""
                )),
                "{text}"
            );
        }
        assert_eq!(
            setting(&UNPACK_WINDOW, None, "session.unpack_window = \"12 MiB\""),
            Err("/c/config.toml:1: session.unpack_window must be a power of two between 8 MiB and 2 GiB, got \"12 MiB\"".to_owned())
        );
    }

    #[test]
    fn the_wide_fields_are_1_to_4096_and_default_to_32() {
        assert_eq!(setting(&WIDE_FIELDS, None, ""), Ok(32));
        assert_eq!(setting(&WIDE_FIELDS, Some("1"), ""), Ok(1));
        assert_eq!(setting(&WIDE_FIELDS, Some("4096"), ""), Ok(4096));
        for text in ["0", "4097", "-5", "wide", "32.5"] {
            assert_eq!(
                setting(&WIDE_FIELDS, Some(text), ""),
                Err(format!(
                    "BILBO_SESSION_WIDE_FIELDS must be a whole number from 1 to 4096, got \"{text}\""
                )),
                "{text}"
            );
        }
        assert_eq!(
            setting(&WIDE_FIELDS, None, "session.wide_fields = 4097"),
            Err("/c/config.toml:1: session.wide_fields must be a whole number from 1 to 4096, got 4097".to_owned())
        );
    }

    #[test]
    fn a_session_unpacks_up_to_the_window_it_is_built_with() {
        let name = PathBuf::from(format!("{}.zst", rollout()));
        assert_eq!(
            Session::default().unpack(&name, frame(25)),
            Ok(b"some bytes\nsome more bytes\n".to_vec())
        );
        let refusal = Session::new(128 << 20, 256, 16 << 20, 32)
            .unpack(&name, frame(25))
            .expect_err("refused");
        assert!(refusal.0.starts_with("cannot unpack: "), "{}", refusal.0);
        let refusal = Session::default()
            .unpack(&name, frame(28))
            .expect_err("refused");
        assert!(refusal.0.starts_with("cannot unpack: "), "{}", refusal.0);
        assert_eq!(
            Session::new(256 << 20, 256, 256 << 20, 32).unpack(&name, frame(28)),
            Ok(b"some bytes\nsome more bytes\n".to_vec())
        );
    }

    #[test]
    fn a_window_that_is_no_power_of_two_counts_as_the_one_below_and_never_under_8_mib() {
        let name = PathBuf::from(format!("{}.zst", rollout()));
        let unpack = |window: usize, log: u32| {
            Session::new(128 << 20, 256, window, 32).unpack(&name, frame(log))
        };
        let bytes = Ok(b"some bytes\nsome more bytes\n".to_vec());
        assert_eq!(unpack(24 << 20, 24), bytes);
        assert!(unpack(24 << 20, 25).is_err());
        for window in [12 << 20, 4 << 20, 0] {
            assert_eq!(unpack(window, 23), bytes, "{window}");
            assert!(unpack(window, 24).is_err(), "{window}");
        }
        let refusal = packed::unpack(&frame(23), u64::MAX, 40).expect_err("refused");
        assert!(refusal.0.starts_with("cannot unpack: "), "{}", refusal.0);
    }

    #[test]
    fn every_read_of_a_session_takes_an_object_to_a_table_at_its_wide_fields() {
        use crate::reader::Reader;
        let fields = |count: usize| {
            (0..count)
                .map(|n| format!("\"f{n}\":{n}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        let claude = format!(
            "{{\"type\":\"user\",\"timestamp\":\"2026-11-07T08:00:00Z\",\"message\":{{\"content\":\"hello\"}},{}}}\n",
            fields(37)
        );
        let arguments = format!("{{{}}}", fields(40)).replace('"', "\\\"");
        let codex = format!(
            "{{\"type\":\"response_item\",\"payload\":{{\"type\":\"function_call\",\"name\":\"t\",\"arguments\":\"{arguments}\"}},{}}}\n",
            fields(38)
        );
        let meta = format!(
            "{{\"type\":\"session_meta\",\"payload\":{{\"cwd\":\"/home/me/src/garden\",\"runtime_workspace_roots\":[\"/home/me/src/shed\"]}},{}}}\n",
            fields(38)
        );
        let (claude_records, codex_records) = ([claude.as_bytes()], [codex.as_bytes()]);
        let given = format!(
            "{{\"type\":\"attachment\",\"cwd\":\"/home/me/src/garden\",\"attachment\":{{\"type\":\"instructions\",\"files\":[{{\"type\":\"Project\",\"path\":\"/home/me/src/shed/CLAUDE.md\"}}]}},{}}}\n",
            fields(38)
        );
        let meta_records = [meta.as_bytes()];
        let given_records = [given.as_bytes()];
        for wide in [4, 5, 64] {
            let session = Session::new(128 << 20, 256, 128 << 20, wide);
            let tabled = |times: usize, what: &str| {
                let times = if wide == 64 { 0 } else { times };
                assert_eq!(
                    crate::session::json::tabled(),
                    vec![wide; times],
                    "{what} at {wide}"
                );
            };
            session.split(claude.as_bytes()).expect("a session");
            tabled(1, "split");
            assert!(!session.passages(&claude_records).is_empty());
            tabled(2, "claude passages");
            session.entry_labels(&claude_records);
            tabled(2, "claude labels");
            assert_eq!(
                session.entry_labels(&given_records),
                ["/home/me/src/garden", "/home/me/src/shed"]
            );
            tabled(2, "claude given labels");
            session.preface(&claude_records);
            tabled(1, "preface");
            assert!(!session.passages(&codex_records).is_empty());
            tabled(3, "codex passages");
            session.entry_labels(&codex_records);
            tabled(2, "codex labels");
            assert_eq!(
                session.entry_labels(&meta_records),
                ["/home/me/src/garden", "/home/me/src/shed"]
            );
            tabled(2, "codex meta labels");
        }
    }

    #[test]
    fn a_session_reads_the_same_at_any_wide_fields() {
        use crate::reader::Reader;
        let narrow = Session::new(128 << 20, 256, 128 << 20, 1);
        let wide = Session::default();
        for bytes in [CLAUDE, SUBAGENT, CODEX, CURSOR] {
            let records: Vec<&[u8]> = bytes.split_inclusive(|&byte| byte == b'\n').collect();
            assert!(!wide.passages(&records).is_empty());
            assert_eq!(narrow.passages(&records), wide.passages(&records));
            assert_eq!(narrow.entry_labels(&records), wide.entry_labels(&records));
            assert_eq!(narrow.preface(&records), wide.preface(&records));
            assert_eq!(narrow.split(bytes), wide.split(bytes));
        }
    }

    #[test]
    fn a_session_built_with_a_lower_floor_or_ratio_refuses_what_the_default_keeps() {
        let name = PathBuf::from(format!("{}.zst", rollout()));
        let first = CODEX
            .split_inclusive(|&byte| byte == b'\n')
            .next()
            .expect("a line");
        let mut feeds = first.to_vec();
        feeds.resize(first.len() + (1 << 20), b'\n');
        let feeds = zstd::bulk::compress(&feeds, 3).expect("packs");
        assert!(Session::default().unpack(&name, feeds.clone()).is_ok());
        assert_eq!(
            Session::new(8 << 20, 256, 128 << 20, 32)
                .unpack(&name, feeds)
                .err(),
            Some(Refusal(
                "would hold more than 8388608 bytes unpacked".to_owned()
            ))
        );

        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut noise = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            u8::try_from(state & 0xff).expect("a byte")
        };
        let mut hard = first.to_vec();
        hard.extend((0..256 << 10).map(|_| match noise() {
            b'\n' => b'x',
            byte => byte,
        }));
        hard.resize(hard.len() + 600_000, b'\n');
        let hard = zstd::bulk::compress(&hard, 3).expect("packs");
        assert!(
            Session::new(8 << 20, 256, 128 << 20, 32)
                .unpack(&name, hard.clone())
                .is_ok()
        );
        assert_eq!(
            Session::new(8 << 20, 64, 128 << 20, 32)
                .unpack(&name, hard)
                .err()
                .map(|refusal| refusal.0.starts_with("would hold more than ")),
            Some(true)
        );
    }

    const CLAUDE_FOLDERS: &[u8] =
        include_bytes!("../../fixtures/session/7d1e4b9a-3c5f-4a2e-8b6d-0f9e1c2a3b4d.jsonl");
    const CODEX_FOLDERS: &[u8] = include_bytes!(
        "../../fixtures/session/rollout-2026-11-08T10-00-00-019a6c4d-3e5f-7a71-9b2c-4d6e8fa0b1c3.jsonl"
    );
    const CODEX_LONG: &[u8] = include_bytes!(
        "../../fixtures/session/rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl"
    );
    const CLAUDE_LONG: &[u8] =
        include_bytes!("../../fixtures/session/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl");

    fn labels_of(bytes: &[u8]) -> Vec<String> {
        use crate::reader::Reader;
        let records: Vec<&[u8]> = bytes.split_inclusive(|&byte| byte == b'\n').collect();
        Session::default().entry_labels(&records)
    }

    #[test]
    fn a_claude_session_gives_each_cwd_its_added_directories_and_the_folders_it_was_given() {
        assert_eq!(
            labels_of(CLAUDE_FOLDERS),
            [
                "/home/me/src/garden",
                "/home/me/notes",
                "/home/me/src/shed",
                "/home/me/src/garden/beds",
                "/home/me/src/greenhouse",
                "/home/me/src/garden/hedges",
                "/home/me/src/nursery",
                "/home/me/src/nursery/seedlings/trays",
                "/home/me/src/nursery/seedlings/trays/oak",
            ]
        );
    }

    #[test]
    fn a_codex_session_gives_its_cwds_and_the_workspace_roots_of_its_meta() {
        assert_eq!(
            labels_of(CODEX_FOLDERS),
            [
                "/home/me/src/garden",
                "/home/me/src/apiary",
                "/home/me",
                "/home/me/src/shed",
            ]
        );
    }

    #[test]
    fn every_session_meta_gives_its_roots_and_no_other_line_does() {
        let bytes = [
            &br#"{"type":"session_meta","payload":{"cwd":"/home/me/src/garden","runtime_workspace_roots":["/home/me/src/shed"]}}"#[..],
            b"\n",
            br#"{"type":"turn_context","payload":{"runtime_workspace_roots":["/home/me/src/orchard"]}}"#,
            b"\n",
            br#"{"type":"response_item","payload":{"runtime_workspace_roots":["/home/me/src/pond"]}}"#,
            b"\n",
            br#"{"type":"session_meta","runtime_workspace_roots":["/home/me/src/barn"],"payload":{"id":"a"}}"#,
            b"\n",
            br#"{"type":"session_meta","payload":{"runtime_workspace_roots":["/home/me/src/greenhouse","/home/me/src/shed"]}}"#,
            b"\n",
        ]
        .concat();
        assert_eq!(
            labels_of(&bytes),
            [
                "/home/me/src/garden",
                "/home/me/src/shed",
                "/home/me/src/greenhouse",
            ]
        );
    }

    #[test]
    fn workspace_roots_of_another_shape_give_no_label() {
        let long: String = "/ab".repeat(100);
        let replaced = bilbo_store::opaque::placeholder(&long).expect("a long folder is replaced");
        let over = format!("/home/me/src/{}", "a".repeat(MAX_ENTRY_LABEL_BYTES + 1));
        let mut text = String::new();
        for roots in [
            "null",
            "\"/home/me/src/orchard\"",
            "7",
            "{\"a\":\"/home/me/src/pond\"}",
            "[]",
        ] {
            text.push_str(&format!(
                "{{\"type\":\"session_meta\",\"payload\":{{\"runtime_workspace_roots\":{roots}}}}}\n"
            ));
        }
        text.push_str(&format!(
            "{{\"type\":\"session_meta\",\"payload\":{{\"runtime_workspace_roots\":[7,null,[\"/home/me/src/barn\"],{{\"a\":\"/home/me/src/pond\"}},\"\",\"{replaced}\",\"{over}\",\"/home/me/src/shed\"]}}}}\n"
        ));
        assert_eq!(labels_of(text.as_bytes()), ["/home/me/src/shed"]);
    }

    #[test]
    fn the_older_fixtures_give_their_one_cwd_and_cursor_gives_none() {
        for bytes in [CLAUDE, CLAUDE_LONG, SUBAGENT, CODEX, CODEX_LONG] {
            assert_eq!(labels_of(bytes), ["/home/me/src/garden"]);
        }
        assert!(labels_of(CURSOR).is_empty());
        assert!(labels_of(NONE).is_empty());
        assert!(labels_of(b"").is_empty());
    }

    #[test]
    fn a_cursor_record_with_a_cwd_gives_it() {
        let line = br#"{"role":"user","cwd":"/home/me/src/garden","message":{"content":[{"type":"text","text":"Water the beds."}]}}"#;
        let bytes = [CURSOR, line.as_slice(), b"\n"].concat();
        let records = bytes.split_inclusive(|&byte| byte == b'\n');
        assert_eq!(
            crate::session::dialect::sniff(records, 32),
            Some(crate::session::dialect::Dialect::Cursor)
        );
        assert_eq!(labels_of(&bytes), ["/home/me/src/garden"]);
    }

    #[test]
    fn a_record_that_is_no_json_object_or_whose_cwd_is_no_text_gives_nothing() {
        let bytes = [
            &b"{\"type\":\"user\",\"cwd\":12,\"message\":{\"content\":\"a\"}}\n"[..],
            b"{\"type\":\"user\",\"cwd\":[\"/a\"],\"message\":{\"content\":\"a\"}}\n",
            b"{\"type\":\"user\",\"cwd\":\"\",\"message\":{\"content\":\"a\"}}\n",
            b"{\"type\":\"user\",\"cwd\":null,\"message\":{\"content\":\"a\"}}\n",
            b"[\"/b\"]\n",
            b"7\n",
            b"{\"type\":\"user\",\"cwd\":\"/c\" broken\n",
            b"{\"type\":\"attachment\",\"attachment\":{\"type\":\"environment\",\"snapshot\":{\"additionalWorkingDirectories\":[3,\"\",null,\"/d\"]}}}\n",
            b"{\"type\":\"attachment\",\"attachment\":{\"type\":\"environment\",\"snapshot\":{\"additionalWorkingDirectories\":\"/e\"}}}\n",
        ]
        .concat();
        assert_eq!(labels_of(&bytes), ["/d"]);
        let codex = [
            &b"{\"type\":\"session_meta\",\"payload\":{\"cwd\":4}}\n"[..],
            b"{\"type\":\"turn_context\",\"payload\":{\"cwd\":\"\"}}\n",
            b"{\"type\":\"turn_context\",\"payload\":\"/f\"}\n",
            b"{\"type\":\"turn_context\",\"payload\":{}}\n",
        ]
        .concat();
        assert!(labels_of(&codex).is_empty());
    }

    #[test]
    fn a_folder_the_store_replaced_gives_no_label() {
        let long: String = "/ab".repeat(100);
        let replaced = bilbo_store::opaque::placeholder(&long).expect("a long folder is replaced");
        let claude = format!(
            "{{\"type\":\"user\",\"cwd\":\"{replaced}\",\"message\":{{\"content\":\"a\"}}}}\n\
             {{\"type\":\"user\",\"cwd\":\"/home/me/a\",\"message\":{{\"content\":\"b\"}}}}\n\
             {{\"type\":\"attachment\",\"attachment\":{{\"type\":\"environment\",\"snapshot\":{{\"additionalWorkingDirectories\":[\"{replaced}\",\"/home/me/b\"]}}}}}}\n"
        );
        assert_eq!(labels_of(claude.as_bytes()), ["/home/me/a", "/home/me/b"]);
        let codex = format!(
            "{{\"type\":\"turn_context\",\"payload\":{{\"cwd\":\"{replaced}\"}}}}\n\
             {{\"type\":\"turn_context\",\"payload\":{{\"cwd\":\"/home/me/c\"}}}}\n"
        );
        assert_eq!(labels_of(codex.as_bytes()), ["/home/me/c"]);
    }

    fn instructions(cwd: &str, files: &[(&str, &str)]) -> String {
        let files = files
            .iter()
            .map(|(kind, path)| {
                format!("{{\"type\":\"{kind}\",\"path\":\"{path}\",\"content\":\"A note.\"}}")
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"type\":\"attachment\",\"cwd\":\"{cwd}\",\"attachment\":{{\"type\":\"instructions\",\"files\":[{files}]}}}}\n"
        )
    }

    #[test]
    fn a_folder_above_the_cwd_of_its_record_is_not_given() {
        const GARDEN: &str = "/home/me/src/garden";
        for (cwd, path, given) in [
            (GARDEN, "/home/me/src/garden/CLAUDE.md", None),
            (GARDEN, "/home/me/src/CLAUDE.md", None),
            (GARDEN, "/home/me/CLAUDE.md", None),
            (GARDEN, "/CLAUDE.md", None),
            (
                GARDEN,
                "/home/me/src/garden/beds/CLAUDE.md",
                Some("/home/me/src/garden/beds"),
            ),
            (
                GARDEN,
                "/home/me/src/shed/CLAUDE.md",
                Some("/home/me/src/shed"),
            ),
            (
                GARDEN,
                "/home/me/src/gard/CLAUDE.md",
                Some("/home/me/src/gard"),
            ),
            (
                GARDEN,
                "/home/me/src/garden-tools/CLAUDE.md",
                Some("/home/me/src/garden-tools"),
            ),
            (GARDEN, "/Home/me/CLAUDE.md", Some("/Home/me")),
            ("/home/me/src/garden/", "/home/me/src/CLAUDE.md", None),
            (
                "/home/me/src/garden/",
                "/home/me/src/garden/CLAUDE.md",
                Some("/home/me/src/garden"),
            ),
            (GARDEN, "/home/me//src/CLAUDE.md", None),
            (
                GARDEN,
                "/home/me/src/shed/CLAUDE.md/",
                Some("/home/me/src/shed"),
            ),
            (GARDEN, "garden/CLAUDE.md", Some("garden")),
            (GARDEN, "home/me/CLAUDE.md", Some("home/me")),
        ] {
            let mut labels = vec![cwd.to_owned()];
            labels.extend(given.map(str::to_owned));
            assert_eq!(
                labels_of(instructions(cwd, &[("Project", path)]).as_bytes()),
                labels,
                "{cwd} {path}"
            );
        }

        let long = format!(
            "/home/me/src/garden/{}",
            "a".repeat(MAX_ENTRY_LABEL_BYTES + 1)
        );
        let both = [
            ("Project", "/home/me/src/garden/CLAUDE.md"),
            ("Project", "/home/me/src/shed/CLAUDE.md"),
        ];
        assert_eq!(
            labels_of(instructions(&long, &both).as_bytes()),
            ["/home/me/src/shed"]
        );

        let subagent = instructions(
            "/home/me/src/garden",
            &[("Project", "/home/me/src/shed/CLAUDE.md")],
        )
        .replace(
            "\"type\":\"attachment\"",
            "\"type\":\"attachment\",\"isSidechain\":true,\"agentId\":\"a1b2c3d4e5f60718\"",
        );
        assert_eq!(
            labels_of(subagent.as_bytes()),
            ["/home/me/src/garden", "/home/me/src/shed"]
        );

        let twice = [
            instructions("/home/me/src/garden/beds", &both),
            instructions("/home/me/src/shed/bench", &both),
        ]
        .concat();
        assert_eq!(
            labels_of(twice.as_bytes()),
            [
                "/home/me/src/garden/beds",
                "/home/me/src/shed",
                "/home/me/src/shed/bench",
                "/home/me/src/garden",
            ]
        );
    }

    #[test]
    fn a_file_kept_in_a_claude_folder_stands_for_the_folder_that_holds_it() {
        const GARDEN: &str = "/home/me/src/garden";
        for (path, given) in [
            ("/home/me/src/garden/.claude/CLAUDE.md", None),
            ("/home/me/src/garden/.claude/rules/tools.md", None),
            ("/home/me/src/garden/.claude/rules/beds/soil/tools.md", None),
            ("/home/me/src/.claude/CLAUDE.md", None),
            ("/home/me/src/.claude/rules/fences.md", None),
            ("/home/me/.claude/CLAUDE.md", None),
            (
                "/home/me/src/nursery/.claude/CLAUDE.md",
                Some("/home/me/src/nursery"),
            ),
            (
                "/home/me/src/nursery/.claude/rules/pots.md",
                Some("/home/me/src/nursery"),
            ),
            (
                "/home/me/src/garden/beds/.claude/CLAUDE.md",
                Some("/home/me/src/garden/beds"),
            ),
            (
                "/home/me/src/garden/.claude/skills/pruning/CLAUDE.md",
                Some("/home/me/src/garden/.claude/skills/pruning"),
            ),
            (
                "/home/me/src/shed/.claude/notes/rules/a.md",
                Some("/home/me/src/shed/.claude/notes/rules"),
            ),
            (
                "/home/me/src/shed/rules/CLAUDE.md",
                Some("/home/me/src/shed/rules"),
            ),
            (
                "/home/me/src/shed/.claudette/CLAUDE.md",
                Some("/home/me/src/shed/.claudette"),
            ),
            (
                "/home/me/src/shed/.Claude/CLAUDE.md",
                Some("/home/me/src/shed/.Claude"),
            ),
            (
                "/home/me/src/shed/.claude/Rules/a.md",
                Some("/home/me/src/shed/.claude/Rules"),
            ),
            (
                "/home/me/src/shed/.claude/.claude/CLAUDE.md",
                Some("/home/me/src/shed/.claude"),
            ),
            (
                "/home/me/src/shed/.claude/rules/a/.claude/CLAUDE.md",
                Some("/home/me/src/shed/.claude/rules/a"),
            ),
            (
                "/home/me/src/shed/.claude/rules/a/.claude/rules/b/c.md",
                Some("/home/me/src/shed/.claude/rules/a"),
            ),
            (
                "/home/me/src/shed/.claude//CLAUDE.md",
                Some("/home/me/src/shed"),
            ),
            ("/home/me/src/shed/.claude/rules", Some("/home/me/src/shed")),
            ("/home/me/src/shed/.claude", Some("/home/me/src/shed")),
            ("/.claude/CLAUDE.md", None),
            (".claude/CLAUDE.md", None),
            (".claude/rules/a.md", None),
            ("shed/.claude/CLAUDE.md", Some("shed")),
            ("shed/.claude/rules/f.md", Some("shed")),
            (
                "/home/me/src/nursery/.claude/rules/lang/rules/x.md",
                Some("/home/me/src/nursery"),
            ),
            (
                "/home/me/src/shed/x.claude/CLAUDE.md",
                Some("/home/me/src/shed/x.claude"),
            ),
            (
                "/home/me/src/shed/.claude/rules/a/b/c/t.md",
                Some("/home/me/src/shed"),
            ),
            (
                "/home/me/src/shed/.claude//rules/a.md",
                Some("/home/me/src/shed"),
            ),
            (
                "/home/me//src/shed/.claude/CLAUDE.md",
                Some("/home/me//src/shed"),
            ),
            (
                "/home/me/src/shed/.claude/rules2/a.md",
                Some("/home/me/src/shed/.claude/rules2"),
            ),
            (
                "/home/me/src/shed/.claude/myrules/a.md",
                Some("/home/me/src/shed/.claude/myrules"),
            ),
            (
                "/home/me/src/shed/.claude/rules/a/.claude/skills/s/CLAUDE.md",
                Some("/home/me/src/shed"),
            ),
            (
                "/home/me/src/shed/.claude/./rules/a.md",
                Some("/home/me/src/shed"),
            ),
            (
                "/home/me/src/shed/.claude/.claude/rules/a.md",
                Some("/home/me/src/shed/.claude"),
            ),
        ] {
            let mut labels = vec![GARDEN.to_owned()];
            labels.extend(given.map(str::to_owned));
            assert_eq!(
                labels_of(instructions(GARDEN, &[("Project", path)]).as_bytes()),
                labels,
                "{path}"
            );
        }

        assert_eq!(
            labels_of(instructions("/.", &[("Project", "/.claude/CLAUDE.md")]).as_bytes()),
            ["/.", "/"]
        );

        let deep = format!("/home/me/src/shed/.claude/rules{}/t.md", "/a".repeat(2048));
        assert_eq!(
            labels_of(instructions(GARDEN, &[("Project", &deep)]).as_bytes()),
            [GARDEN, "/home/me/src/shed"]
        );
    }

    #[test]
    fn a_cwd_or_an_added_directory_in_a_claude_folder_stays_as_written() {
        let text = "{\"type\":\"attachment\",\"cwd\":\"/home/me/src/garden/.claude\",\"attachment\":{\"type\":\"environment\",\"snapshot\":{\"additionalWorkingDirectories\":[\"/home/me/src/shed/.claude/rules\"]}}}\n";
        assert_eq!(
            labels_of(text.as_bytes()),
            [
                "/home/me/src/garden/.claude",
                "/home/me/src/shed/.claude/rules"
            ]
        );
    }

    #[test]
    fn only_the_project_files_of_an_instructions_attachment_give_a_folder() {
        let mut text = instructions(
            "/home/me/src/garden",
            &[
                ("User", "/home/me/.claude/CLAUDE.md"),
                (
                    "AutoMem",
                    "/home/me/.claude/projects/-home-me-src-garden/memory/MEMORY.md",
                ),
                ("Other", "/home/me/src/a/CLAUDE.md"),
                ("project", "/home/me/src/b/CLAUDE.md"),
                ("Project", "/home/me/src/greenhouse/AGENTS.md"),
            ],
        );
        for line in [
            r#"{"type":"attachment","cwd":"/home/me/src/garden","attachment":{"type":"nested_memory","path":"/home/me/src/c/CLAUDE.md","displayPath":"../c/CLAUDE.md","content":{"type":"Project","path":"/home/me/src/c/CLAUDE.md","content":"Keep the compost covered.","contentDiffersFromDisk":false}}}"#,
            r#"{"type":"attachment","cwd":"/home/me/src/garden","attachment":{"type":"nested_memory","files":[{"type":"Project","path":"/home/me/src/d/CLAUDE.md"}]}}"#,
            r#"{"type":"attachment","cwd":"/home/me/src/garden","attachment":{"files":[{"type":"Project","path":"/home/me/src/e/CLAUDE.md"}]}}"#,
            r#"{"type":"user","cwd":"/home/me/src/garden","attachment":{"type":"instructions","files":[{"type":"Project","path":"/home/me/src/f/CLAUDE.md"}]}}"#,
        ] {
            text.push_str(line);
            text.push('\n');
        }
        assert_eq!(
            labels_of(text.as_bytes()),
            ["/home/me/src/garden", "/home/me/src/greenhouse"]
        );
    }

    #[test]
    fn an_instructions_attachment_of_another_shape_gives_no_label() {
        let long: String = "/ab".repeat(100);
        let replaced = bilbo_store::opaque::placeholder(&long).expect("a long folder is replaced");
        let media =
            bilbo_store::opaque::placeholder(&format!("data:image/png;base64,{}", "Z".repeat(300)))
                .expect("a data URI is replaced");
        assert!(media.contains('/'));
        let over = format!("/home/me/src/{}", "a".repeat(MAX_ENTRY_LABEL_BYTES + 1));
        let head = "{\"type\":\"attachment\",\"cwd\":\"/home/me/src/garden\",\"attachment\":";
        let mut text = String::new();
        for attachment in [
            "\"text\"",
            "7",
            "null",
            "[]",
            "{\"type\":3}",
            "{\"type\":\"instructions\"}",
            "{\"type\":\"instructions\",\"files\":null}",
            "{\"type\":\"instructions\",\"files\":\"/home/me/src/orchard/CLAUDE.md\"}",
            "{\"type\":\"instructions\",\"files\":{\"type\":\"Project\",\"path\":\"/home/me/src/pond/CLAUDE.md\"}}",
        ] {
            text.push_str(&format!("{head}{attachment}}}\n"));
        }
        let files = [
            "7".to_owned(),
            "\"/home/me/src/orchard/CLAUDE.md\"".to_owned(),
            "null".to_owned(),
            "[{\"type\":\"Project\",\"path\":\"/home/me/src/pond/CLAUDE.md\"}]".to_owned(),
            "{\"path\":\"/home/me/src/barn/CLAUDE.md\"}".to_owned(),
            "{\"type\":4,\"path\":\"/home/me/src/barn/CLAUDE.md\"}".to_owned(),
            "{\"type\":\"Project\"}".to_owned(),
            "{\"type\":\"Project\",\"path\":5}".to_owned(),
            "{\"type\":\"Project\",\"path\":null}".to_owned(),
            "{\"type\":\"Project\",\"path\":\"\"}".to_owned(),
            "{\"type\":\"Project\",\"path\":\"CLAUDE.md\"}".to_owned(),
            "{\"type\":\"Project\",\"path\":\"/\"}".to_owned(),
            format!("{{\"type\":\"Project\",\"path\":\"{replaced}\"}}"),
            format!("{{\"type\":\"Project\",\"path\":\"{media}\"}}"),
            format!("{{\"type\":\"Project\",\"path\":\"{over}/CLAUDE.md\"}}"),
            "{\"type\":\"Project\",\"path\":\"/home/me/src/shed/CLAUDE.md\"}".to_owned(),
        ]
        .join(",");
        text.push_str(&format!(
            "{head}{{\"type\":\"instructions\",\"files\":[{files}]}}}}\n"
        ));
        assert_eq!(
            labels_of(text.as_bytes()),
            ["/home/me/src/garden", "/home/me/src/shed"]
        );
    }

    #[test]
    fn an_instructions_attachment_whose_record_has_no_cwd_gives_no_folder() {
        let replaced = bilbo_store::opaque::placeholder(&"/ab".repeat(100))
            .expect("a long folder is replaced");
        let files = "\"attachment\":{\"type\":\"instructions\",\"files\":[{\"type\":\"Project\",\"path\":\"/home/me/src/shed/CLAUDE.md\"}]}";
        let mut text =
            "{\"type\":\"user\",\"cwd\":\"/home/me/src/garden\",\"message\":{\"content\":\"a\"}}\n"
                .to_owned();
        for cwd in [
            String::new(),
            "\"cwd\":7,".to_owned(),
            "\"cwd\":null,".to_owned(),
            "\"cwd\":\"\",".to_owned(),
            format!("\"cwd\":\"{replaced}\","),
        ] {
            text.push_str(&format!("{{\"type\":\"attachment\",{cwd}{files}}}\n"));
        }
        text.push_str(&instructions(
            "/home/me/src/garden",
            &[("Project", "/home/me/src/greenhouse/CLAUDE.md")],
        ));
        assert_eq!(
            labels_of(text.as_bytes()),
            ["/home/me/src/garden", "/home/me/src/greenhouse"]
        );
    }

    #[test]
    fn no_record_makes_a_reader_fail_over_its_labels() {
        use crate::reader::Reader;
        let lines: Vec<&[u8]> = [CLAUDE_FOLDERS, CODEX_FOLDERS]
            .into_iter()
            .flat_map(|file| file.split_inclusive(|&byte| byte == b'\n'))
            .collect();
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
        let mut counted = 0;
        for case in 0..4000 {
            let records: Vec<Vec<u8>> = (0..dice.below(7))
                .map(|_| match dice.below(5) {
                    0 => dice.bytes(80),
                    1 => lines[dice.below(lines.len())].to_vec(),
                    _ => {
                        let line = lines[dice.below(lines.len())];
                        dice.spoiled(line)
                    }
                })
                .collect();
            let records: Vec<&[u8]> = records.iter().map(Vec::as_slice).collect();
            for labels in [
                Session::default().entry_labels(&records),
                crate::session::claude::read::labels(&records, 32),
                crate::session::codex::read::labels(&records, 32),
            ] {
                assert!(labels.len() <= MAX_ENTRY_LABELS, "case {case}");
                for (at, label) in labels.iter().enumerate() {
                    assert!(
                        !label.is_empty()
                            && label.len() <= MAX_ENTRY_LABEL_BYTES
                            && !bilbo_store::opaque::is_placeholder(label)
                            && !labels[..at].contains(label),
                        "case {case}: {label}"
                    );
                }
                counted += labels.len();
            }
        }
        assert!(
            counted > 4000,
            "the cases still reach the readers: {counted}"
        );
    }

    #[test]
    fn an_attachment_of_another_type_gives_nothing() {
        let bytes = [
            &b"{\"type\":\"attachment\",\"attachment\":{\"type\":\"hook_success\",\"snapshot\":{\"additionalWorkingDirectories\":[\"/a\"]}}}\n"[..],
            b"{\"type\":\"user\",\"attachment\":{\"type\":\"environment\",\"snapshot\":{\"additionalWorkingDirectories\":[\"/b\"]}},\"message\":{\"content\":\"a\"}}\n",
            b"{\"type\":\"attachment\",\"attachment\":{\"snapshot\":{\"additionalWorkingDirectories\":[\"/c\"]}}}\n",
        ]
        .concat();
        assert!(labels_of(&bytes).is_empty());
    }
    #[test]
    fn the_records_of_a_files_first_bytes_are_the_same_whatever_follows() {
        let kind = Session::default();
        let packed = |name: &str, bytes: &[u8]| {
            kind.unpack(Path::new(name), bytes.to_vec())
                .expect("a packed fixture")
        };
        let rollout_two = include_bytes!(
            "../../fixtures/session/rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl"
        );
        let rollout_two_packed = include_bytes!(
            "../../fixtures/session/rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl.zst"
        );
        let rollout_three = include_bytes!(
            "../../fixtures/session/rollout-2026-11-08T10-00-00-019a6c4d-3e5f-7a71-9b2c-4d6e8fa0b1c3.jsonl"
        );
        let long =
            include_bytes!("../../fixtures/session/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl");
        let folder =
            include_bytes!("../../fixtures/session/7d1e4b9a-3c5f-4a2e-8b6d-0f9e1c2a3b4d.jsonl");
        let unpacked_one = packed(
            "rollout-2026-11-06T09-10-00-019a4f2e-7c1d-7b3a-9e55-2d8c41f0a6b7.jsonl.zst",
            CODEX_PACKED,
        );
        let unpacked_two = packed(
            "rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl.zst",
            rollout_two_packed,
        );
        for (name, bytes) in [
            ("claude", CLAUDE),
            ("long", long),
            ("folder", folder),
            ("subagent", SUBAGENT),
            ("codex", CODEX),
            ("codex two", rollout_two),
            ("codex three", rollout_three),
            ("cursor", CURSOR),
            ("agy", AGY),
            ("agy subagent", AGY_SUBAGENT),
            ("codex unpacked", unpacked_one.as_slice()),
            ("codex two unpacked", unpacked_two.as_slice()),
        ] {
            crate::fake::prefixes_split_alike(&kind, name, bytes);
        }
    }

    const MARKER: &[u8] = include_bytes!("../../fixtures/session/agy-subagent.json");
    const BRAIN: &str = "/h/.gemini/antigravity-cli/brain";
    const P: &str = "3f9d2c1a-6b7e-4f50-8a21-9c4d5e6f7a8b";
    const C: &str = "1a7c0e5d-2b3f-4c68-9d70-1e2f3a4b5c6d";
    const N: &str = "b28d1f6e-3c40-4d79-8e81-2f3a4b5c6d7e";
    const D: &str = "5b8e2a1c-7d4f-4a90-8c13-0e1f2a3b4c5d";
    const E: &str = "6c9f3b2d-8e5a-4ba1-9d24-1f2a3b4c5d6e";
    const F: &str = "7da04c3e-9f6b-4cb2-8e35-2a3b4c5d6e7f";
    const G: &str = "8eb15d4f-a07c-4dc3-9f46-3b4c5d6e7f80";
    const A: &str = "9fc26e50-b18d-4ed4-8a57-4c5d6e7f8091";
    const B: &str = "a0d37f61-c29e-4fe5-9b68-5d6e7f8091a2";
    const Q: &str = "0e5a7d28-3b1c-4f90-8a42-7d6e5f4a3b2c";

    fn t(id: &str) -> String {
        format!("{BRAIN}/{id}/.system_generated/logs/transcript_full.jsonl")
    }

    fn sg(id: &str) -> String {
        format!("{BRAIN}/{id}/.system_generated")
    }

    fn agy_tree() -> Memory {
        Memory::new()
            .file(t(P), AGY)
            .file(format!("{}/logs/transcript.jsonl", sg(P)), AGY)
            .file(
                format!("{}/logs/chunks/transcript_full/1.jsonl", sg(P)),
                AGY,
            )
            .file(format!("{}/logs/chunks/{D}.jsonl", sg(P)), CLAUDE)
            .file(format!("{}/steps/3/output.txt", sg(P)), "out")
            .file(format!("{}/steps/3/content.md", sg(P)), "# a\nb\n")
            .file(format!("{}/tasks/task-1.log", sg(P)), "log")
            .file(format!("{}/messages/{E}.json", sg(P)), "{}")
            .file(format!("{}/subagents/{C}.json", sg(P)), MARKER)
            .file(format!("{BRAIN}/{P}/.user_uploaded/{E}.jsonl"), CLAUDE)
            .file(format!("{BRAIN}/{P}/scratch/{F}.jsonl"), CLAUDE)
            .file(format!("{BRAIN}/{P}/scratch/notes.md"), "notes")
            .file(t(C), AGY_SUBAGENT)
            .folder(sg(N))
            .file(format!("{BRAIN}/notes.txt"), "x")
            .file(format!("{BRAIN}/.hidden/{E}.jsonl"), CLAUDE)
            .file(
                format!("/h/.gemini/antigravity-cli/conversations/{P}.db"),
                "db",
            )
    }

    fn claims_of(files: &dyn Files, target: &str) -> crate::kind::Claims {
        Session::default().claims(files, Path::new(target))
    }

    fn parent_of(files: &dyn Files, target: &str, label: &str) -> Option<PathBuf> {
        claims_of(files, target)
            .entries
            .iter()
            .find(|claim| claim.label() == Path::new(label))
            .and_then(|claim| claim.belongs_to().map(Path::to_path_buf))
    }

    #[test]
    fn each_target_of_the_one_tree_claims_what_the_base_claims_and_the_transcript() {
        let files = agy_tree();
        let root = "/h/.gemini/antigravity-cli";
        let scratch = format!("{BRAIN}/{P}/scratch/{F}.jsonl");
        let chunk = format!("{}/logs/chunks/{D}.jsonl", sg(P));
        let user = format!("{BRAIN}/{P}/.user_uploaded/{E}.jsonl");
        let rows: Vec<(String, Vec<String>, Vec<String>)> = vec![
            (
                root.to_owned(),
                vec![scratch.clone()],
                vec![t(P), scratch.clone(), t(C)],
            ),
            (
                BRAIN.to_owned(),
                vec![scratch.clone()],
                vec![t(P), scratch.clone(), t(C)],
            ),
            (
                format!("{BRAIN}/{P}"),
                vec![scratch.clone()],
                vec![t(P), scratch.clone()],
            ),
            (sg(P), vec![chunk.clone()], vec![t(P), chunk.clone()]),
            (
                format!("{}/logs", sg(P)),
                vec![chunk.clone()],
                vec![t(P), chunk.clone()],
            ),
            (
                format!("{}/logs/chunks", sg(P)),
                vec![chunk.clone()],
                vec![chunk.clone()],
            ),
            (format!("{}/steps/3", sg(P)), vec![], vec![]),
            (format!("{}/tasks", sg(P)), vec![], vec![]),
            (format!("{}/messages", sg(P)), vec![], vec![]),
            (format!("{}/subagents", sg(P)), vec![], vec![]),
            (
                format!("{BRAIN}/{P}/scratch"),
                vec![scratch.clone()],
                vec![scratch.clone()],
            ),
            (
                format!("{BRAIN}/{P}/.user_uploaded"),
                vec![user.clone()],
                vec![user],
            ),
            (format!("{BRAIN}/{C}"), vec![], vec![t(C)]),
            (format!("{BRAIN}/{N}"), vec![], vec![]),
            (t(P), vec![], vec![t(P)]),
            (format!("{}/logs/transcript.jsonl", sg(P)), vec![], vec![]),
            (chunk.clone(), vec![chunk.clone()], vec![chunk]),
            (scratch.clone(), vec![scratch.clone()], vec![scratch]),
        ];
        for (target, base, after) in rows {
            let claims = claims_of(&files, &target);
            let found: Vec<String> = claims
                .entries
                .iter()
                .map(|claim| claim.label().to_str().unwrap_or_default().to_owned())
                .collect();
            assert_eq!(found, after, "{target}");
            let without: Vec<String> = found
                .iter()
                .filter(|label| label.ends_with("transcript_full.jsonl"))
                .cloned()
                .collect();
            assert_eq!(
                found
                    .iter()
                    .filter(|label| !without.contains(label))
                    .cloned()
                    .collect::<Vec<_>>(),
                base,
                "{target}"
            );
            assert!(claims.refused.is_empty(), "{target}");
            for claim in &claims.entries {
                let wanted = (claim.label() == Path::new(&t(C))).then(|| PathBuf::from(t(P)));
                assert_eq!(
                    claim.belongs_to().map(Path::to_path_buf),
                    wanted,
                    "{target}"
                );
            }
        }
    }

    #[test]
    fn a_transcript_is_claimed_as_its_one_plain_file() {
        let claims = claims_of(&agy_tree(), BRAIN);
        let claim = &claims.entries[0];
        assert_eq!(claim.files(), [PathBuf::from(t(P))]);
    }

    #[test]
    fn claims_keep_the_walks_order_across_two_groups() {
        let mut files = agy_tree();
        let inner = format!("{BRAIN}/0");
        files = files
            .file(t(C), AGY_SUBAGENT)
            .file(
                format!("{inner}/{P}/.system_generated/logs/transcript_full.jsonl"),
                AGY,
            )
            .file(
                format!("{inner}/{C}/.system_generated/logs/transcript_full.jsonl"),
                AGY_SUBAGENT,
            )
            .file(
                format!("{inner}/{P}/.system_generated/subagents/{C}.json"),
                MARKER,
            );
        let inner_p = format!("{inner}/{P}/.system_generated/logs/transcript_full.jsonl");
        let inner_c = format!("{inner}/{C}/.system_generated/logs/transcript_full.jsonl");
        let found = claimed(&files, BRAIN);
        let transcripts: Vec<&String> = found
            .iter()
            .filter(|label| label.ends_with("transcript_full.jsonl"))
            .collect();
        assert_eq!(transcripts, [&inner_p, &t(P), &inner_c, &t(C)]);
        assert_eq!(
            parent_of(&files, BRAIN, &inner_c),
            Some(PathBuf::from(&inner_p))
        );
        assert_eq!(parent_of(&files, BRAIN, &t(C)), Some(PathBuf::from(t(P))));
    }

    #[test]
    fn a_parent_is_claimed_before_a_child_that_sorts_before_it() {
        assert!(C < P);
        let found = claimed(&agy_tree(), BRAIN);
        let at = |label: String| found.iter().position(|found| *found == label).unwrap();
        assert!(at(t(P)) < at(t(C)));
    }

    #[test]
    fn a_uuid_folder_with_no_system_generated_is_walked_as_before() {
        let files = Memory::new().file(format!("{BRAIN}/{N}/x/{F}.jsonl"), CLAUDE);
        assert_eq!(claimed(&files, BRAIN), [format!("{BRAIN}/{N}/x/{F}.jsonl")]);
    }

    #[test]
    fn no_link_is_followed_to_a_transcript_or_to_a_marker() {
        let scratch = format!("{BRAIN}/{P}/scratch/{F}.jsonl");
        let cases: Vec<(&str, Memory, Vec<String>, Option<PathBuf>)> = vec![
            (
                "logs",
                agy_tree().other(format!("{}/logs", sg(P))),
                vec![scratch.clone(), t(C)],
                Some(PathBuf::from(t(P))),
            ),
            (
                "system",
                agy_tree().other(sg(P)),
                vec![t(C), scratch.clone()],
                None,
            ),
            (
                "transcript",
                agy_tree().other(t(P)),
                vec![scratch.clone(), t(C)],
                Some(PathBuf::from(t(P))),
            ),
            (
                "folder",
                agy_tree().other(format!("{BRAIN}/{P}")),
                vec![t(C)],
                None,
            ),
            (
                "subagents",
                agy_tree().other(format!("{}/subagents", sg(P))),
                vec![t(C), t(P), scratch.clone()],
                None,
            ),
            (
                "marker link",
                agy_tree().other(format!("{}/subagents/{C}.json", sg(P))),
                vec![t(C), t(P), scratch.clone()],
                None,
            ),
            (
                "marker folder",
                agy_tree().folder(format!("{}/subagents/{C}.json", sg(P))),
                vec![t(C), t(P), scratch],
                None,
            ),
        ];
        for (name, files, wanted, parent) in cases {
            let claims = claims_of(&files, BRAIN);
            let found: Vec<String> = claims
                .entries
                .iter()
                .map(|claim| claim.label().to_str().unwrap_or_default().to_owned())
                .collect();
            assert_eq!(found, wanted, "{name}");
            assert!(claims.refused.is_empty(), "{name}");
            assert_eq!(parent_of(&files, BRAIN, &t(C)), parent, "{name}");
        }
    }

    #[test]
    fn an_agy_transcript_is_claimed_as_its_one_plain_file() {
        let packed = format!("{}.zst", t(P));
        let files = Memory::new().file(&packed, "z").file(t(C), AGY_SUBAGENT);
        assert_eq!(claimed(&files, BRAIN), [t(C)]);
        let named = claims_of(&files, &packed);
        assert!(named.entries.is_empty() && named.refused.is_empty());
        let gone = claims_of(&files, &t(P));
        assert!(gone.entries.is_empty());
        assert_eq!(gone.refused.len(), 1);
        assert!(gone.refused[0].1.starts_with("cannot read: "));
    }

    fn chain(links: &[(&str, &[&str])]) -> Memory {
        let mut files = Memory::new();
        for (id, children) in links {
            files = files.file(t(id), AGY_SUBAGENT);
            for child in *children {
                files = files.file(format!("{}/subagents/{child}.json", sg(id)), MARKER);
            }
        }
        files
    }

    #[test]
    fn a_way_up_ends_at_the_conversation_no_marker_names() {
        let one = chain(&[(P, &[C]), (C, &[])]);
        assert_eq!(claimed(&one, BRAIN), [t(P), t(C)]);
        assert_eq!(parent_of(&one, BRAIN, &t(C)), Some(PathBuf::from(t(P))));
        assert_eq!(parent_of(&one, BRAIN, &t(P)), None);
        let two = chain(&[(P, &[C]), (C, &[G]), (G, &[])]);
        assert_eq!(claimed(&two, BRAIN), [t(P), t(C), t(G)]);
        assert_eq!(parent_of(&two, BRAIN, &t(C)), Some(PathBuf::from(t(P))));
        assert_eq!(parent_of(&two, BRAIN, &t(G)), Some(PathBuf::from(t(P))));
        let round = chain(&[(A, &[B]), (B, &[A])]);
        assert_eq!(claimed(&round, BRAIN), [t(A), t(B)]);
        assert_eq!(parent_of(&round, BRAIN, &t(A)), None);
        assert_eq!(parent_of(&round, BRAIN, &t(B)), None);
    }

    #[test]
    fn a_link_carries_the_parents_folder_as_the_listing_spelt_it() {
        let upper = P.to_uppercase();
        let files = Memory::new()
            .file(t(&upper), AGY)
            .file(
                format!("{}/subagents/{}.json", sg(&upper), C.to_uppercase()),
                MARKER,
            )
            .file(t(C), AGY_SUBAGENT);
        assert_eq!(
            parent_of(&files, BRAIN, &t(C)),
            Some(PathBuf::from(t(&upper)))
        );
        assert_eq!(claimed(&files, BRAIN)[0], t(&upper));
    }

    #[test]
    fn a_marker_that_names_no_claimed_conversation_links_nothing() {
        let files = agy_tree()
            .file(format!("{}/subagents/{G}.json", sg(P)), MARKER)
            .file(format!("{}/subagents/notes.txt", sg(P)), "x")
            .file(format!("{}/subagents/x.json", sg(P)), "x")
            .file(t(Q), AGY)
            .file(format!("{}/subagents/{C}.json", sg(Q)), MARKER);
        let claims = claims_of(&files, BRAIN);
        assert!(claims.refused.is_empty());
        assert_eq!(
            claimed(&files, BRAIN),
            [t(Q), t(P), format!("{BRAIN}/{P}/scratch/{F}.jsonl"), t(C)]
        );
        assert_eq!(parent_of(&files, BRAIN, &t(C)), Some(PathBuf::from(t(Q))));
        assert_eq!(parent_of(&files, BRAIN, &t(P)), None);
        assert_eq!(parent_of(&files, BRAIN, &t(Q)), None);
    }

    #[test]
    fn an_agy_subagent_of_a_subagent_carries_each_conversation_above_it() {
        let files = agy_tree()
            .file(t(G), AGY_SUBAGENT)
            .file(format!("{}/subagents/{G}.json", sg(C)), MARKER);
        let claims = claims_of(&files, BRAIN);
        let claim = claims
            .entries
            .iter()
            .find(|claim| claim.label() == Path::new(&t(G)))
            .expect("claimed");
        assert_eq!(claim.belongs_to(), Some(Path::new(&t(P))));
        assert!(claim.owner_files().contains(&PathBuf::from(t(C))));
    }

    struct Watching {
        inner: Memory,
        read: RefCell<Vec<PathBuf>>,
    }

    impl Files for Watching {
        fn canonical(&self, path: &Path) -> std::io::Result<PathBuf> {
            self.inner.canonical(path)
        }
        fn node(&self, path: &Path) -> std::io::Result<Node> {
            self.inner.node(path)
        }
        fn list(&self, folder: &Path) -> std::io::Result<Vec<std::ffi::OsString>> {
            self.inner.list(folder)
        }
        fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
            self.read.borrow_mut().push(path.to_path_buf());
            self.inner.read(path)
        }
        fn stamp(&self, path: &Path) -> std::io::Result<bilbo_store::entries::Stamp> {
            self.inner.stamp(path)
        }
    }

    #[test]
    fn no_marker_is_ever_read() {
        let marker = format!("{}/subagents/{C}.json", sg(P));
        for inner in [
            agy_tree().file(&marker, "{}"),
            agy_tree().unreadable(&marker, Node::File),
        ] {
            let files = Watching {
                inner,
                read: RefCell::new(Vec::new()),
            };
            assert_eq!(parent_of(&files, BRAIN, &t(C)), Some(PathBuf::from(t(P))));
            assert!(files.read.borrow().is_empty());
        }
    }

    #[test]
    fn a_child_named_alone_finds_its_parent_beside_it() {
        let files = agy_tree();
        let claims = claims_of(&files, &t(C));
        assert_eq!(claims.entries.len(), 1);
        let claim = &claims.entries[0];
        assert_eq!(claim.belongs_to(), Some(Path::new(&t(P))));
        let held = Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DE").expect("id");
        let asked = RefCell::new(Vec::new());
        let kept = |path: &Path| {
            asked.borrow_mut().push(path.to_path_buf());
            Some(held)
        };
        assert_eq!(
            Session::default().propose(claim, AGY_SUBAGENT, &kept),
            Proposal {
                id: None,
                id_label: Some(held)
            }
        );
        assert_eq!(*asked.borrow(), [PathBuf::from(t(P))]);
    }

    #[test]
    fn a_subagents_folder_that_cannot_be_listed_is_refused_and_the_walk_goes_on() {
        let subagents = format!("{}/subagents", sg(P));
        let files = agy_tree().unreadable(&subagents, Node::Folder);
        let claims = claims_of(&files, BRAIN);
        let found: Vec<&Path> = claims
            .entries
            .iter()
            .map(crate::kind::Claim::label)
            .collect();
        assert!(found.contains(&Path::new(&t(P))) && found.contains(&Path::new(&t(C))));
        assert_eq!(claims.refused.len(), 1);
        assert_eq!(claims.refused[0].0, PathBuf::from(&subagents));
        assert!(claims.refused[0].1.starts_with("cannot read: "));
    }

    struct Forbidding(Memory);

    impl Files for Forbidding {
        fn canonical(&self, path: &Path) -> std::io::Result<PathBuf> {
            self.0.canonical(path)
        }
        fn node(&self, path: &Path) -> std::io::Result<Node> {
            Self::refuse(path)?;
            self.0.node(path)
        }
        fn list(&self, folder: &Path) -> std::io::Result<Vec<std::ffi::OsString>> {
            Self::refuse(folder)?;
            self.0.list(folder)
        }
        fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
            self.0.read(path)
        }
        fn stamp(&self, path: &Path) -> std::io::Result<bilbo_store::entries::Stamp> {
            self.0.stamp(path)
        }
    }

    impl Forbidding {
        fn refuse(path: &Path) -> std::io::Result<()> {
            if path
                .file_name()
                .is_some_and(|name| name == ".system_generated")
            {
                return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
            }
            Ok(())
        }
    }

    #[test]
    fn a_uuid_folder_that_lists_no_system_generated_is_never_asked_for_it() {
        let p = "/h/.claude/projects";
        let files = Forbidding(projects());
        let claims = claims_of(&files, p);
        assert!(claims.refused.is_empty(), "{:?}", claims.refused);
        assert_eq!(
            claimed(&files, p),
            [
                format!("{p}/-h-src-garden/{MAIN}.jsonl"),
                format!("{p}/-h-src-tools/{OTHER}.jsonl"),
                format!("{p}/-h-src-garden/{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.jsonl"),
                format!("{p}/-h-src-garden/{MAIN}/subagents/workflows/wf_1/agent-b2.jsonl"),
            ]
        );
    }
}
