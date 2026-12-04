use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use bilbo_cli::console::env::{Env, Who};
use bilbo_cli::console::indexing::Indexing;
use bilbo_cli::console::message::Message;
use bilbo_cli::console::outcome::Failure;
use bilbo_cli::console::settings;
use bilbo_cli::console::view::View;
use bilbo_entries::reader::{Passage, Reader};
use bilbo_entries::tokens::Tokens;
use bilbo_search::analyze::Omit;
use bilbo_search::bm25::Bm25;
use bilbo_search::index::{Doc, Extent, Index, IndexError, Stats, millis};
use bilbo_search::lookup::Found;
use bilbo_search::position::Position;
use bilbo_search::rank::{Candidate, Query, Ranker};
use bilbo_search::tantivy::{Committed, Row, Tantivy};
use bilbo_search::tokenizer::Tokenizer;
use bilbo_search::typo::Rule;
use bilbo_store::entries::{Capture, Entries, Generation};
use bilbo_store::id::Id;
use bilbo_store::labels::{CaptureLabel, Labels, Tags};
use bilbo_store::layout::Layout;
use bilbo_store::segments::{Options, Store};

const SESSIONS: [(&str, &[u8]); 4] = [
    (
        "claude/p/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl",
        include_bytes!(
            "../../../libs/entries/rust/fixtures/session/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl"
        ),
    ),
    (
        "claude/p/5c3a9e1f-0b7d-4c2e-9a41-7f2d8e6b1c03/subagents/agent-ad63c2b3c9e7a4b3d.jsonl",
        include_bytes!("../../../libs/entries/rust/fixtures/session/agent-ad63c2b3c9e7a4b3d.jsonl"),
    ),
    (
        "claude/p/5c3a9e1f-0b7d-4c2e-9a41-7f2d8e6b1c03.jsonl",
        include_bytes!(
            "../../../libs/entries/rust/fixtures/session/5c3a9e1f-0b7d-4c2e-9a41-7f2d8e6b1c03.jsonl"
        ),
    ),
    (
        "codex/2026/11/07/rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl",
        include_bytes!(
            "../../../libs/entries/rust/fixtures/session/rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl"
        ),
    ),
];
const NOTES: [(&str, &[u8]); 2] = [
    (
        "sections.md",
        include_bytes!("../../../libs/entries/rust/fixtures/markdown/sections.md"),
    ),
    (
        "bare.md",
        include_bytes!("../../../libs/entries/rust/fixtures/markdown/no-frontmatter.md"),
    ),
];
const QUERIES: [&str; 5] = [
    "garden",
    "carrots and beans",
    "watering in the morning",
    "session",
    "heading",
];
const WAIT: Duration = Duration::from_secs(20);

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Loading the tokenizer costs a second in a test build: the tests that are not about the loader
/// share one for the whole binary.
static QWEN: LazyLock<bilbo_search::qwen::Qwen> =
    LazyLock::new(|| bilbo_search::qwen::Qwen::load().expect("the tokenizer"));

mod notes;

const WORKERS: &str = "2";

fn options() -> bilbo_search::tantivy::Options {
    let search = bilbo_search::keys::defaults();
    bilbo_search::tantivy::Options {
        memory: search.memory(),
        merge_deleted_share: search.merge_deleted_share(),
        list_limit: search.list_limit.value,
    }
}

fn rank(cache: &Path, text: &str, limit: usize) -> Vec<Candidate> {
    let keys = bilbo_search::recall::keys::defaults();
    let index = Committed::at(bilbo_search::tantivy::folder(cache), options().list_limit);
    Bm25 {
        index: &index,
        k1: keys.bm25_k1.value,
        b: keys.bm25_b.value,
        omit: Omit::default(),
        batch: keys.read_batch.value,
        typos: Rule::OFF,
        pair_weight: 0.0,
    }
    .rank(
        &Query {
            text: text.to_owned(),
            kinds: Vec::new(),
            apart: Vec::new(),
            entries: None,
        },
        limit,
    )
    .expect("a search")
    .candidates
}

fn disk(cache: &Path) -> Box<dyn Index> {
    bilbo_cli::index(cache, &bilbo_search::keys::defaults())
}

struct Shared;

impl Tokens for Shared {
    fn ends(&self, text: &str) -> Vec<usize> {
        QWEN.ends(text)
    }

    fn count(&self, text: &str) -> usize {
        QWEN.count(text)
    }

    fn prefix(&self, text: &str, budget: usize) -> usize {
        QWEN.prefix(text, budget)
    }
}

fn shared_tokenizer() -> Result<Tokenizer, Failure> {
    Ok(Tokenizer {
        tokens: Box::new(Shared),
        id: bilbo_search::qwen::ID,
    })
}

fn tune(mut indexing: Indexing<'_>) -> Indexing<'_> {
    indexing.tokenizer = &shared_tokenizer;
    indexing
}

#[expect(
    clippy::disallowed_methods,
    reason = "Bazel gives each test its scratch folder in TEST_TMPDIR"
)]
fn base() -> PathBuf {
    std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from)
}

struct Run {
    code: u8,
    stdout: String,
    person: String,
    stderr: Vec<String>,
}

struct Sandbox {
    dir: PathBuf,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Sandbox {
    fn new(test: &str) -> Sandbox {
        let dir = base().canonicalize().expect("a scratch base").join(format!(
            "{test}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        for folder in ["home", "config", "sessions", "notes"] {
            fs::create_dir_all(dir.join(folder)).expect("create scratch");
        }
        fs::write(dir.join("config/config.toml"), "").expect("an empty config file");
        Sandbox { dir }
    }

    fn filled(test: &str) -> Sandbox {
        let sandbox = Sandbox::new(test);
        for (name, bytes) in SESSIONS {
            sandbox.write(&format!("sessions/{name}"), bytes);
        }
        for (name, bytes) in NOTES {
            sandbox.write(&format!("notes/{name}"), bytes);
        }
        for folder in ["sessions", "notes"] {
            let run = sandbox.run(&["remember", &sandbox.path(folder)]);
            assert_eq!(run.code, 0, "{:?}", run.stderr);
        }
        sandbox
    }

    fn path(&self, name: &str) -> String {
        self.dir.join(name).to_str().expect("UTF-8").to_owned()
    }

    /// Written an hour ago, so `remember` trusts its size and time enough to record them.
    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.dir.join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("folders");
        fs::write(&path, bytes).expect("write");
        let file = fs::File::options().write(true).open(&path).expect("open");
        file.set_modified(SystemTime::now() - Duration::from_secs(3600))
            .expect("backdate");
    }

    fn vars(&self) -> HashMap<String, OsString> {
        let mut vars: HashMap<String, OsString> = [
            ("HOME", "home"),
            ("BILBO_HOME", "store"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_CACHE_HOME", "cache"),
            ("BILBO_CONFIG", "config/config.toml"),
        ]
        .into_iter()
        .map(|(name, folder)| (name.to_owned(), self.dir.join(folder).into_os_string()))
        .collect();
        vars.insert("BILBO_SEARCH_WORKERS".to_owned(), OsString::from(WORKERS));
        vars
    }

    fn cache(&self) -> PathBuf {
        self.dir.join("cache/bilbo")
    }

    fn index(&self) -> Tantivy {
        Tantivy::at(bilbo_search::tantivy::folder(&self.cache()), options())
    }

    fn rank(&self, text: &str, limit: usize) -> Vec<Candidate> {
        rank(&self.cache(), text, limit)
    }

    fn run(&self, args: &[&str]) -> Run {
        self.run_with(args, &[], None)
    }

    fn run_with(
        &self,
        args: &[&str],
        extra: &[(&str, &str)],
        notices: Option<Sender<String>>,
    ) -> Run {
        let mut vars = self.vars();
        vars.extend(
            extra
                .iter()
                .map(|(name, value)| ((*name).to_owned(), OsString::from(value))),
        );
        bilbo(vars, args, notices)
    }

    fn payload(&self) -> String {
        let meta =
            fs::read_to_string(bilbo_search::tantivy::folder(&self.cache()).join("meta.json"))
                .expect("meta.json");
        let meta: serde_json::Value = serde_json::from_str(&meta).expect("JSON");
        meta["payload"].as_str().expect("a payload").to_owned()
    }

    fn seq(&self) -> u64 {
        let payload = self.payload();
        payload
            .lines()
            .find_map(|line| line.strip_prefix("seq "))
            .expect("a seq line")
            .parse()
            .expect("a number")
    }

    fn matching(&self) -> (Vec<String>, Vec<Vec<String>>) {
        let index = self.index();
        let sorted = |rows: Vec<String>| {
            let mut rows = rows;
            rows.sort();
            rows
        };
        let hits = QUERIES
            .iter()
            .map(|query| {
                sorted(
                    self.rank(query, 50)
                        .into_iter()
                        .map(|candidate| format!("{:?}", candidate.found))
                        .collect(),
                )
            })
            .collect();
        let rows = index
            .documents()
            .expect("documents")
            .iter()
            .map(|row| format!("{row:?}"))
            .collect();
        (sorted(rows), hits)
    }

    fn remember_in_process(
        &self,
        target: &str,
        index: &dyn Fn(&Path) -> Box<dyn Index>,
        loads: &AtomicU64,
    ) -> Run {
        let load = || {
            loads.fetch_add(1, Ordering::Relaxed);
            bilbo_cli::tokenizer()
        };
        self.remember_with(target, index, &load, false, &Arc::default())
    }

    fn remember_with(
        &self,
        target: &str,
        index: &dyn Fn(&Path) -> Box<dyn Index>,
        load: &dyn Fn() -> Result<Tokenizer, Failure>,
        panicky: bool,
        said: &Arc<Mutex<Vec<String>>>,
    ) -> Run {
        self.remember_with_vars(target, &[], index, load, panicky, said)
    }

    fn remember_with_vars(
        &self,
        target: &str,
        extra: &[(&str, &str)],
        index: &dyn Fn(&Path) -> Box<dyn Index>,
        load: &dyn Fn() -> Result<Tokenizer, Failure>,
        panicky: bool,
        said: &Arc<Mutex<Vec<String>>>,
    ) -> Run {
        self.remember_rendered(&Remembering {
            target,
            extra,
            render: None,
            index,
            load,
            panicky,
            said,
        })
    }

    fn remember_rendered(&self, run: &Remembering<'_>) -> Run {
        let Remembering {
            target,
            extra,
            render,
            index,
            load,
            panicky,
            said,
        } = *run;
        let sink = Arc::clone(said);
        let mut vars = self.vars();
        vars.extend(
            extra
                .iter()
                .map(|(name, value)| ((*name).to_owned(), OsString::from(value))),
        );
        let mut env = Env {
            terminal: None,
            var: std::rc::Rc::new(move |name| vars.get(name).cloned()),
            stdin: Box::new(io::empty()),
            who: Who::Nobody,
            program: None,
            notice: Box::new(move |message| {
                sink.lock().expect("notices").extend(message.plain_lines());
            }),
        };
        let settings = settings::load(
            &*env.var,
            &|path| fs::read(path),
            &bilbo_cli::kind_keys(),
            &bilbo_cli::provider_keys(),
        )
        .expect("settings");
        let mut readers = bilbo_cli::readers(&settings).expect("the readers");
        if panicky {
            readers = readers
                .into_iter()
                .map(|reader| Box::new(Poisoned(reader)) as Box<dyn Reader>)
                .collect();
        }
        let rendering = match render {
            Some(render) => render.to_owned(),
            None => bilbo_cli::rendering(&settings).expect("the rendering"),
        };
        let mut indexing = bilbo_cli::indexing(
            &settings,
            &readers,
            &rendering,
            load,
            index,
            bilbo_cli::console::progress::Progress::quiet(),
        );
        let heard = Arc::clone(said);
        indexing.progress =
            bilbo_cli::console::progress::Progress::quiet_into(Box::new(move |message| {
                heard.lock().expect("notices").extend(message.plain_lines());
            }));
        let args = bilbo_cli::remember::Args {
            target: Some(PathBuf::from(target)),
            kind: None,
            tags: Vec::new(),
            follow: false,
            edit: false,
            origin: None,
            look: false,
            lines: None,
            title: None,
            columns: false,
        };
        let note = bilbo_cli::notes();
        let written = bilbo_cli::remember::note::Written {
            kind: note.kind,
            record: note.record,
            label: note.label,
        };
        let outcome = bilbo_cli::remember::run(
            &bilbo_cli::bilbo(),
            args,
            &mut env,
            &settings,
            &bilbo_cli::kinds(&settings).expect("the kinds"),
            &indexing,
            &bilbo_cli::remember::Handed {
                written: &written,
                labelled: &bilbo_cli::labelled,
                page: &bilbo_cli::pages(&settings),
            },
        )
        .expect("the remember");
        let mut stderr = said.lock().expect("notices").clone();
        stderr.extend(outcome.stderr_lines(&View::PLAIN));
        Run {
            code: outcome.exit_code(),
            stdout: outcome.stdout(&View::PLAIN),
            person: outcome.stdout(&View::HUMAN),
            stderr,
        }
    }

    fn reindex(&self) -> Run {
        let run = self.run(&["reindex"]);
        assert_eq!(run.code, 0, "{:?}", run.stderr);
        run
    }

    fn layout(&self) -> Layout {
        settings::load(
            &|name| self.vars().get(name).cloned(),
            &|path| fs::read(path),
            &bilbo_cli::kind_keys(),
            &bilbo_cli::provider_keys(),
        )
        .expect("settings")
        .layout()
    }

    fn store(&self) -> Store {
        Store::open_read_only(&self.layout(), Options::default(), &mut |_| {})
            .expect("open the store")
    }

    fn held(&self) -> (Vec<Row>, Vec<Vec<(u32, Found)>>) {
        let index = self.index();
        let hits = QUERIES
            .iter()
            .map(|query| {
                self.rank(query, 20)
                    .into_iter()
                    .map(|candidate| (candidate.score.to_bits(), candidate.found))
                    .collect()
            })
            .collect();
        (index.documents().expect("the documents"), hits)
    }
}

struct Poisoned(Box<dyn Reader>);

impl Reader for Poisoned {
    fn kind(&self) -> &'static str {
        self.0.kind()
    }

    fn passages(&self, records: &[&[u8]]) -> Vec<Passage> {
        assert!(
            !records
                .iter()
                .any(|record| record.windows(6).any(|window| window == b"POISON")),
            "a reader that fails on one record"
        );
        self.0.passages(records)
    }

    fn appends_only(&self) -> bool {
        self.0.appends_only()
    }

    fn stands_alone(&self) -> bool {
        self.0.stands_alone()
    }
}

fn bilbo(vars: HashMap<String, OsString>, args: &[&str], notices: Option<Sender<String>>) -> Run {
    let said = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&said);
    let mut env = Env {
        terminal: None,
        var: std::rc::Rc::new(move |name| vars.get(name).cloned()),
        stdin: Box::new(io::empty()),
        who: Who::Nobody,
        program: None,
        notice: Box::new(move |message| {
            let lines = message.plain_lines();
            if let Some(notices) = &notices {
                notices.send(lines.join("\n")).ok();
            }
            sink.lock().expect("notices").extend(lines);
        }),
    };
    let argv: Vec<OsString> = std::iter::once("bilbo")
        .chain(args.iter().copied())
        .map(OsString::from)
        .collect();
    let settings = settings::load(
        &*env.var,
        &|path| fs::read(path),
        &bilbo_cli::kind_keys(),
        &bilbo_cli::provider_keys(),
    )
    .map_err(Failure::from);
    let (code, stdout, person, lines) =
        match bilbo_cli::run_tuned(&bilbo_cli::bilbo(), &argv, &mut env, settings, &tune) {
            Ok(outcome) => (
                outcome.exit_code(),
                outcome.stdout(&View::PLAIN),
                outcome.stdout(&View::HUMAN),
                outcome.stderr_lines(&View::PLAIN),
            ),
            Err(failure) => (
                failure.exit_code(),
                String::new(),
                String::new(),
                failure.stderr_lines(&View::PLAIN),
            ),
        };
    let mut stderr = said.lock().expect("notices").clone();
    stderr.extend(lines);
    Run {
        code,
        stdout,
        person,
        stderr,
    }
}

/// `entries`, `chunks`, `unread`, `failed` and the index's bytes, from the two lines of the output.
fn numbers(stdout: &str) -> [u64; 5] {
    let found: Vec<u64> = stdout
        .split(|c: char| !c.is_ascii_digit())
        .filter(|digits| !digits.is_empty())
        .map(|digits| digits.parse().expect("a number"))
        .collect();
    assert_eq!(found.len(), 6, "{stdout:?}");
    assert!(
        stdout.starts_with("entries ")
            && stdout.contains("\nindex bytes ")
            && stdout.ends_with('\n'),
        "{stdout:?}"
    );
    [found[0], found[1], found[2], found[3], found[4]]
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .expect("list the folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .into_string()
                .expect("a name")
        })
        .collect();
    names.sort();
    names
}

#[test]
fn every_remembered_entry_is_indexed_and_the_output_counts_them() {
    let sandbox = Sandbox::filled("indexed");
    let run = sandbox.reindex();
    assert_eq!(run.stderr, Vec::<String>::new());
    let [entries, chunks, unread, failed, bytes] = numbers(&run.stdout);
    assert_eq!((entries, unread, failed), (6, 0, 0));
    let (rows, hits) = sandbox.held();
    assert_eq!(rows.len() as u64, chunks);
    assert!(chunks >= entries, "{chunks}");
    let on_disk: u64 = names(&bilbo_search::tantivy::folder(&sandbox.cache()))
        .iter()
        .map(|name| {
            fs::metadata(bilbo_search::tantivy::folder(&sandbox.cache()).join(name))
                .expect("a file")
                .len()
        })
        .sum();
    assert_eq!(bytes, on_disk);
    let kinds: Vec<&str> = rows.iter().map(|row| row.kind.as_str()).collect();
    assert!(
        kinds.contains(&"session") && kinds.contains(&"markdown"),
        "{kinds:?}"
    );
    let entries_held: std::collections::BTreeSet<[u8; 16]> =
        rows.iter().map(|row| row.entry).collect();
    assert_eq!(entries_held.len(), 6);
    assert!(hits.iter().all(|found| !found.is_empty()), "{hits:?}");
    for row in &rows {
        assert!(
            row.first >= 1 && row.count >= 1 && row.generation == 1,
            "{row:?}"
        );
        assert!(row.date > 1_600_000_000_000, "{row:?}");
    }
}

#[test]
fn a_deleted_cache_folder_comes_back_the_same_and_so_does_a_second_run() {
    let sandbox = Sandbox::filled("same");
    let first = sandbox.reindex();
    let held = sandbox.held();
    let again = sandbox.reindex();
    assert_eq!(numbers(&again.stdout)[..4], numbers(&first.stdout)[..4]);
    assert_eq!(sandbox.held(), held, "a second run over the same store");
    fs::remove_dir_all(sandbox.dir.join("cache")).expect("delete the cache folder");
    let rebuilt = sandbox.reindex();
    assert_eq!(numbers(&rebuilt.stdout)[..4], numbers(&first.stdout)[..4]);
    assert_eq!(sandbox.held(), held, "after the cache folder was deleted");
    assert_eq!(names(&sandbox.cache()), ["catalog.sqlite", "index"]);
    fs::remove_dir_all(bilbo_search::tantivy::folder(&sandbox.cache()))
        .expect("delete the index alone");
    sandbox.reindex();
    assert_eq!(sandbox.held(), held, "after the index alone was deleted");
}

#[test]
fn the_index_records_the_manifest_it_was_made_with_and_the_stores_cursor() {
    let sandbox = Sandbox::filled("manifest");
    let default = numbers(&sandbox.reindex().stdout);
    let lines: Vec<String> = sandbox.payload().lines().map(str::to_owned).collect();
    assert_eq!(
        lines[..6],
        [
            "bilbo index 3",
            "chunk_tokens 512",
            "chunk_overlap 64",
            "analyzer bm25s-en/3",
            "tokenizer qwen3-embedding-0.6b/97b0c614be4d/def76fb08697/raw",
            "render markdown/1/heading_width=100 session/3 note/1",
        ]
    );
    let store = sandbox.store();
    let (_, cursor) = store
        .changes(&bilbo_store::entries::Cursor::start())
        .expect("changes");
    let catalog: String = cursor
        .catalog()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(
        lines[6..],
        [
            format!("catalog {catalog}"),
            format!("seq {}", cursor.seq()),
            "failed -".to_owned(),
        ]
    );
    drop(store);

    let small = [
        ("BILBO_SEARCH_CHUNK_TOKENS", "256"),
        ("BILBO_SEARCH_CHUNK_OVERLAP", "16"),
    ];
    let run = sandbox.run_with(&["reindex"], &small, None);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert!(
        numbers(&run.stdout)[1] > default[1],
        "smaller chunks are more chunks"
    );
    assert!(
        sandbox
            .payload()
            .contains("\nchunk_tokens 256\nchunk_overlap 16\n")
    );

    let wide = sandbox.run_with(
        &["reindex"],
        &[("BILBO_MARKDOWN_HEADING_WIDTH", "40")],
        None,
    );
    assert_eq!(wide.code, 0, "{:?}", wide.stderr);
    assert!(
        sandbox
            .payload()
            .contains("\nrender markdown/1/heading_width=40 session/3 note/1\n")
    );
}

#[test]
fn only_the_newest_generation_of_an_entry_is_in_the_index() {
    let sandbox = Sandbox::new("generations");
    sandbox.write("notes/a.md", b"# One\n\nthe first text about zebras\n");
    sandbox.write("notes/b.md", b"# Other\n\nanother note\n");
    assert_eq!(sandbox.run(&["remember", &sandbox.path("notes")]).code, 0);
    sandbox.reindex();
    let before = sandbox.rank("zebras", 5);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].found.extent.generation, Generation(1));
    sandbox.write(
        "notes/a.md",
        b"# Rewritten\n\nnothing of the old text, only giraffes\n",
    );
    assert_eq!(sandbox.run(&["remember", &sandbox.path("notes")]).code, 0);
    sandbox.reindex();
    let index = sandbox.index();
    assert!(sandbox.rank("zebras", 5).is_empty());
    let after = sandbox.rank("giraffes", 5);
    assert_eq!(after.len(), 1);
    assert_eq!(
        (after[0].found.entry, after[0].found.extent.generation),
        (before[0].found.entry, Generation(2))
    );
    assert_eq!(index.documents().expect("documents").len(), 2);
}

#[test]
fn a_reindex_keeps_the_growth_stamps_so_the_next_remember_reads_no_unchanged_file() {
    let sandbox = Sandbox::filled("stamps");
    let stamps = |sandbox: &Sandbox| -> Vec<bool> {
        let store = sandbox.store();
        NOTES
            .iter()
            .map(|(name, _)| {
                let path = sandbox.dir.join("notes").join(name);
                let label = CaptureLabel::file(&path).expect("a capture label");
                store
                    .by_capture(&label)
                    .expect("a head")
                    .expect("an entry")
                    .stamp
                    .is_some()
            })
            .collect()
    };
    assert_eq!(stamps(&sandbox), [true, true], "remember records them");
    sandbox.reindex();
    assert_eq!(stamps(&sandbox), [true, true], "reindex keeps them");
    fs::remove_dir_all(sandbox.dir.join("cache")).expect("delete the cache folder");
    sandbox.reindex();
    assert_eq!(
        stamps(&sandbox),
        [false, false],
        "a deleted catalog had the only copy"
    );
    let run = sandbox.run(&["remember", &sandbox.path("notes")]);
    assert_eq!(
        run.stdout.lines().next(),
        Some("new 0, appended 0, new generation 0, unchanged 2, refused 0")
    );
    assert_eq!(
        stamps(&sandbox),
        [true, true],
        "the next remember records them again"
    );
}

#[test]
fn a_cache_folder_whose_index_folder_is_not_bilbos_is_refused_and_left_as_it_is() {
    let sandbox = Sandbox::filled("foreign");
    let folder = bilbo_search::tantivy::folder(&sandbox.cache());
    fs::remove_dir_all(&folder).expect("delete the index remember made");
    fs::create_dir_all(folder.join("models")).expect("a folder of someone else's");
    fs::write(folder.join("4887fa5108fbc055.vectors"), b"not bilbo's").expect("a file");
    let run = sandbox.run(&["reindex"]);
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: {} holds files that are not bilbo's index; bilbo will not touch it",
            folder.display()
        )]
    );
    assert_eq!(names(&folder), ["4887fa5108fbc055.vectors", "models"]);
    assert_eq!(
        fs::read(folder.join("4887fa5108fbc055.vectors")).expect("the file"),
        b"not bilbo's"
    );
}

#[test]
fn an_empty_store_reindexes_to_an_empty_index() {
    let sandbox = Sandbox::new("empty");
    let run = sandbox.reindex();
    assert_eq!(numbers(&run.stdout), [0, 0, 0, 0, numbers(&run.stdout)[4]]);
    assert_eq!(sandbox.index().documents().expect("documents"), []);
}

#[test]
fn a_reindex_waits_for_a_writer_of_the_store_and_says_so() {
    let sandbox = Sandbox::filled("waits");
    fs::remove_dir_all(bilbo_search::tantivy::folder(&sandbox.cache())).expect("delete the index");
    let state = sandbox.dir.join("state/bilbo");
    let lock = fs::File::open(state.join("store.lock")).expect("the lock file");
    lock.lock().expect("hold the store");
    let writer = fs::File::open(state.join("store.writer")).expect("the writer's lock file");
    writer.lock().expect("as a writer does");
    let (sender, receiver) = mpsc::channel();
    let vars = sandbox.vars();
    let runner = thread::spawn(move || bilbo(vars, &["reindex"], Some(sender)));
    assert_eq!(
        receiver.recv_timeout(WAIT).expect("a waiting notice"),
        "bilbo: waiting for another bilbo to finish writing the store"
    );
    assert!(
        !bilbo_search::tantivy::folder(&sandbox.cache()).exists(),
        "nothing is made while it waits"
    );
    writer.unlock().expect("release");
    lock.unlock().expect("release");
    let finished = runner.join().expect("the run finishes");
    assert_eq!(finished.code, 0, "{:?}", finished.stderr);
    assert_eq!(numbers(&finished.stdout)[0], 6);
}

const NOTHING_KEPT_YET: &str = "\x1b[2m○\x1b[22m  nothing to index: nothing is kept yet\n";
const NOTHING_TO_INDEX: &str = "\x1b[2m○\x1b[22m  nothing to index\n";

fn first_line(text: &str) -> String {
    format!("{}\n", text.lines().next().unwrap_or_default())
}

#[test]
fn a_store_nothing_was_written_into_says_nothing_is_kept_yet_every_time_and_a_pipe_hears_none_of_it()
 {
    let sandbox = Sandbox::new("empty_says_kept_yet");
    for _ in 0..2 {
        let run = sandbox.run(&["reindex"]);
        assert_eq!(run.code, 0, "{:?}", run.stderr);
        assert_eq!(first_line(&run.person), NOTHING_KEPT_YET);
        assert_eq!(numbers(&run.stdout)[..4], [0, 0, 0, 0]);
        assert_eq!(run.stderr, Vec::<String>::new());
    }
    let refreshed = sandbox.run(&["refresh"]);
    assert_eq!(refreshed.code, 0, "{:?}", refreshed.stderr);
    let after = sandbox.run(&["reindex"]);
    assert_eq!(
        first_line(&after.person),
        NOTHING_KEPT_YET,
        "a refresh that kept nothing hides nothing"
    );
}

#[test]
fn a_close_that_kept_an_entry_for_another_bilbo_says_no_ending() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new("empty_then_kept_at_close");
    fs::write(
        sandbox.dir.join("config/config.toml"),
        format!(
            "[[follow]]\npath = {:?}\nkind = \"markdown\"\n",
            sandbox.path("notes")
        ),
    )
    .expect("a config that follows the notes");
    sandbox.write("notes/new.md", b"# Fresh\n\na note about giraffes\n");
    let state = sandbox.dir.join("state/bilbo");
    fs::create_dir_all(&state).expect("the state folder");
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).expect("a mode");
    fs::write(state.join("store.again"), b"1").expect("ask for one more run");
    let run = sandbox.run(&["reindex"]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert!(
        run.stderr
            .iter()
            .any(|line| line.starts_with("bilbo: ran the follows again for another bilbo: new 1, ")),
        "{:?}",
        run.stderr
    );
    assert_eq!(first_line(&run.person), NOTHING_TO_INDEX);
}

#[test]
fn a_store_that_holds_an_entry_the_index_leaves_out_does_not_say_nothing_is_kept_yet() {
    let sandbox = Sandbox::new("left_out_is_kept");
    capture_of_kind(
        &sandbox.layout(),
        "summary:01M6ZGE4KTBYYH07AS2KVMSCAF",
        "summary",
        b"{\"summary\":{}}\n",
    );
    let run = sandbox.run(&["reindex"]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(first_line(&run.person), NOTHING_TO_INDEX);
}

#[test]
fn a_write_that_came_while_reindex_waited_withholds_the_ending() {
    let sandbox = Sandbox::new("waits_sees_the_entry");
    let layout = sandbox.layout();
    let label =
        CaptureLabel::new("summary:01M6ZGE4KTBYYH07AS2KVMSCAF".to_owned()).expect("a label");
    let mut writer = Store::open(
        &layout,
        bilbo_store::segments::Options::default(),
        &mut |_| {},
    )
    .expect("the writer");
    let (sender, receiver) = mpsc::channel();
    let vars = sandbox.vars();
    let runner = thread::spawn(move || bilbo(vars, &["reindex"], Some(sender)));
    assert_eq!(
        receiver.recv_timeout(WAIT).expect("a waiting notice"),
        "bilbo: waiting for another bilbo to finish writing the store"
    );
    writer
        .capture(&Capture {
            label: &label,
            kind: "summary",
            id: None,
            id_label: None,
            stamp: None,
            bytes: b"{\"summary\":{}}\n",
            ends: &[15],
            tags: &Tags::default(),
        })
        .expect("capture");
    writer.close().expect("close");
    let finished = runner.join().expect("the run finishes");
    assert_eq!(finished.code, 0, "{:?}", finished.stderr);
    assert_eq!(first_line(&finished.person), NOTHING_TO_INDEX);
}

struct Watched {
    inner: Box<dyn Index>,
    state: PathBuf,
    vars: HashMap<String, OsString>,
    bare: Arc<Mutex<Vec<(&'static str, Run)>>>,
}

impl Watched {
    fn meet(&self, point: &'static str) {
        for name in ["store.lock", "store.writer"] {
            let file = fs::File::open(self.state.join(name)).expect("a lock file");
            assert!(
                matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock)),
                "{name} is held at {point}"
            );
        }
        let run = bilbo(self.vars.clone(), &["refresh"], None);
        self.bare.lock().expect("runs").push((point, run));
    }
}

impl Index for Watched {
    fn position(&mut self) -> Result<Option<Position>, IndexError> {
        self.inner.position()
    }

    fn clear(&mut self) -> Result<(), IndexError> {
        self.meet("clear");
        self.inner.clear()
    }

    fn add(&mut self, doc: &Doc<'_>) -> Result<(), IndexError> {
        self.inner.add(doc)
    }

    fn commit(&mut self, position: &Position) -> Result<Stats, IndexError> {
        self.meet("commit");
        self.inner.commit(position)
    }

    fn extents(&mut self, entry: Id) -> Result<Vec<Extent>, IndexError> {
        self.inner.extents(entry)
    }

    fn delete(&mut self, entry: Id, from: u64) -> Result<(), IndexError> {
        self.inner.delete(entry, from)
    }

    fn rollback(&mut self) {
        self.inner.rollback();
    }
}

#[test]
fn a_filtered_notice_stays_filtered_in_a_pipe() {
    let sandbox = Sandbox::filled("filtered");
    let run = sandbox.run(&["reindex"]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    for line in &run.stderr {
        assert!(!line.contains("rebuilt the catalog"), "{line}");
    }
}

#[test]
fn a_reindex_holds_the_store_from_the_catalog_to_the_commit_and_a_refresh_leaves_at_once() {
    let sandbox = Sandbox::filled("holds");
    fs::write(
        sandbox.dir.join("config/config.toml"),
        format!(
            "[[follow]]\npath = {:?}\nkind = \"markdown\"\n",
            sandbox.path("notes")
        ),
    )
    .expect("a config that follows the notes");
    let bare = Arc::new(Mutex::new(Vec::new()));
    let watched = {
        let (state, vars, bare) = (
            sandbox.dir.join("state/bilbo"),
            sandbox.vars(),
            bare.clone(),
        );
        move |cache: &Path| -> Box<dyn Index> {
            Box::new(Watched {
                inner: disk(cache),
                state: state.clone(),
                vars: vars.clone(),
                bare: Arc::clone(&bare),
            })
        }
    };
    let mut env = Env {
        terminal: None,
        var: std::rc::Rc::new({
            let vars = sandbox.vars();
            move |name| vars.get(name).cloned()
        }),
        stdin: Box::new(io::empty()),
        who: Who::Nobody,
        program: None,
        notice: Box::new(|_| {}),
    };
    let settings = settings::load(
        &*env.var,
        &|path| fs::read(path),
        &bilbo_cli::kind_keys(),
        &bilbo_cli::provider_keys(),
    )
    .expect("settings");
    let readers = bilbo_cli::readers(&settings).expect("the readers");
    let rendering = bilbo_cli::rendering(&settings).expect("the rendering");
    let kinds = bilbo_cli::kinds(&settings).expect("the kinds");
    let indexing = bilbo_cli::indexing(
        &settings,
        &readers,
        &rendering,
        &bilbo_cli::tokenizer,
        &watched,
        bilbo_cli::console::progress::Progress::quiet(),
    );
    let outcome = bilbo_cli::reindex::run(
        &bilbo_cli::reindex::Args {},
        &mut env,
        &settings,
        &indexing,
        &|store, index| {
            bilbo_cli::remember::follows::close(
                store,
                index,
                &settings.follow.value,
                &kinds,
                &indexing,
                bilbo_cli::remember::follows::Progress::default(),
            )
        },
    )
    .expect("the reindex");
    assert_eq!(outcome.exit_code(), 0);
    let counts = numbers(&outcome.stdout(&View::PLAIN));
    assert_eq!((counts[0], counts[2], counts[3]), (6, 0, 0));
    let bare = bare.lock().expect("runs");
    let points: Vec<&str> = bare.iter().map(|(point, _)| *point).collect();
    assert_eq!(points, ["clear", "commit"]);
    for (point, run) in bare.iter() {
        assert_eq!(run.code, 0, "{point}: {:?}", run.stderr);
        assert_eq!(run.stdout, "", "{point}");
        assert_eq!(
            run.stderr,
            ["bilbo: another bilbo is writing the store; requested another pass over the follows"],
            "{point}"
        );
    }
    let said = outcome.stderr_lines(&View::PLAIN);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("bilbo: ran the follows again for another bilbo: new 0, "),
        "{said:?}"
    );
    let flag = sandbox.dir.join("state/bilbo/store.again");
    assert_eq!(fs::metadata(&flag).expect("the flag").len(), 0);
}

#[test]
fn a_reindex_serves_the_again_flag_and_indexes_what_that_pass_kept() {
    let sandbox = Sandbox::filled("again");
    fs::write(
        sandbox.dir.join("config/config.toml"),
        format!(
            "[[follow]]\npath = {:?}\nkind = \"markdown\"\n",
            sandbox.path("notes")
        ),
    )
    .expect("a config that follows the notes");
    sandbox.write("notes/new.md", b"# Fresh\n\na note about giraffes\n");
    let flag = sandbox.dir.join("state/bilbo/store.again");
    fs::write(&flag, b"1")
        .expect("ask for one more run, as a refresh that found the store held does");
    let run = sandbox.reindex();
    assert_eq!(
        numbers(&run.stdout)[0],
        6,
        "the rebuild counts what it found"
    );
    assert_eq!(run.stderr.len(), 1, "{:?}", run.stderr);
    assert!(
        run.stderr[0].starts_with("bilbo: ran the follows again for another bilbo: new 1, "),
        "{:?}",
        run.stderr
    );
    assert_eq!(fs::metadata(&flag).expect("the flag").len(), 0);
    let hits = sandbox.rank("giraffes", 5);
    assert_eq!(hits.len(), 1, "the pass's entry is in the index");
}

#[test]
fn a_remember_indexes_what_it_kept() {
    let sandbox = Sandbox::new("kept");
    sandbox.write("notes/a.md", b"# One\n\nthe first text about zebras\n");
    let run = sandbox.run(&["remember", &sandbox.path("notes")]);
    assert_eq!((run.code, run.stderr), (0, Vec::<String>::new()));
    assert_eq!(sandbox.rank("zebras", 5).len(), 1);
    let first = sandbox.seq();
    sandbox.write("notes/b.md", b"# Two\n\nthe second text about giraffes\n");
    let run = sandbox.run(&["remember", &sandbox.path("notes")]);
    assert_eq!((run.code, run.stderr), (0, Vec::<String>::new()));
    let second = sandbox.seq();
    assert!(second > first, "{first} then {second}");
    assert_eq!(sandbox.rank("zebras", 5).len(), 1);
    assert_eq!(sandbox.rank("giraffes", 5).len(), 1);
    assert!(
        sandbox.payload().ends_with("\nfailed -\n"),
        "{}",
        sandbox.payload()
    );
    let run = sandbox.run(&["remember", &sandbox.path("notes")]);
    assert_eq!((run.code, run.stderr), (0, Vec::<String>::new()));
    assert_eq!(sandbox.seq(), second, "nothing new, nothing indexed");
}

/// A date is left out when it is the capture's own time: two stores are captured at different times.
type Named = Vec<(String, [u64; 5], Option<i64>, String, Vec<(String, u32)>)>;

fn named_terms(sandbox: &Sandbox, files: &[&str]) -> Named {
    let store = sandbox.store();
    let ids: Vec<([u8; 16], &str, i64)> = files
        .iter()
        .map(|name| {
            let label = CaptureLabel::file(&sandbox.dir.join(name)).expect("a capture label");
            let head = store.by_capture(&label).expect("a head").expect("an entry");
            let meta = store
                .meta(head.id)
                .expect("a meta")
                .expect("an entry's meta");
            (head.id.to_bytes(), *name, millis(meta.captured))
        })
        .collect();
    let mut found: Named = sandbox
        .index()
        .terms()
        .expect("the terms")
        .into_iter()
        .map(|(row, words)| {
            let (_, name, captured) = ids
                .iter()
                .find(|(id, _, _)| *id == row.entry)
                .expect("a document of a known entry");
            (
                (*name).to_owned(),
                [row.generation, row.first, row.count, row.part, row.parts],
                (row.date != *captured).then_some(row.date),
                row.kind,
                words,
            )
        })
        .collect();
    found.sort();
    found
}

#[test]
fn a_session_remembered_turn_by_turn_holds_the_documents_of_a_reindex() {
    for (at, (name, bytes)) in SESSIONS.into_iter().enumerate() {
        let (other, other_bytes) = SESSIONS[(at + 1) % SESSIONS.len()];
        let path = format!("sessions/{name}");
        let other_path = format!("sessions/{other}");
        let grown = Sandbox::new("turns");
        grown.write(&other_path, other_bytes);
        let run = grown.run(&["remember", &grown.path(&other_path)]);
        assert_eq!(run.code, 0, "{other}: {:?}", run.stderr);
        let ends: Vec<usize> = bytes
            .iter()
            .enumerate()
            .filter(|(_, byte)| **byte == b'\n')
            .map(|(at, _)| at + 1)
            .collect();
        for end in ends {
            grown.write(&path, &bytes[..end]);
            let run = grown.run(&["remember", &grown.path(&path)]);
            assert_eq!(run.code, 0, "{name} cut at {end}: {:?}", run.stderr);

            let rebuilt = Sandbox::new("turns_reference");
            rebuilt.write(&other_path, other_bytes);
            rebuilt.write(&path, &bytes[..end]);
            for file in [&other_path, &path] {
                let run = rebuilt.run(&["remember", &rebuilt.path(file)]);
                assert_eq!(run.code, 0, "{file} cut at {end}: {:?}", run.stderr);
            }
            rebuilt.reindex();
            let files = [path.as_str(), other_path.as_str()];
            assert_eq!(
                named_terms(&grown, &files),
                named_terms(&rebuilt, &files),
                "{name} cut at {end}"
            );
        }
    }
}

fn open_fence_note(sections: usize) -> String {
    let mut note = String::from("---\n");
    for section in 0..sections.max(1) {
        if sections > 0 {
            note.push_str(&format!("# Section {section}\n\n"));
        }
        for line in 0..40 {
            note.push_str(&format!(
                "line {line} about the garden and its beans, carrots, peas, leeks and a very long list of other plants\n"
            ));
        }
    }
    note
}

#[test]
fn a_note_whose_frontmatter_closes_later_is_indexed_as_a_reindex_indexes_it() {
    let small = [("BILBO_SEARCH_CHUNK_TOKENS", "256")];
    for sections in [0, 3] {
        let sandbox = Sandbox::new("fence");
        let remember = |sandbox: &Sandbox| {
            let run = sandbox.run_with(&["remember", &sandbox.path("notes")], &small, None);
            assert_eq!(run.code, 0, "{:?}", run.stderr);
            run
        };
        let before = open_fence_note(sections);
        sandbox.write("notes/a.md", before.as_bytes());
        let first = remember(&sandbox);
        assert_eq!(
            first.stdout.lines().next(),
            Some("new 1, appended 0, new generation 0, unchanged 0, refused 0")
        );
        assert!(
            sandbox.index().documents().expect("documents").len() > 1,
            "more than one chunk"
        );
        let after = format!("{before}---\n\n# After the fence\n\nand a note about kiwis\n");
        sandbox.write("notes/a.md", after.as_bytes());
        let second = remember(&sandbox);
        assert_eq!(
            second.stdout.lines().next(),
            Some("new 0, appended 1, new generation 0, unchanged 0, refused 0"),
            "{sections} sections: the second capture is an append to the same generation"
        );
        let grown = sandbox.index().terms().expect("the terms");
        let run = sandbox.run_with(&["reindex"], &small, None);
        assert_eq!(run.code, 0, "{:?}", run.stderr);
        assert_eq!(
            sandbox.index().terms().expect("the terms"),
            grown,
            "{sections} sections"
        );
    }
}

#[test]
fn a_note_whose_last_paragraph_becomes_a_heading_is_indexed_as_a_reindex_indexes_it() {
    let small = [("BILBO_SEARCH_CHUNK_TOKENS", "256")];
    let sandbox = Sandbox::new("setext");
    let remember = |sandbox: &Sandbox| {
        let run = sandbox.run_with(&["remember", &sandbox.path("notes")], &small, None);
        assert_eq!(run.code, 0, "{:?}", run.stderr);
        run
    };
    let before = format!(
        "# Before\nshort text\n\n# Current\n\n{}",
        "garden beans carrots peas\n".repeat(400)
    );
    sandbox.write("notes/a.md", before.as_bytes());
    let first = remember(&sandbox);
    assert_eq!(
        first.stdout.lines().next(),
        Some("new 1, appended 0, new generation 0, unchanged 0, refused 0")
    );
    sandbox.write("notes/a.md", format!("{before}===\n").as_bytes());
    let second = remember(&sandbox);
    assert_eq!(
        second.stdout.lines().next(),
        Some("new 0, appended 1, new generation 0, unchanged 0, refused 0"),
        "the second capture is an append to the same generation"
    );
    let grown = sandbox.index().terms().expect("the terms");
    let grown_rows = sandbox.index().documents().expect("the documents");
    let run = sandbox.run_with(&["reindex"], &small, None);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        sandbox.index().documents().expect("the documents"),
        grown_rows
    );
    assert_eq!(sandbox.index().terms().expect("the terms"), grown);
}

#[test]
fn a_note_that_changes_is_indexed_again_whole() {
    let sandbox = Sandbox::new("changes");
    sandbox.write("notes/a.md", b"# One\n\nthe first text about zebras\n");
    sandbox.write("notes/b.md", b"# Other\n\nanother note\n");
    assert_eq!(sandbox.run(&["remember", &sandbox.path("notes")]).code, 0);
    sandbox.write(
        "notes/a.md",
        b"# One\n\nthe first text about zebras\n\n## More\n\nand some text about the garden\n",
    );
    assert_eq!(sandbox.run(&["remember", &sandbox.path("notes")]).code, 0);
    let grown = sandbox.matching();
    sandbox.reindex();
    assert_eq!(sandbox.matching(), grown, "a note that grew");
    sandbox.write(
        "notes/a.md",
        b"# Rewritten\n\nnothing of the old text, only giraffes\n",
    );
    assert_eq!(sandbox.run(&["remember", &sandbox.path("notes")]).code, 0);
    assert!(sandbox.rank("zebras", 5).is_empty());
    assert_eq!(sandbox.rank("giraffes", 5).len(), 1);
    let grown = sandbox.matching();
    sandbox.reindex();
    assert_eq!(sandbox.matching(), grown, "a note rewritten");
}

#[test]
fn a_remember_with_nothing_new_never_loads_the_tokenizer() {
    let sandbox = Sandbox::new("no_tokenizer");
    sandbox.write("notes/a.md", b"# One\n\nsome text\n");
    let notes = sandbox.path("notes");
    let loads = AtomicU64::new(0);
    let run = sandbox.remember_in_process(&notes, &disk, &loads);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(loads.load(Ordering::Relaxed), 1, "the first run has work");
    let run = sandbox.remember_in_process(&notes, &disk, &loads);
    assert_eq!((run.code, run.stderr), (0, Vec::<String>::new()));
    assert_eq!(loads.load(Ordering::Relaxed), 1, "the second has none");
}

#[test]
fn a_changed_setting_rebuilds_on_the_next_remember_and_says_so() {
    let sandbox = Sandbox::filled("setting");
    let small = [("BILBO_SEARCH_CHUNK_TOKENS", "256")];
    let run = sandbox.run_with(&["remember", &sandbox.path("notes")], &small, None);
    assert_eq!(
        (run.code, run.stderr),
        (
            0,
            vec![
                "bilbo: rebuilding the search index: its settings or this bilbo's rules changed"
                    .to_owned()
            ]
        )
    );
    assert!(sandbox.payload().contains("\nchunk_tokens 256\n"));
}

#[test]
fn an_index_folder_that_is_not_bilbos_fails_the_run_after_the_capture_is_kept() {
    let sandbox = Sandbox::new("foreign_remember");
    let folder = bilbo_search::tantivy::folder(&sandbox.cache());
    fs::create_dir_all(folder.join("models")).expect("a folder of someone else's");
    sandbox.write("notes/a.md", b"# One\n\nsome text\n");
    let run = sandbox.run(&["remember", &sandbox.path("notes")]);
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stdout.lines().next(),
        Some("new 1, appended 0, new generation 0, unchanged 0, refused 0")
    );
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: the search index was not updated: {} holds files that are not bilbo's index; bilbo will not touch it",
            folder.display()
        )]
    );
    assert_eq!(names(&folder), ["models"]);
    let label = CaptureLabel::file(&sandbox.dir.join("notes/a.md")).expect("a capture label");
    assert!(
        sandbox
            .store()
            .by_capture(&label)
            .expect("a head")
            .is_some()
    );
}

struct Flagger {
    inner: Box<dyn Index>,
    flag: PathBuf,
    ghost: Id,
    commits: usize,
    retried: Arc<AtomicU64>,
}

impl Index for Flagger {
    fn position(&mut self) -> Result<Option<Position>, IndexError> {
        let mut found = self.inner.position()?;
        if let Some(found) = found.as_mut()
            && !found.failed.iter().any(|(id, _)| *id == self.ghost)
        {
            found.failed.push((self.ghost, 1));
        }
        Ok(found)
    }

    fn clear(&mut self) -> Result<(), IndexError> {
        self.inner.clear()
    }

    fn add(&mut self, doc: &Doc<'_>) -> Result<(), IndexError> {
        self.inner.add(doc)
    }

    fn commit(&mut self, position: &Position) -> Result<Stats, IndexError> {
        self.commits += 1;
        let stats = self.inner.commit(position)?;
        if self.commits == 2 {
            fs::write(&self.flag, b"1").expect("ask for one more run");
        }
        Ok(stats)
    }

    fn extents(&mut self, entry: Id) -> Result<Vec<Extent>, IndexError> {
        self.inner.extents(entry)
    }

    fn delete(&mut self, entry: Id, from: u64) -> Result<(), IndexError> {
        if entry == self.ghost {
            self.retried.fetch_add(1, Ordering::Relaxed);
        }
        self.inner.delete(entry, from)
    }

    fn rollback(&mut self) {
        self.inner.rollback();
    }
}

#[test]
fn the_close_loop_indexes_what_each_pass_kept_and_retries_nothing() {
    let sandbox = Sandbox::filled("close_loop");
    fs::write(
        sandbox.dir.join("config/config.toml"),
        format!(
            "[[follow]]\npath = {:?}\nkind = \"markdown\"\n",
            sandbox.path("notes")
        ),
    )
    .expect("a config that follows the notes");
    sandbox.write("notes/new.md", b"# Fresh\n\na note about giraffes\n");
    let flag = sandbox.dir.join("state/bilbo/store.again");
    fs::write(&flag, b"1").expect("the first request");
    let retried = Arc::new(AtomicU64::new(0));
    let flagger = {
        let (flag, retried) = (flag.clone(), Arc::clone(&retried));
        move |cache: &Path| -> Box<dyn Index> {
            Box::new(Flagger {
                inner: disk(cache),
                flag: flag.clone(),
                ghost: Id::from_bytes([9; 16]),
                commits: 0,
                retried: Arc::clone(&retried),
            })
        }
    };
    let run = sandbox.remember_in_process(&sandbox.path("sessions"), &flagger, &AtomicU64::new(0));
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(run.stderr.len(), 2, "{:?}", run.stderr);
    assert!(
        run.stderr[0].starts_with("bilbo: ran the follows again for another bilbo: new 1, "),
        "{:?}",
        run.stderr
    );
    assert!(
        run.stderr[1].starts_with("bilbo: ran the follows again for another bilbo: new 0, "),
        "{:?}",
        run.stderr
    );
    assert_eq!(fs::metadata(&flag).expect("the flag").len(), 0);
    assert_eq!(
        retried.load(Ordering::Relaxed),
        1,
        "the first update tried the listed entry and no later pass did"
    );
    assert_eq!(sandbox.rank("giraffes", 5).len(), 1);
}

const BUILDING_SEVEN: &str = "bilbo: building the search index: 7 entries";

#[test]
fn a_first_remember_builds_the_index_and_says_nothing_of_it() {
    let sandbox = Sandbox::new("first");
    sandbox.write("notes/a.md", b"# One\n\nthe first text about zebras\n");
    let run = sandbox.run(&["remember", &sandbox.path("notes")]);
    assert_eq!((run.code, run.stderr), (0, Vec::<String>::new()));
    assert_eq!(sandbox.index().documents().expect("documents").len(), 1);
}

#[test]
fn a_remember_that_finds_a_filled_store_with_no_index_says_how_many_entries_it_builds() {
    let sandbox = Sandbox::filled("no_index");
    fs::remove_dir_all(bilbo_search::tantivy::folder(&sandbox.cache()))
        .expect("move the index away");
    sandbox.write("notes/new.md", b"# Fresh\n\na note about giraffes\n");
    let run = sandbox.run(&["remember", &sandbox.path("notes")]);
    assert_eq!((run.code, run.stderr), (0, vec![BUILDING_SEVEN.to_owned()]));
    assert_eq!(sandbox.rank("giraffes", 5).len(), 1);
}

#[test]
fn the_line_that_an_index_is_being_built_is_written_before_the_tokenizer_is_loaded() {
    let sandbox = Sandbox::filled("line_first");
    fs::remove_dir_all(bilbo_search::tantivy::folder(&sandbox.cache()))
        .expect("move the index away");
    sandbox.write("notes/new.md", b"# Fresh\n\na note about giraffes\n");
    let said = Arc::new(Mutex::new(Vec::new()));
    let seen = Mutex::new(None);
    let load = || {
        let mut seen = seen.lock().expect("seen");
        if seen.is_none() {
            *seen = Some(said.lock().expect("notices").clone());
        }
        bilbo_cli::tokenizer()
    };
    let run = sandbox.remember_with(&sandbox.path("notes"), &disk, &load, false, &said);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        seen.into_inner().expect("seen"),
        Some(vec![BUILDING_SEVEN.to_owned()]),
        "what the notice callback had been handed when the tokenizer was loaded"
    );
}

fn flag_at_two_captures(flag: PathBuf) -> bilbo_store::segments::Hook {
    let mut captures = 0;
    Box::new(move |step| {
        if step == bilbo_store::segments::Step::Appended && captures < 2 {
            captures += 1;
            fs::write(&flag, b"1")?;
        }
        Ok(())
    })
}

struct Refusing {
    inner: Box<dyn Index>,
    clears: Arc<AtomicU64>,
}

impl Index for Refusing {
    fn position(&mut self) -> Result<Option<Position>, IndexError> {
        self.inner.position()
    }

    fn clear(&mut self) -> Result<(), IndexError> {
        self.clears.fetch_add(1, Ordering::Relaxed);
        self.inner.clear()
    }

    fn add(&mut self, doc: &Doc<'_>) -> Result<(), IndexError> {
        self.inner.add(doc)
    }

    fn commit(&mut self, _: &Position) -> Result<Stats, IndexError> {
        self.inner.rollback();
        Err(IndexError::Failed {
            action: "commit",
            path: PathBuf::from("/refused"),
            error: "refused".to_owned(),
        })
    }

    fn extents(&mut self, entry: Id) -> Result<Vec<Extent>, IndexError> {
        self.inner.extents(entry)
    }

    fn delete(&mut self, entry: Id, from: u64) -> Result<(), IndexError> {
        self.inner.delete(entry, from)
    }

    fn rollback(&mut self) {
        self.inner.rollback();
    }
}

struct Remembering<'a> {
    target: &'a str,
    extra: &'a [(&'a str, &'a str)],
    render: Option<&'a str>,
    index: &'a dyn Fn(&Path) -> Box<dyn Index>,
    load: &'a dyn Fn() -> Result<Tokenizer, Failure>,
    panicky: bool,
    said: &'a Arc<Mutex<Vec<String>>>,
}

struct Failing {
    inner: Box<dyn Index>,
    adds: Arc<AtomicU64>,
    fail_add: Option<u64>,
}

impl Index for Failing {
    fn position(&mut self) -> Result<Option<Position>, IndexError> {
        self.inner.position()
    }

    fn clear(&mut self) -> Result<(), IndexError> {
        self.inner.clear()
    }

    fn add(&mut self, doc: &Doc<'_>) -> Result<(), IndexError> {
        let nth = self.adds.fetch_add(1, Ordering::Relaxed) + 1;
        if self.fail_add == Some(nth) {
            self.inner.rollback();
            return Err(IndexError::Failed {
                action: "add",
                path: PathBuf::from("/refused"),
                error: "refused".to_owned(),
            });
        }
        self.inner.add(doc)
    }

    fn commit(&mut self, position: &Position) -> Result<Stats, IndexError> {
        self.inner.commit(position)
    }

    fn extents(&mut self, entry: Id) -> Result<Vec<Extent>, IndexError> {
        self.inner.extents(entry)
    }

    fn delete(&mut self, entry: Id, from: u64) -> Result<(), IndexError> {
        self.inner.delete(entry, from)
    }

    fn rollback(&mut self) {
        self.inner.rollback();
    }
}

fn failing(
    adds: &Arc<AtomicU64>,
    fail_add: Option<u64>,
    refuse_commit: bool,
) -> impl Fn(&Path) -> Box<dyn Index> {
    let adds = Arc::clone(adds);
    move |cache| {
        let inner: Box<dyn Index> = if refuse_commit {
            Box::new(Refusing {
                inner: disk(cache),
                clears: Arc::default(),
            })
        } else {
            disk(cache)
        };
        Box::new(Failing {
            inner,
            adds: Arc::clone(&adds),
            fail_add,
        })
    }
}

type Filed = (
    std::collections::BTreeMap<String, Vec<Id>>,
    Vec<(Id, Vec<Id>)>,
);

fn filed(sandbox: &Sandbox) -> Filed {
    let store = sandbox.store();
    let captures = store.captures_with("file:").expect("the capture labels");
    let mut words = std::collections::BTreeMap::new();
    for (_, label) in &captures {
        for word in bilbo_search::analyze::label_words(label.as_str()) {
            let named = store
                .with_words(std::slice::from_ref(&word))
                .expect("with_words");
            words.insert(word, named);
        }
    }
    for word in FOLDER_WORDS {
        let named = store
            .with_words(&bilbo_search::analyze::label_words(word))
            .expect("with_words");
        words.insert(word.to_owned(), named);
    }
    let children = captures
        .iter()
        .map(|(id, _)| (*id, store.belonging_to(&[*id]).expect("belonging_to")))
        .collect();
    (words, children)
}

const SMALL: (&str, &str) = ("BILBO_SEARCH_CHUNK_TOKENS", "256");
const NO_REBUILD_LINE: &str = "rebuilding the search index";
const WORKED: &str = "sessions/claude/p/7d1e4b9a-3c5f-4a2e-8b6d-0f9e1c2a3b4d.jsonl";
const ROLLOUT: &str = "sessions/codex/2026/11/08/rollout-2026-11-08T10-00-00-019a6c4d-3e5f-7a71-9b2c-4d6e8fa0b1c3.jsonl";
const WORKED_BYTES: &[u8] = include_bytes!(
    "../../../libs/entries/rust/fixtures/session/7d1e4b9a-3c5f-4a2e-8b6d-0f9e1c2a3b4d.jsonl"
);
const ROLLOUT_BYTES: &[u8] = include_bytes!(
    "../../../libs/entries/rust/fixtures/session/rollout-2026-11-08T10-00-00-019a6c4d-3e5f-7a71-9b2c-4d6e8fa0b1c3.jsonl"
);
const FOLDER_WORDS: [&str; 6] = ["shed", "greenhouse", "beds", "garden", "hedges", "apiary"];
const SHED: [&str; 6] = [
    "recall",
    "--in",
    "/home/me/src/shed",
    "--",
    "frost",
    "compost",
];

fn write_the_workers(sandbox: &Sandbox) {
    sandbox.write(WORKED, WORKED_BYTES);
    sandbox.write(ROLLOUT, ROLLOUT_BYTES);
}

fn kept_by(run: &Run, entries: &str) -> bool {
    let line = format!("bilbo: --in kept {entries}");
    run.stderr.iter().any(|said| said.starts_with(&line))
}

fn remember_through(
    sandbox: &Sandbox,
    target: &str,
    extra: &[(&str, &str)],
    index: &dyn Fn(&Path) -> Box<dyn Index>,
) -> Run {
    sandbox.remember_with_vars(
        target,
        extra,
        index,
        &shared_tokenizer,
        false,
        &Arc::default(),
    )
}

#[test]
fn a_deleted_cache_comes_back_with_the_same_labels_through_reindex() {
    let sandbox = Sandbox::filled("labels_same");
    write_the_workers(&sandbox);
    assert_eq!(
        sandbox.run(&["remember", &sandbox.path("sessions")]).code,
        0
    );
    let held = filed(&sandbox);
    assert!(
        held.0["shed"].len() == 2
            && held.0["greenhouse"].len() == 1
            && held.0["hedges"].len() == 1
            && held.0["apiary"].len() == 1,
        "the folders the readers found are filed: {:?}",
        held.0
    );
    assert!(
        held.0.values().any(|named| !named.is_empty()),
        "the sandbox files some label"
    );
    fs::remove_dir_all(sandbox.dir.join("cache")).expect("delete the cache folder");
    let gone = filed(&sandbox);
    assert!(
        gone.0.values().all(Vec::is_empty),
        "a cache made again holds no text label"
    );
    sandbox.reindex();
    assert!(filed(&sandbox) == held, "after reindex");
}

#[test]
fn an_index_update_files_what_it_indexes() {
    let sandbox = Sandbox::new("labels_update");
    sandbox.write("notes/a.md", b"# One\n\nthe first text about zebras\n");
    assert_eq!(sandbox.run(&["remember", &sandbox.path("notes")]).code, 0);
    let named = |sandbox: &Sandbox, word: &str| {
        sandbox
            .store()
            .with_words(&[word.to_owned()])
            .expect("with_words")
    };
    assert!(named(&sandbox, "orchard").is_empty());
    sandbox.write(
        "notes/orchard/b.md",
        b"# Two\n\nthe second text about giraffes\n",
    );
    assert_eq!(sandbox.run(&["remember", &sandbox.path("notes")]).code, 0);
    let label = CaptureLabel::file(&sandbox.dir.join("notes/orchard/b.md")).expect("a label");
    let id = sandbox
        .store()
        .by_capture(&label)
        .expect("a lookup")
        .expect("an entry")
        .id;
    assert_eq!(named(&sandbox, "orchard"), [id]);
}

#[test]
fn a_rebuild_stopped_at_any_step_leaves_the_scope_of_the_index_it_left() {
    let sandbox = Sandbox::filled("labels_rebuild");
    write_the_workers(&sandbox);
    assert_eq!(
        sandbox.run(&["remember", &sandbox.path("sessions")]).code,
        0
    );
    let recalled = || sandbox.run(&["recall", "--in", "notes", "--", "garden"]);
    let in_shed = || sandbox.run(&SHED);
    let before = recalled();
    assert_eq!(before.code, 0, "{:?}", before.stderr);
    assert!(kept_by(&before, "3 entries"), "{:?}", before.stderr);
    let shed = in_shed();
    assert_eq!(shed.code, 0, "{:?}", shed.stderr);
    assert!(kept_by(&shed, "2 entries"), "{:?}", shed.stderr);
    let held = filed(&sandbox);
    for (case, fail_add, refuse_commit) in [
        ("a", Some(1), false),
        ("b", Some(5), false),
        ("c", None, true),
    ] {
        let adds = Arc::new(AtomicU64::new(0));
        let run = remember_through(
            &sandbox,
            &sandbox.path("notes"),
            &[SMALL],
            &failing(&adds, fail_add, refuse_commit),
        );
        assert_eq!(run.code, 1, "{case}: {:?}", run.stderr);
        assert!(
            adds.load(Ordering::Relaxed) >= fail_add.unwrap_or(1),
            "{case}: the run reached its stop"
        );
        let after = recalled();
        assert_eq!(after.code, 0, "{case}: {:?}", after.stderr);
        assert_eq!(after.stdout, before.stdout, "{case}");
        assert_eq!(after.stderr, before.stderr, "{case}");
        let after_shed = in_shed();
        assert_eq!(after_shed.code, 0, "{case}: {:?}", after_shed.stderr);
        assert_eq!(after_shed.stdout, shed.stdout, "{case}");
        assert_eq!(after_shed.stderr, shed.stderr, "{case}");
        assert!(
            filed(&sandbox) == held,
            "{case}: the rows of every capture label and every folder"
        );
        let plain = sandbox.run(&["remember", &sandbox.path("notes")]);
        assert_eq!(
            (plain.code, plain.stderr),
            (0, Vec::<String>::new()),
            "{case}"
        );
    }
    let honest = sandbox.run_with(&["remember", &sandbox.path("notes")], &[SMALL], None);
    assert_eq!(honest.code, 0, "{:?}", honest.stderr);
    assert!(
        honest
            .stderr
            .iter()
            .any(|line| line.contains(NO_REBUILD_LINE)),
        "{:?}",
        honest.stderr
    );
    assert!(filed(&sandbox) == held, "after an honest rebuild");
}

#[test]
fn an_update_stopped_at_any_step_leaves_the_scope_of_the_index_it_left() {
    for (case, fail_add, refuse_commit) in [("a", Some(1), false), ("b", None, true)] {
        let sandbox = Sandbox::filled(&format!("labels_update_{case}"));
        let first = sandbox.run(&["recall", "--in", "notes", "--", "garden"]);
        assert_eq!(first.code, 0, "{:?}", first.stderr);
        let held = filed(&sandbox);
        sandbox.write(
            "notes/orchard/c.md",
            b"# Three\n\nthe third text about zebras\n",
        );
        let adds = Arc::new(AtomicU64::new(0));
        let run = remember_through(
            &sandbox,
            &sandbox.path("notes/orchard/c.md"),
            &[],
            &failing(&adds, fail_add, refuse_commit),
        );
        assert_eq!(run.code, 1, "{case}: {:?}", run.stderr);
        let after = sandbox.run(&["recall", "--in", "notes", "--", "garden"]);
        assert_eq!(after.code, 0, "{case}: {:?}", after.stderr);
        assert_eq!(after.stdout, first.stdout, "{case}");
        let named = sandbox
            .store()
            .with_words(&["orchard".to_owned()])
            .expect("with_words");
        if refuse_commit {
            assert_eq!(
                named.len(),
                1,
                "{case}: filed before the commit was refused"
            );
            let new = sandbox.run(&["recall", "--in", "orchard", "--", "zebras"]);
            assert_eq!(new.code, 1, "{:?}", new.stderr);
            for line in [
                "bilbo: the index is behind the store by 1 entry; bilbo refresh brings it up to date",
                "bilbo: --in kept 1 entry",
                "bilbo: nothing matched",
            ] {
                assert!(
                    new.stderr.iter().any(|said| said.starts_with(line)),
                    "{line}: {:?}",
                    new.stderr
                );
            }
        } else {
            assert!(
                named.is_empty(),
                "{case}: nothing filed before the first add"
            );
            let children = filed(&sandbox).1;
            assert!(held.1.iter().all(|row| children.contains(row)));
        }
        let plain = sandbox.run(&["remember", &sandbox.path("notes")]);
        assert_eq!(
            (plain.code, plain.stderr),
            (0, Vec::<String>::new()),
            "{case}"
        );
        let found = sandbox.run(&["recall", "--in", "orchard", "--", "zebras"]);
        assert_eq!(found.code, 0, "{case}: {:?}", found.stderr);
    }
}

#[test]
fn an_index_made_before_readers_gave_labels_is_made_again() {
    let sandbox = Sandbox::new("labels_render");
    write_the_workers(&sandbox);
    let before = sandbox.remember_rendered(&Remembering {
        target: &sandbox.path("sessions"),
        extra: &[],
        render: Some("markdown/1/heading_width=100 session/1"),
        index: &disk,
        load: &shared_tokenizer,
        panicky: false,
        said: &Arc::default(),
    });
    assert_eq!(before.code, 0, "{:?}", before.stderr);
    assert!(
        sandbox
            .payload()
            .contains("\nrender markdown/1/heading_width=100 session/1\n"),
        "{}",
        sandbox.payload()
    );
    let run = sandbox.run(&["remember", &sandbox.path("sessions")]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert!(
        run.stderr.iter().any(|line| line.contains(NO_REBUILD_LINE)),
        "{:?}",
        run.stderr
    );
    assert!(
        sandbox
            .payload()
            .contains("\nrender markdown/1/heading_width=100 session/3 note/1\n")
    );
}

#[test]
fn a_session_that_grew_and_named_a_new_directory_is_found_by_it_after_the_next_remember() {
    let sandbox = Sandbox::new("labels_grown");
    let lines: Vec<&[u8]> = WORKED_BYTES
        .split_inclusive(|byte| *byte == b'\n')
        .collect();
    let start: Vec<u8> = lines[..2].concat();
    sandbox.write(WORKED, &start);
    assert_eq!(
        sandbox.run(&["remember", &sandbox.path("sessions")]).code,
        0
    );
    let greenhouse = ["recall", "--in", "/home/me/src/greenhouse", "--", "frost"];
    let before = sandbox.run(&greenhouse);
    assert_eq!(before.code, 1, "{:?}", before.stderr);
    assert!(
        before
            .stderr
            .iter()
            .any(|line| line.contains("names no entry")),
        "{:?}",
        before.stderr
    );
    assert!(kept_by(&sandbox.run(&SHED), "1 entry"));
    sandbox.write(WORKED, WORKED_BYTES);
    let run = sandbox.run(&["remember", &sandbox.path("sessions")]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    let after = sandbox.run(&greenhouse);
    assert_eq!(after.code, 0, "{:?}", after.stderr);
    assert!(kept_by(&after, "1 entry"), "{:?}", after.stderr);
}

#[test]
fn a_cache_whose_catalog_an_older_bilbo_left_is_refused_and_made_again() {
    let sandbox = Sandbox::new("labels_older_catalog");
    write_the_workers(&sandbox);
    assert_eq!(
        sandbox.run(&["remember", &sandbox.path("sessions")]).code,
        0
    );
    let first = sandbox.run(&SHED);
    assert_eq!(first.code, 0, "{:?}", first.stderr);
    assert!(kept_by(&first, "2 entries"), "{:?}", first.stderr);

    let catalog = sandbox.cache().join("catalog.sqlite");
    let mut bytes = fs::read(&catalog).expect("the catalog");
    assert_eq!(bytes[60..64], 8u32.to_be_bytes(), "this bilbo's version");
    bytes[60..64].copy_from_slice(&7u32.to_be_bytes());
    fs::write(&catalog, bytes).expect("a catalog the last release made");

    let refused = sandbox.run(&SHED);
    assert_eq!((refused.code, refused.stdout.as_str()), (1, ""));
    assert_eq!(
        refused.stderr,
        [format!(
            "bilbo: the cache folder {} holds no catalog of this store, so its search index cannot be trusted; bilbo refresh makes both again",
            sandbox.cache().display()
        )]
    );
    let run = sandbox.run(&["remember", &sandbox.path("sessions")]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert!(
        run.stderr.iter().any(|line| line
            == "bilbo: rebuilding the search index: the store's catalog is not the one it was made from"),
        "{:?}",
        run.stderr
    );
    let again = sandbox.run(&SHED);
    assert_eq!(again.code, 0, "{:?}", again.stderr);
    assert!(kept_by(&again, "2 entries"), "{:?}", again.stderr);
}

#[test]
fn words_on_a_catalog_made_again_are_said_to_be_incomplete() {
    let sandbox = Sandbox::filled("labels_catalog");
    fs::remove_file(sandbox.cache().join("catalog.sqlite")).expect("remove the catalog");
    sandbox.write("notes/extra.md", b"# Extra\n\nmore about the garden\n");
    let adds = Arc::new(AtomicU64::new(0));
    let run = remember_through(
        &sandbox,
        &sandbox.path("notes/extra.md"),
        &[],
        &failing(&adds, Some(1), false),
    );
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    let unknown = "bilbo: the index cannot be compared with the store's catalog, so each hit was checked against the store; bilbo refresh brings both up to date";
    let worded = "bilbo: --in may name fewer entries than it should: labels are filed when the index is made; bilbo refresh brings both up to date";
    let words = sandbox.run(&["recall", "--in", "notes", "--", "garden"]);
    assert_eq!((words.code, words.stdout.as_str()), (1, ""));
    for line in ["bilbo: --in 'notes' names no entry", unknown, worded] {
        assert!(
            words.stderr.iter().any(|said| said == line),
            "{line}: {:?}",
            words.stderr
        );
    }
    let sections = CaptureLabel::file(&sandbox.dir.join("notes/sections.md")).expect("a label");
    let id = sandbox
        .store()
        .by_capture(&sections)
        .expect("a lookup")
        .expect("an entry")
        .id;
    let by_id = sandbox.run(&["recall", "--in", &id.short().to_string(), "--", "garden"]);
    assert_eq!(by_id.code, 0, "{:?}", by_id.stderr);
    assert!(
        by_id.stderr.iter().any(|said| said == unknown),
        "{:?}",
        by_id.stderr
    );
    assert!(
        !by_id.stderr.iter().any(|said| said == worded),
        "{:?}",
        by_id.stderr
    );
    let plain = sandbox.run(&["remember", &sandbox.path("notes")]);
    assert_eq!(plain.code, 0, "{:?}", plain.stderr);
    let words = sandbox.run(&["recall", "--in", "notes", "--", "garden"]);
    assert_eq!(words.code, 0, "{:?}", words.stderr);
    assert!(
        !words
            .stderr
            .iter()
            .any(|said| said == unknown || said == worded)
    );
    assert!(
        words
            .stderr
            .iter()
            .any(|said| said.starts_with("bilbo: --in kept 3 entries")),
        "{:?}",
        words.stderr
    );
}

#[test]
fn a_withdrawn_entry_leaves_the_index_and_comes_back_with_its_file() {
    let sandbox = Sandbox::new("withdrawn_index");
    fs::write(
        sandbox.dir.join("config/config.toml"),
        format!(
            "[[follow]]\npath = {:?}\nkind = \"markdown\"\n",
            sandbox.path("notes")
        ),
    )
    .expect("a config that follows the notes");
    sandbox.write("notes/a.md", b"# A\n\na note about giraffes\n");
    sandbox.write("notes/b.md", b"# B\n\na note about zebras\n");
    assert_eq!(sandbox.run(&["refresh"]).code, 0);
    let hits = sandbox.rank("zebras", 5);
    assert_eq!(hits.len(), 1);
    let entry = hits[0].found.entry;

    fs::remove_file(sandbox.dir.join("notes/b.md")).expect("remove");
    let run = sandbox.run(&["refresh"]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert!(sandbox.rank("zebras", 5).is_empty());
    let recalled = sandbox.run(&["recall", "--", "zebras"]);
    assert_eq!(recalled.code, 1, "{:?}", recalled.stderr);
    assert_eq!(recalled.stdout, "");
    assert_eq!(
        recalled.stderr.last().map(String::as_str),
        Some("bilbo: nothing matched")
    );

    sandbox.write("notes/b.md", b"# B\n\na note about zebras\n");
    let run = sandbox.run(&["refresh"]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    let back = sandbox.rank("zebras", 5);
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].found.entry, entry);
}

type Indexer = Box<dyn Fn(&Path) -> Box<dyn Index>>;

#[test]
fn a_served_pass_says_its_moves_unless_the_store_fails() {
    const NOTE_ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE";
    for store_fails in [true, false] {
        let sandbox = Sandbox::new(if store_fails {
            "served_move_store"
        } else {
            "served_move_index"
        });
        fs::write(
            sandbox.dir.join("config/config.toml"),
            format!(
                "[[follow]]\npath = {:?}\nkind = \"markdown\"\n",
                sandbox.path("notes")
            ),
        )
        .expect("a config that follows the notes");
        sandbox.write(
            "notes/a.md",
            format!("---\nid: {NOTE_ID}\n---\n# A\n").as_bytes(),
        );
        let run = sandbox.run(&["remember", &sandbox.path("notes")]);
        assert_eq!(run.code, 0, "{:?}", run.stderr);
        fs::rename(
            sandbox.dir.join("notes/a.md"),
            sandbox.dir.join("notes/b.md"),
        )
        .expect("rename");

        let vars = sandbox.vars();
        let settings = settings::load(
            &|name| vars.get(name).cloned(),
            &|path| fs::read(path),
            &bilbo_cli::kind_keys(),
            &bilbo_cli::provider_keys(),
        )
        .expect("settings");
        let readers = bilbo_cli::readers(&settings).expect("the readers");
        let rendering = bilbo_cli::rendering(&settings).expect("the rendering");
        let clears = Arc::new(AtomicU64::new(0));
        let index: Indexer = if store_fails {
            Box::new(disk)
        } else {
            let clears = Arc::clone(&clears);
            Box::new(move |cache: &Path| -> Box<dyn Index> {
                Box::new(Refusing {
                    inner: disk(cache),
                    clears: Arc::clone(&clears),
                })
            })
        };
        let indexing = bilbo_cli::indexing(
            &settings,
            &readers,
            &rendering,
            &bilbo_cli::tokenizer,
            &*index,
            bilbo_cli::console::progress::Progress::quiet(),
        );
        let options = bilbo_store::segments::Options {
            hook: store_fails.then(|| -> bilbo_store::segments::Hook {
                Box::new(|step| {
                    if step == bilbo_store::segments::Step::Releasing {
                        Err(io::Error::other("released"))
                    } else {
                        Ok(())
                    }
                })
            }),
            ..settings.store.options()
        };
        let store = Store::open(&settings.layout(), options, &mut |_| {}).expect("open the store");
        fs::write(sandbox.dir.join("state/bilbo/store.again"), b"1").expect("the flag");
        let kinds = bilbo_cli::kinds(&settings).expect("the kinds");
        let closing = bilbo_cli::remember::follows::finish(
            store,
            &settings.follow.value,
            &kinds,
            &indexing,
            0,
        );
        let lines: Vec<String> = closing
            .messages
            .iter()
            .flat_map(Message::plain_lines)
            .collect();
        let ran = "bilbo: ran the follows again for another bilbo: new 0, appended 0, new generation 0, unchanged 1, refused 0";
        if store_fails {
            assert!(closing.failed, "{lines:?}");
            assert_eq!(
                lines,
                [
                    ran.to_owned(),
                    "bilbo: stopped at the test hook Releasing".to_owned()
                ]
            );
            let read = Store::open_read_only(&settings.layout(), Options::default(), &mut |_| {})
                .expect("read");
            let meta = read
                .meta(Id::parse(NOTE_ID).expect("an id"))
                .expect("a meta")
                .expect("an entry");
            assert_eq!(
                meta.labels.capture,
                CaptureLabel::file(&sandbox.dir.join("notes/b.md"))
            );
        } else {
            assert!(closing.refused && !closing.failed, "{lines:?}");
            assert_eq!(
                lines[0],
                format!(
                    "bilbo: moved {}: its id {NOTE_ID} was held by file:{}",
                    sandbox.path("notes/b.md"),
                    sandbox.path("notes/a.md")
                )
            );
            assert_eq!(lines[1], ran);
            assert!(
                lines[2..]
                    .iter()
                    .any(|line| line.starts_with("bilbo: the search index was not updated: ")),
                "{lines:?}"
            );
        }
    }
}

#[test]
fn an_update_that_fails_is_not_tried_again_by_the_close_loop() {
    let sandbox = Sandbox::filled("fatal");
    fs::write(
        sandbox.dir.join("config/config.toml"),
        format!(
            "[[follow]]\npath = {:?}\nkind = \"markdown\"\n",
            sandbox.path("notes")
        ),
    )
    .expect("a config that follows the notes");
    fs::remove_dir_all(bilbo_search::tantivy::folder(&sandbox.cache()))
        .expect("move the index away");
    sandbox.write("notes/first.md", b"# First\n\na note about zebras\n");
    sandbox.write("notes/second.md", b"# Second\n\na note about giraffes\n");
    let vars = sandbox.vars();
    let settings = settings::load(
        &|name| vars.get(name).cloned(),
        &|path| fs::read(path),
        &bilbo_cli::kind_keys(),
        &bilbo_cli::provider_keys(),
    )
    .expect("settings");
    let readers = bilbo_cli::readers(&settings).expect("the readers");
    let rendering = bilbo_cli::rendering(&settings).expect("the rendering");
    let clears = Arc::new(AtomicU64::new(0));
    let refusing = {
        let clears = Arc::clone(&clears);
        move |cache: &Path| -> Box<dyn Index> {
            Box::new(Refusing {
                inner: disk(cache),
                clears: Arc::clone(&clears),
            })
        }
    };
    let notices = Arc::new(Mutex::new(Vec::new()));
    let mut indexing = bilbo_cli::indexing(
        &settings,
        &readers,
        &rendering,
        &bilbo_cli::tokenizer,
        &refusing,
        bilbo_cli::console::progress::Progress::quiet(),
    );
    indexing.progress = bilbo_cli::console::progress::Progress::quiet_into({
        let notices = Arc::clone(&notices);
        Box::new(move |message: &Message| {
            notices
                .lock()
                .expect("notices")
                .extend(message.plain_lines());
        })
    });
    let options = bilbo_store::segments::Options {
        hook: Some(flag_at_two_captures(
            sandbox.dir.join("state/bilbo/store.again"),
        )),
        ..settings.store.options()
    };
    let mut store = Store::open(&settings.layout(), options, &mut |_| {}).expect("open the store");
    let kinds = bilbo_cli::kinds(&settings).expect("the kinds");
    let first = bilbo_entries::remember::plan(
        &bilbo_entries::remember::Request {
            target: sandbox.dir.join("notes/first.md"),
            kind: None,
            tags: bilbo_entries::remember::Tagging::default(),
            run: bilbo_entries::remember::Run::ByHand,
        },
        &kinds,
        &bilbo_cli::remember::disk::Disk,
    )
    .expect("a plan");
    bilbo_entries::remember::keep(&first, &bilbo_cli::remember::disk::Disk, &mut store)
        .expect("the first capture");
    let closing =
        bilbo_cli::remember::follows::finish(store, &settings.follow.value, &kinds, &indexing, 1);
    assert_eq!(
        clears.load(Ordering::Relaxed),
        1,
        "the index was cleared once"
    );
    assert!(closing.refused && !closing.failed);
    let lines: Vec<String> = closing
        .messages
        .iter()
        .flat_map(Message::plain_lines)
        .collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(
        lines[0],
        "bilbo: the search index was not updated: cannot commit the index /refused: refused; bilbo reindex makes the index again"
    );
    assert!(
        lines[1].starts_with("bilbo: ran the follows again for another bilbo: new 1, "),
        "{lines:?}"
    );
    assert!(
        lines[2].starts_with("bilbo: ran the follows again for another bilbo: new 0, "),
        "{lines:?}"
    );
    assert_eq!(
        notices.lock().expect("notices").clone(),
        ["bilbo: building the search index: 7 entries"]
    );
}

#[test]
fn an_entry_the_reader_fails_on_is_named_and_the_run_exits_1_with_the_capture_kept() {
    let sandbox = Sandbox::new("reader_fails");
    sandbox.write("notes/a.md", b"# One\n\nthe first text about zebras\n");
    sandbox.write("notes/b.md", b"# Two\n\nthe POISON text\n");
    let run = sandbox.remember_with(
        &sandbox.path("notes"),
        &disk,
        &bilbo_cli::tokenizer,
        true,
        &Arc::default(),
    );
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        run.stdout.lines().next(),
        Some("new 2, appended 0, new generation 0, unchanged 0, refused 0")
    );
    let store = sandbox.store();
    let label = CaptureLabel::file(&sandbox.dir.join("notes/b.md")).expect("a capture label");
    let head = store.by_capture(&label).expect("a head").expect("kept");
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: left out {}: its reader or the tokenizer panicked",
            head.id
        )]
    );
    assert_eq!(sandbox.rank("zebras", 5).len(), 1);
    assert!(sandbox.rank("poison", 5).is_empty());
}

#[test]
fn a_reindex_seals_when_a_seal_is_due() {
    let sandbox = Sandbox::filled("seals");
    let sealed = |sandbox: &Sandbox| {
        fs::read_dir(sandbox.dir.join("store"))
            .expect("the store")
            .filter(|entry| {
                entry
                    .as_ref()
                    .is_ok_and(|entry| entry.path().extension().is_some_and(|e| e == "seg"))
            })
            .count()
    };
    assert_eq!(sealed(&sandbox), 0);
    let hour_ago = SystemTime::now() - Duration::from_secs(61 * 60);
    let millis = hour_ago
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after 1970")
        .as_millis();
    fs::write(
        sandbox.dir.join("state/bilbo/open.since"),
        format!("{millis}\n"),
    )
    .expect("backdate the open segment");
    sandbox.reindex();
    assert_eq!(sealed(&sandbox), 1, "the close of the reindex sealed it");
}

fn fnv(hash: u64, data: &[u8]) -> u64 {
    data.iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[expect(
    clippy::disallowed_methods,
    reason = "the done check is told its folders by the environment"
)]
fn folder(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("{name}")))
}

#[expect(clippy::disallowed_macros, reason = "the done check prints its counts")]
fn say(line: &str) {
    eprintln!("{line}");
}

#[test]
#[ignore = "the done check: an index built over a scratch store; DONE_STORE, DONE_STATE and DONE_CACHE are the three folders of a store bilbo reindex ran over"]
fn what_an_index_of_the_done_check_store_holds() {
    const START: u64 = 0xcbf2_9ce4_8422_2325;
    let cache = folder("DONE_CACHE");
    let index = Tantivy::at(bilbo_search::tantivy::folder(&cache), options());
    let rows = index.documents().expect("the documents");
    let mut digest = START;
    for row in &rows {
        digest = fnv(digest, format!("{row:?}\n").as_bytes());
    }
    say(&format!(
        "index: {} documents, rows {digest:016x}",
        rows.len()
    ));
    let mut hits = START;
    let mut found = 0;
    for query in [
        "decide the store layout",
        "tantivy index commit",
        "why did the test fail",
        "garden",
        "reindex the catalog",
        "tokenizer",
        "error handling in the hook",
        "bazel build",
        "notes",
        "what did we decide about sync",
    ] {
        for candidate in rank(&cache, query, 50) {
            hits = fnv(
                hits,
                format!("{} {:?}\n", candidate.score.to_bits(), candidate.found).as_bytes(),
            );
            found += 1;
        }
    }
    say(&format!("index: {found} hits of 10 queries, {hits:016x}"));

    let layout = bilbo_store::layout::Layout {
        root: folder("DONE_STORE"),
        state: folder("DONE_STATE"),
        cache,
    };
    let store = Store::open_read_only(&layout, Options::default(), &mut |_| {}).expect("open");
    let settings = settings::load(
        &|name| (name == "HOME").then(|| "/nowhere".into()),
        &|_| Err(io::ErrorKind::NotFound.into()),
        &bilbo_cli::kind_keys(),
        &bilbo_cli::provider_keys(),
    )
    .expect("the defaults");
    let readers = bilbo_cli::readers(&settings).expect("the readers");
    let (changes, _) = store
        .changes(&bilbo_store::entries::Cursor::start())
        .expect("changes");
    let ids: std::collections::BTreeSet<_> = changes
        .iter()
        .map(bilbo_store::entries::Change::id)
        .collect();
    let (mut entries, mut passages, mut rendered, mut records) = (0_u64, 0_u64, 0_u64, 0_u64);
    for id in ids {
        let Some(meta) = store.meta(id).expect("a meta") else {
            continue;
        };
        let Some(reader) = readers.iter().find(|reader| reader.kind() == meta.kind) else {
            continue;
        };
        let (generation, count) = store
            .extent(id, None)
            .expect("an extent")
            .expect("an entry");
        if count == 0 {
            continue;
        }
        let range = bilbo_store::entries::RecordRange { first: 1, count };
        let kept = store.read(id, generation, range).expect("records");
        let kept: Vec<&[u8]> = kept.iter().map(Vec::as_slice).collect();
        let made = reader.passages(&kept);
        entries += 1;
        records += count;
        passages += made.len() as u64;
        rendered += made
            .iter()
            .map(|passage| passage.text.len() as u64 + 1)
            .sum::<u64>();
    }
    say(&format!(
        "store: {entries} entries, {records} records, {passages} passages, {rendered} bytes of rendered text"
    ));
}

#[test]
fn the_workers_key_changes_no_document() {
    let sandbox = Sandbox::filled("workers_key");
    let terms = |workers: &str| {
        let run = sandbox.run_with(&["reindex"], &[("BILBO_SEARCH_WORKERS", workers)], None);
        assert_eq!(run.code, 0, "{:?}", run.stderr);
        sandbox.index().terms().expect("the terms")
    };
    let alone = terms("1");
    assert!(!alone.is_empty());
    assert_eq!(terms("8"), alone);
}

#[test]
fn the_tries_key_reaches_the_update() {
    let second_run_of = |extra: &[(&str, &str)]| {
        let sandbox = Sandbox::new("tries_key");
        sandbox.write("notes/a.md", b"# One\n\nthe first text about zebras\n");
        sandbox.write("notes/b.md", b"# Two\n\nthe POISON text\n");
        let target = sandbox.path("notes");
        let kept = |sandbox: &Sandbox| {
            sandbox.remember_with_vars(
                &target,
                extra,
                &disk,
                &bilbo_cli::tokenizer,
                true,
                &Arc::default(),
            )
        };
        assert_eq!(kept(&sandbox).code, 1);
        kept(&sandbox)
    };
    let once = second_run_of(&[("BILBO_SEARCH_ENTRY_TRIES", "1")]);
    assert_eq!((once.code, once.stderr), (0, Vec::<String>::new()));
    let again = second_run_of(&[]);
    assert_eq!(again.code, 1, "{:?}", again.stderr);
    assert_eq!(again.stderr.len(), 1, "{:?}", again.stderr);
}

#[test]
fn the_list_limit_reaches_the_index_and_the_lookup() {
    use std::io::Write;
    let sandbox = Sandbox::filled("list_limit_key");
    sandbox.reindex();
    let folder = bilbo_search::tantivy::folder(&sandbox.cache());
    fs::OpenOptions::new()
        .append(true)
        .open(folder.join("meta.json"))
        .expect("meta.json")
        .write_all(&vec![b' '; 2 << 20])
        .expect("pad");
    let section = |limit: Option<&str>| {
        settings::load(
            &|name| match name {
                "BILBO_SEARCH_LIST_LIMIT" => limit.map(OsString::from),
                _ => sandbox.vars().get(name).cloned(),
            },
            &|path| fs::read(path),
            &bilbo_cli::kind_keys(),
            &bilbo_cli::provider_keys(),
        )
        .expect("settings")
        .search
    };
    let positions = |limit: Option<&str>| {
        let search = section(limit);
        (
            bilbo_cli::index(&sandbox.cache(), &search).position(),
            bilbo_cli::lookup(&sandbox.cache(), &search).position(),
        )
    };
    let (indexed, looked) = positions(None);
    assert!(indexed.expect("a position").is_some());
    assert!(looked.expect("a position").is_some());
    let (indexed, looked) = positions(Some("1 MiB"));
    assert_eq!(indexed.expect("a position"), None);
    assert_eq!(looked.expect("a position"), None);
}

fn note_lines(parent: Id, count: u64) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    for number in 1..=count {
        let record = bilbo_entries::note::record::Record {
            text: format!("The carrot rows were thinned, number {number}."),
            at: Some(1_794_039_249),
            from: vec![bilbo_entries::note::record::Source {
                entry: parent,
                generation: 1,
                first: 1,
                last: 2,
            }],
        };
        lines.push((bilbo_cli::notes().write)(&record));
        if number == 1 {
            lines.push(b"{\"run\":{\"count\":1}}\n".to_vec());
        }
    }
    lines
}

fn parent_of(sandbox: &Sandbox) -> Id {
    let label = bilbo_store::labels::CaptureLabel::file(&sandbox.dir.join(WORKED))
        .expect("a capture label");
    sandbox
        .store()
        .by_capture(&label)
        .expect("a lookup")
        .expect("an entry")
        .id
}

#[test]
fn a_note_entry_is_indexed_a_document_a_note_and_grows_as_a_rebuilt_one() {
    let sandbox = Sandbox::new("note_entry");
    write_the_workers(&sandbox);
    assert_eq!(
        sandbox.run(&["remember", &sandbox.path("sessions")]).code,
        0
    );
    let parent = parent_of(&sandbox);
    let layout = sandbox.layout();
    let note = notes::noted(&layout, parent, &note_lines(parent, 2));
    sandbox.reindex();
    let held = |sandbox: &Sandbox| -> Vec<(u64, u64)> {
        sandbox
            .index()
            .documents()
            .expect("the documents")
            .iter()
            .filter(|row| row.entry == note.to_bytes())
            .map(|row| (row.first, row.count))
            .collect()
    };
    let mut firsts = held(&sandbox);
    firsts.sort_unstable();
    assert_eq!(firsts, [(1, 1), (3, 1)]);
    notes::noted(&layout, parent, &note_lines(parent, 4));
    let run = sandbox.run(&["remember", &sandbox.path("sessions")]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    let grown = sandbox.index().documents().expect("the documents");
    sandbox.reindex();
    assert_eq!(sandbox.index().documents().expect("the documents"), grown);
    let mut after = held(&sandbox);
    after.sort_unstable();
    assert_eq!(after, [(1, 1), (3, 1), (4, 1), (5, 1)]);
}

#[test]
fn an_index_made_before_the_note_reader_is_made_again_once() {
    let sandbox = Sandbox::new("note_render");
    write_the_workers(&sandbox);
    let before = sandbox.remember_rendered(&Remembering {
        target: &sandbox.path("sessions"),
        extra: &[],
        render: Some("markdown/1/heading_width=100 session/3"),
        index: &disk,
        load: &shared_tokenizer,
        panicky: false,
        said: &Arc::default(),
    });
    assert_eq!(before.code, 0, "{:?}", before.stderr);
    let recall = sandbox.run(&["recall", "--", "zebras"]);
    assert_eq!(recall.code, 1, "{:?}", recall.stderr);
    assert!(
        recall
            .stderr
            .iter()
            .any(|line| line.contains("by another bilbo")),
        "{:?}",
        recall.stderr
    );
    let again = sandbox.run(&["remember", &sandbox.path("sessions")]);
    assert_eq!(again.code, 0, "{:?}", again.stderr);
    assert!(
        again
            .stderr
            .iter()
            .any(|line| line.contains(NO_REBUILD_LINE)),
        "{:?}",
        again.stderr
    );
    assert!(
        sandbox
            .payload()
            .contains("\nrender markdown/1/heading_width=100 session/3 note/1\n")
    );
    let once = sandbox.run(&["remember", &sandbox.path("sessions")]);
    assert_eq!(once.code, 0, "{:?}", once.stderr);
    assert!(
        !once
            .stderr
            .iter()
            .any(|line| line.contains(NO_REBUILD_LINE)),
        "{:?}",
        once.stderr
    );
}

#[test]
fn an_index_made_before_sessions_named_the_folders_they_were_given_is_made_again_once() {
    let sandbox = Sandbox::new("given_render");
    write_the_workers(&sandbox);
    let before = sandbox.remember_rendered(&Remembering {
        target: &sandbox.path("sessions"),
        extra: &[],
        render: Some("markdown/1/heading_width=100 session/2 note/1"),
        index: &disk,
        load: &shared_tokenizer,
        panicky: false,
        said: &Arc::default(),
    });
    assert_eq!(before.code, 0, "{:?}", before.stderr);
    let again = sandbox.run(&["remember", &sandbox.path("sessions")]);
    assert_eq!(again.code, 0, "{:?}", again.stderr);
    assert!(
        again
            .stderr
            .iter()
            .any(|line| line.contains(NO_REBUILD_LINE)),
        "{:?}",
        again.stderr
    );
    assert!(
        sandbox
            .payload()
            .contains("\nrender markdown/1/heading_width=100 session/3 note/1\n")
    );
    let once = sandbox.run(&["remember", &sandbox.path("sessions")]);
    assert_eq!(once.code, 0, "{:?}", once.stderr);
    assert!(
        !once
            .stderr
            .iter()
            .any(|line| line.contains(NO_REBUILD_LINE)),
        "{:?}",
        once.stderr
    );
}

fn capture_of_kind(layout: &Layout, label: &str, kind: &str, text: &[u8]) {
    let label = CaptureLabel::new(label.to_owned()).expect("a capture label");
    let mut store = Store::open(
        layout,
        bilbo_store::segments::Options::default(),
        &mut |_| {},
    )
    .expect("open the store");
    store
        .capture(&Capture {
            label: &label,
            kind,
            id: None,
            id_label: None,
            stamp: None,
            bytes: text,
            ends: &[text.len()],
            tags: &Tags::default(),
        })
        .expect("capture");
    store.close().expect("close");
}

#[test]
fn reindex_passes_over_a_summarys_entry_and_still_names_a_kind_no_reader_reads() {
    let sandbox = Sandbox::filled("kept_unread");
    let before = sandbox.reindex();
    assert_eq!(before.stderr, Vec::<String>::new());
    let [entries, chunks, unread, failed, _] = numbers(&before.stdout);
    assert_eq!((unread, failed), (0, 0));
    assert_eq!(bilbo_cli::kept_unread(), ["summary"]);
    let searched = sandbox.run(&["recall", "--", "garden"]);
    assert_eq!(searched.code, 0, "{:?}", searched.stderr);
    assert!(!searched.stdout.is_empty());
    assert!(
        searched.stderr.iter().all(|line| !line.contains("behind")),
        "{:?}",
        searched.stderr
    );
    capture_of_kind(
        &sandbox.layout(),
        "summary:01M6ZGE4KTBYYH07AS2KVMSCAF",
        "summary",
        b"{\"summary\":{}}\n",
    );
    let after = sandbox.reindex();
    assert_eq!(after.stderr, Vec::<String>::new());
    let [more, rows, unread, failed, _] = numbers(&after.stdout);
    assert_eq!((more, rows, unread, failed), (entries, chunks, 0, 0));
    let recalled = sandbox.run(&["recall", "--", "garden"]);
    assert_eq!(
        (recalled.code, &recalled.stdout, &recalled.stderr),
        (searched.code, &searched.stdout, &searched.stderr)
    );
    capture_of_kind(
        &sandbox.layout(),
        "pdf:01M6ZGE4KTBYYH07AS2KVMSCAG",
        "pdf",
        b"%PDF\n",
    );
    let pdf = sandbox.run(&["reindex"]);
    assert_eq!(pdf.code, 0, "{:?}", pdf.stderr);
    let [_, _, unread, _, _] = numbers(&pdf.stdout);
    assert_eq!(unread, 1);
    assert_eq!(
        pdf.stderr,
        ["bilbo: left out 1 entry of kind pdf: no reader reads it"]
    );
}
