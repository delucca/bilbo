use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime};

use bilbo_store::entries::Entries;
use bilbo_store::id::Id;
use bilbo_store::labels::CaptureLabel;
use bilbo_store::layout::Layout;
use bilbo_store::segments::{Options, Store};

mod note_line;
mod notes;
mod runner;
mod sandbox;
mod scratch;
mod stores;

use runner::{Run, Sandbox};

const SECTIONS: &[u8] = include_bytes!("../../../libs/entries/rust/fixtures/markdown/sections.md");
const SESSION: &[u8] = include_bytes!(
    "../../../libs/entries/rust/fixtures/session/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl"
);
const UUID: &str = "8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b";

fn tune(
    mut indexing: bilbo_cli::console::indexing::Indexing<'_>,
) -> bilbo_cli::console::indexing::Indexing<'_> {
    indexing.tokenizer = &runner::shared_tokenizer;
    indexing
}

impl Sandbox {
    fn new(test: &str) -> Sandbox {
        let dir = scratch::scratch_dir(test);
        runner::claim(&dir);
        for folder in ["home", "config", "garden notes"] {
            fs::create_dir_all(dir.join(folder)).expect("create scratch");
        }
        fs::write(dir.join("config/config.toml"), "").expect("a config file");
        Sandbox { dir }
    }

    fn vars(&self) -> HashMap<String, OsString> {
        let mut vars = scratch::vars(&self.dir);
        vars.insert("BILBO_SEARCH_WORKERS".to_owned(), OsString::from("2"));
        vars
    }

    fn run(&self, args: &[&str]) -> Run {
        let vars = self.vars();
        runner::bilbo_with(Rc::new(move |name| vars.get(name).cloned()), args, &tune)
    }

    fn keep(&self, file: &Path) -> Id {
        let run = self.run(&["remember", &file.display().to_string()]);
        assert_eq!(
            (run.code, run.stderr.as_slice()),
            (0, &[][..]),
            "{}",
            run.stdout
        );
        assert!(run.stdout.starts_with("new 1, "), "{}", run.stdout);
        self.id_of(file)
    }
}

const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DG";
const TWIN: &str = "01JD5Q3V7XKM4P8R2T6W9YB0DG";
const MISSING: &str = "01JC5Q3V7XKM4P8R2T6W9YB0ZZ";
const SHORT: &str = "2T6W9YB0DG";
const LINE: &str = "A note with every kind of section a reader meets.";
const WATER: &str = "Water in the morning. A line longer than a small page";
const WAITING: &str = "bilbo: waiting for another bilbo to finish writing the store";
const BUSY: &str = "bilbo: another bilbo is writing the store";

fn write(path: &Path, bytes: &[u8]) {
    sandbox::write(path, bytes);
    fs::File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(SystemTime::now() - Duration::from_secs(3600))
        .expect("backdate");
}

fn row(line: usize, verdict: &str, reference: &str, detail: &str) -> String {
    format!("{line}\t{verdict}\t{reference}\t{detail}\n")
}

fn counts(checked: usize, ok: usize, elsewhere: usize, failed: usize) -> String {
    format!("checked {checked}, ok {ok}, elsewhere {elsewhere}, failed {failed}\n")
}

fn mention(line: usize, entry: &str) -> String {
    format!("bilbo: line {line}: no quote after bilbo:{entry}; it was not checked")
}

fn verdicts(run: &sandbox::Run) -> Vec<String> {
    run.stdout
        .lines()
        .filter(|line| line.contains('\t'))
        .filter_map(|line| line.split('\t').nth(1))
        .map(str::to_owned)
        .collect()
}

fn printed(run: &Run, needle: &str) -> String {
    let line = run
        .stdout
        .lines()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("{needle} is not on the page: {}", run.stdout));
    match line
        .strip_prefix("#r")
        .and_then(|rest| rest.split_once(' '))
    {
        Some((_, text)) => text.to_owned(),
        None => line.to_owned(),
    }
}

impl Sandbox {
    fn layout(&self) -> Layout {
        stores::layout(&self.vars())
    }

    fn garden(&self) -> PathBuf {
        self.dir.join("garden notes/garden-log.md")
    }

    fn session(&self) -> PathBuf {
        self.dir
            .join("home/.claude/projects/-home-me-src-garden")
            .join(format!("{UUID}.jsonl"))
    }

    fn kept(test: &str) -> Sandbox {
        let sandbox = Sandbox::new(test);
        write(&sandbox.garden(), SECTIONS);
        write(&sandbox.session(), SESSION);
        sandbox.keep(&sandbox.garden());
        sandbox.keep(&sandbox.session());
        sandbox
    }

    fn id_of(&self, file: &Path) -> Id {
        let store = Store::open(&self.layout(), Options::default(), &mut |_| {}).expect("open");
        store
            .by_capture(&CaptureLabel::file(file).expect("a label"))
            .expect("head")
            .expect("an entry")
            .id
    }

    fn cite_with(&self, extra: &[(&str, &str)], draft: &[u8]) -> sandbox::Run {
        let mut vars = self.vars();
        for (name, value) in extra {
            vars.insert((*name).to_owned(), OsString::from(value));
        }
        sandbox::run(vars, &["cite"], draft, None)
    }

    fn cite(&self, draft: &str) -> sandbox::Run {
        self.cite_with(&[], draft.as_bytes())
    }

    fn state_files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let layout = self.layout();
        let mut found = Vec::new();
        for root in [layout.root, layout.state, layout.cache] {
            match fs::metadata(&root) {
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => panic!("{}: {error}", root.display()),
            }
            let mut stack = vec![root];
            while let Some(dir) = stack.pop() {
                for entry in fs::read_dir(&dir).expect("a folder lists") {
                    let path = entry.expect("an entry").path();
                    if path.is_dir() {
                        stack.push(path);
                    } else {
                        let bytes = fs::read(&path).expect("a file reads");
                        found.push((path, bytes));
                    }
                }
            }
        }
        found.sort();
        found
    }
}

#[test]
fn a_quote_copied_from_a_page_of_read_is_ok_for_each_kind() {
    let sandbox = Sandbox::kept("cite_each_kind");
    let session = sandbox.id_of(&sandbox.session());
    let parent = Id::parse(ID).expect("an id");
    let text = "The north bed was told to wait for the second leaves.";
    let layout = sandbox.layout();
    let wrote = notes::noted(&layout, parent, &[note_line::line(parent, text, None, &[])]);

    let page = sandbox.run(&["read", &format!("{ID}#r8-11")]);
    let garden = printed(&page, "A note with every");
    let page = sandbox.run(&["read", &format!("{session}#r3")]);
    let prompt = printed(&page, "Thin the carrot");
    let page = sandbox.run(&["read", &format!("{wrote}#r1")]);
    let kept = printed(&page, "second leaves");
    assert_eq!(kept, text);

    let run = sandbox.cite(&format!(
        "bilbo:{ID}#r8-11 \"{garden}\"\nbilbo:{session}#r3 \"{prompt}\"\nbilbo:{wrote}#r1 \"{kept}\"\n"
    ));

    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(run.stderr, Vec::<String>::new());
    assert_eq!(
        run.stdout,
        [
            row(1, "ok", &format!("{ID}#r8-11"), "#r10"),
            row(2, "ok", &format!("{session}#r3"), "#r3"),
            row(3, "ok", &format!("{wrote}#r1"), "#r1"),
            counts(3, 3, 0, 0),
        ]
        .concat()
    );
}

#[test]
fn each_way_a_citation_fails_has_its_row_and_exits_1() {
    let sandbox = Sandbox::kept("cite_each_failure");
    let run = sandbox.cite(&format!(
        "bilbo:{ID}#r8-11 \"A note with every sort of section a reader meets.\"\n\
         bilbo:{ID}#r28-31 \"A hoe and a rake.\"\n\
         bilbo:{MISSING} \"A note with every kind of section\"\n\
         bilbo:{ID}#r35-40 \"{LINE}\"\n"
    ));

    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stderr, Vec::<String>::new());
    assert_eq!(
        run.stdout,
        [
            row(
                1,
                "quote_missing",
                &format!("{ID}#r8-11"),
                &format!("nearest: #r10 {LINE}")
            ),
            row(
                2,
                "too_short",
                &format!("{ID}#r28-31"),
                "5 words; quote at least 6"
            ),
            row(3, "id_missing", MISSING, &format!("no entry {MISSING}")),
            row(
                4,
                "locator_missing",
                &format!("{ID}#r35-40"),
                &format!("entry {ID} has 34 records: #r35-40 is outside it; the quote is in #r10")
            ),
            counts(4, 0, 0, 4),
        ]
        .concat()
    );
}

#[test]
fn the_draft_is_a_file_a_dash_or_no_argument() {
    let sandbox = Sandbox::kept("cite_draft_sources");
    let draft = format!("bilbo:{ID}#r8-11 \"{LINE}\"\n");
    let file = sandbox.dir.join("draft.md");
    sandbox::write(&file, draft.as_bytes());
    let file = file.display().to_string();
    let run = |args: &[&str], input: &[u8]| sandbox::run(sandbox.vars(), args, input, None);

    let named = run(&["cite", &file], b"");
    let dash = run(&["cite", "-"], draft.as_bytes());
    let none = run(&["cite"], draft.as_bytes());

    assert_eq!(named.code, 0, "{:?}", named.stderr);
    assert_eq!(
        named.stdout,
        [
            row(1, "ok", &format!("{ID}#r8-11"), "#r10"),
            counts(1, 1, 0, 0)
        ]
        .concat()
    );
    assert_eq!((&dash.stdout, dash.code), (&named.stdout, 0));
    assert_eq!((&none.stdout, none.code), (&named.stdout, 0));
}

#[test]
fn a_quote_over_two_lines_and_over_two_sections_is_ok() {
    let sandbox = Sandbox::kept("cite_two_records");
    let run = sandbox.cite(&format!(
        "bilbo:{ID}#r22-27 \"{WATER}\"\n\
         bilbo:{ID}#r28-34 \"A hoe and a rake. ## Harvest Nothing yet.\"\n\
         bilbo:{ID}#r22-27 \"Water in the morning. ... bed 30 holds 90 plants\"\n"
    ));

    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stdout,
        [
            row(1, "ok", &format!("{ID}#r22-27"), "#r25-26"),
            row(2, "ok", &format!("{ID}#r28-34"), "#r30-34"),
            row(3, "ok", &format!("{ID}#r22-27"), "#r25-26"),
            counts(3, 3, 0, 0),
        ]
        .concat()
    );
}

#[test]
fn a_sessions_quote_is_what_read_prints_never_the_raw_record() {
    let sandbox = Sandbox::kept("cite_session_text");
    let session = sandbox.id_of(&sandbox.session()).to_string();
    let raw = "Thin the carrot rows, then tell me how many seedlings are left.\\n\\nUse the north bed only.";
    let draft = format!(
        "bilbo:{session}#r3 \"user: Thin the carrot rows, then tell me\"\n\
         bilbo:{session}#r5-6 \"run_in_background: false tool_result Bash: 42 beds/north.csv\"\n\
         bilbo:{session}#r3 \"{raw}\"\n"
    );

    let run = sandbox.cite(&draft);

    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(verdicts(&run), ["ok", "ok", "quote_missing"]);
    let rows: Vec<&str> = run.stdout.lines().collect();
    assert!(rows[0].ends_with("\t#r3"), "{}", rows[0]);
    assert!(rows[1].ends_with("\t#r5-6"), "{}", rows[1]);
    let thinking = sandbox.cite_with(
        &[("BILBO_CITE_LEAST_WORDS", "3")],
        format!("bilbo:{session}#r4 \"Count first, then thin.\"\n").as_bytes(),
    );
    assert_eq!(verdicts(&thinking), ["quote_missing"]);
    assert!(
        thinking.stdout.contains("the quote is not in the text"),
        "{}",
        thinking.stdout
    );
}

#[test]
fn a_heading_path_fails_and_its_row_gives_the_records() {
    let sandbox = Sandbox::kept("cite_heading_path");
    let forms = "use #r<a>, #r<a>-<b>, #g<n> or #g<n>:r<a>-<b>";
    let heading = "The garden log > Watering";
    let run = sandbox.cite(&format!("bilbo:{ID}#{heading} \"{WATER}\"\n"));

    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        run.stdout,
        [
            row(
                1,
                "locator_missing",
                &format!("{ID}#{heading}"),
                &format!("'#{heading}' is not a locator: {forms}; the quote is in #r25-26")
            ),
            counts(1, 0, 0, 1),
        ]
        .concat()
    );
    let again = sandbox.cite(&format!("bilbo:{ID}#r25-26 \"{WATER}\"\n"));
    assert_eq!(again.code, 0, "{:?}", again.stderr);
    assert_eq!(verdicts(&again), ["ok"]);
}

#[test]
fn a_short_id_checks_and_one_of_two_entries_is_id_missing() {
    let sandbox = Sandbox::kept("cite_short_ids");
    let alone = sandbox.cite(&format!("bilbo:{SHORT}#r8-11 \"{LINE}\"\n"));
    assert_eq!(alone.code, 0, "{:?}", alone.stderr);
    assert_eq!(verdicts(&alone), ["ok"]);

    let twin = sandbox.dir.join("garden notes/twin.md");
    write(
        &twin,
        format!("---\nid: {TWIN}\n---\n\nSome body text.\nA second line.\n").as_bytes(),
    );
    sandbox.keep(&twin);
    let run = sandbox.cite(&format!(
        "bilbo:{SHORT} \"Some body text. A second line.\"\n"
    ));

    assert_eq!(run.code, 1, "{:?}", run.stderr);
    let label = |file: &Path| format!("file:{}", file.canonicalize().expect("canonical").display());
    let detail = format!(
        "{SHORT} names 2 entries: {ID} ({}), {TWIN} ({}); give the id of one",
        label(&sandbox.garden()),
        label(&twin)
    );
    assert_eq!(
        run.stdout,
        [
            row(
                1,
                "id_missing",
                SHORT,
                &bilbo_cli::console::message::sanitize(&detail)
            ),
            counts(1, 0, 0, 1),
        ]
        .concat()
    );
}

#[test]
fn a_forgotten_entry_checks_only_by_the_generation_it_had() {
    let sandbox = Sandbox::kept("cite_forgotten");
    let forgot = sandbox.run(&["forget", ID]);
    assert_eq!(forgot.code, 0, "{:?}", forgot.stderr);

    let run = sandbox.cite(&format!(
        "bilbo:{ID}#r8-11 \"{LINE}\"\nbilbo:{ID} \"{LINE}\"\nbilbo:{ID}#g1:r8-11 \"{LINE}\"\n"
    ));

    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        run.stdout,
        [
            row(
                1,
                "locator_missing",
                &format!("{ID}#r8-11"),
                &format!("entry {ID} has 0 records: #r8-11 is outside it")
            ),
            row(2, "quote_missing", ID, "the quote is not in the text"),
            row(3, "ok", &format!("{ID}#g1:r8-11"), "#g1:r10"),
            counts(3, 1, 0, 2),
        ]
        .concat()
    );
}

#[test]
fn a_draft_with_no_citation_exits_1_and_never_opens_the_store() {
    let sandbox = Sandbox::new("cite_no_citation");
    assert!(!sandbox.dir.join("store").exists());
    let run = sandbox.cite(&format!(
        "Some prose.\n\nSee bilbo:{ID} for the log, and bilbo:{ID}#r3 too.\n"
    ));

    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        [
            mention(3, ID),
            mention(3, ID),
            "bilbo: nothing to check: the draft holds no citation".to_owned()
        ]
    );
    let prose = sandbox.cite("Nothing to cite here.\n");
    assert_eq!(
        prose.stderr,
        ["bilbo: nothing to check: the draft holds no citation"]
    );
    assert!(!sandbox.dir.join("store").exists());
}

#[test]
fn a_store_that_is_not_there_holds_nothing_or_is_being_written() {
    let sandbox = Sandbox::new("cite_no_store");
    let draft = format!("bilbo:{ID}#r8-11 \"{LINE}\"\n");
    let gone = sandbox.cite(&draft);
    assert_eq!(gone.code, 1, "{:?}", gone.stderr);
    assert_eq!(gone.stdout, "");
    assert_eq!(
        gone.stderr,
        [format!(
            "bilbo: no store at {}",
            sandbox.dir.join("store").display()
        )]
    );

    let layout = sandbox.layout();
    let empty = Store::open(&layout, Options::default(), &mut |_| {}).expect("open");
    empty.close().expect("close");
    let none = sandbox.cite(&draft);
    assert_eq!(none.code, 1, "{:?}", none.stderr);
    assert_eq!(
        none.stdout,
        [
            row(
                1,
                "id_missing",
                &format!("{ID}#r8-11"),
                &format!("no entry {ID}: nothing is kept yet")
            ),
            counts(1, 0, 0, 1),
        ]
        .concat()
    );

    let held: Vec<fs::File> = ["store.lock", "store.writer"]
        .into_iter()
        .map(|name| {
            let file = fs::File::create(layout.state.join(name)).expect("a lock file");
            file.lock().expect("take the lock");
            file
        })
        .collect();
    let at_once = sandbox.cite_with(&[("BILBO_STORE_WAIT", "0s")], draft.as_bytes());
    assert_eq!(at_once.code, 1, "{:?}", at_once.stderr);
    assert_eq!(at_once.stdout, "");
    assert_eq!([at_once.notices, at_once.stderr].concat(), [BUSY]);
    let later = sandbox.cite_with(&[("BILBO_STORE_WAIT", "1s")], draft.as_bytes());
    assert_eq!(later.code, 1, "{:?}", later.stderr);
    assert_eq!(later.stdout, "");
    assert_eq!([later.notices, later.stderr].concat(), [WAITING, BUSY]);
    drop(held);
}

#[test]
fn a_check_changes_nothing_in_the_store_the_state_or_the_cache() {
    let sandbox = Sandbox::kept("cite_changes_nothing");
    let session = sandbox.id_of(&sandbox.session());
    let draft = format!(
        "See bilbo:{ID}.\nbilbo:{ID}#r8-11 \"{LINE}\"\nbilbo:{ID}#r12-21 \"{LINE}\"\n\
         bilbo:{ID}#r8-11 \"A note with every sort of section a reader meets.\"\n\
         bilbo:{ID}#r28-31 \"A hoe and a rake.\"\nbilbo:{MISSING} \"{LINE}\"\n\
         bilbo:{ID}#r99 \"{LINE}\"\nbilbo:{session}#r3 \"user: Thin the carrot rows, then tell me\"\n"
    );
    let before = sandbox.state_files();
    assert!(!before.is_empty());

    let run = sandbox.cite(&draft);

    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        verdicts(&run),
        [
            "ok",
            "quote_elsewhere",
            "quote_missing",
            "too_short",
            "id_missing",
            "locator_missing",
            "ok"
        ]
    );
    assert_eq!(sandbox.state_files(), before);
}

#[test]
fn the_two_keys_set_the_least_words_and_the_hints_width() {
    let sandbox = Sandbox::kept("cite_keys");
    let short = format!("bilbo:{ID}#r28-31 \"A hoe and a rake.\"\n");
    let strict = sandbox.cite(&short);
    assert_eq!(verdicts(&strict), ["too_short"]);
    let loose = sandbox.cite_with(&[("BILBO_CITE_LEAST_WORDS", "3")], short.as_bytes());
    assert_eq!(loose.code, 0, "{:?}", loose.stderr);
    assert_eq!(verdicts(&loose), ["ok"]);

    let changed =
        format!("bilbo:{ID}#r8-11 \"A note with every sort of section a reader meets.\"\n");
    let cut = sandbox.cite_with(&[("BILBO_CITE_HINT_WIDTH", "20")], changed.as_bytes());
    assert!(
        cut.stdout
            .contains("\tnearest: #r10 A note with every k\u{2026}\n"),
        "{}",
        cut.stdout
    );

    let refused = "bilbo: BILBO_CITE_LEAST_WORDS must be a whole number from 1 to 64, got \"0\"";
    for args in [&["cite"][..], &["read", ID]] {
        let mut vars = sandbox.vars();
        vars.insert("BILBO_CITE_LEAST_WORDS".to_owned(), OsString::from("0"));
        let run = sandbox::run(vars, args, short.as_bytes(), None);
        assert_eq!(run.code, 2, "{args:?}");
        assert_eq!(run.stdout, "");
        assert_eq!(run.stderr, [refused], "{args:?}");
    }
}

#[test]
fn a_draft_that_cannot_be_read_and_a_wrong_command_line() {
    let sandbox = Sandbox::kept("cite_unreadable");
    let run = |args: &[&str], input: &[u8]| sandbox::run(sandbox.vars(), args, input, None);
    let missing = sandbox.dir.join("nothing.md").display().to_string();
    let absent = run(&["cite", &missing], b"");
    assert_eq!(absent.code, 1, "{:?}", absent.stderr);
    assert_eq!(
        absent.stderr,
        [format!(
            "bilbo: cannot read {missing}: no such file or folder"
        )]
    );
    let folder = sandbox.dir.join("garden notes").display().to_string();
    let dir = run(&["cite", &folder], b"");
    assert_eq!(dir.code, 1, "{:?}", dir.stderr);
    assert_eq!(
        dir.stderr,
        [format!("bilbo: cannot read {folder}: it is a folder")]
    );
    let bytes = run(&["cite"], b"bilbo: \xff\xfe");
    assert_eq!(bytes.code, 1, "{:?}", bytes.stderr);
    assert_eq!(bytes.stderr, ["bilbo: the draft is not UTF-8"]);

    let empty = run(&["cite", ""], b"");
    assert_eq!(empty.code, 2, "{:?}", empty.stderr);
    assert_eq!(empty.stdout, "");
    assert_eq!(
        empty.stderr,
        [
            "bilbo: [file] needs a value",
            "bilbo: usage: bilbo cite [<file> | -]",
            "bilbo: see 'bilbo cite --help'"
        ]
    );
    for args in [&["cite", "one.md", "two.md"][..], &["cite", "--first"]] {
        let wrong = run(args, b"");
        assert_eq!(wrong.code, 2, "{args:?} {:?}", wrong.stderr);
        assert_eq!(wrong.stdout, "");
        assert_eq!(
            wrong.stderr.last().map(String::as_str),
            Some("bilbo: see 'bilbo cite --help'"),
            "{args:?}"
        );
    }
}

#[test]
fn the_text_is_the_passage_not_the_page() {
    let sandbox = Sandbox::kept("cite_passage");
    let crlf = sandbox.dir.join("garden notes/crlf.md");
    write(
        &crlf,
        b"the first line of the garden bed list\r\nthe second line of the compost heap rows\r\n",
    );
    let crlf_id = sandbox.keep(&crlf);
    let session = sandbox.id_of(&sandbox.session()).to_string();

    let cut = sandbox.run(&["read", &format!("{session}#r21"), "--budget", "256"]);
    let whole = sandbox.run(&["read", &format!("{session}#r21"), "--budget", "20000"]);
    let phrase = "row 060 of the seed log: sown, watered, thinned";
    assert!(!cut.stdout.contains(phrase), "{}", cut.stdout);
    assert!(whole.stdout.contains(phrase), "{}", whole.stdout);
    let cut_line = cut
        .stdout
        .lines()
        .find(|line| line.starts_with("cut: "))
        .expect("a cut line")
        .to_owned();
    let outline = sandbox.run(&["read", ID, "--outline"]);
    let path = printed(&outline, "The garden log > Watering > Tools");
    assert_eq!(path, "The garden log > Watering > Tools");

    let run = sandbox.cite(&format!(
        "bilbo:{crlf_id}#r1 \"the first line of the garden bed list\"\n\
         bilbo:{crlf_id}#r1 \"the first line of the garden bed list\\r\"\n\
         bilbo:{session}#r21 \"{phrase}\"\n\
         bilbo:{session}#r21 \"{cut_line}\"\n\
         bilbo:{ID} \"{path}\"\n"
    ));

    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        verdicts(&run),
        [
            "ok",
            "quote_missing",
            "ok",
            "quote_missing",
            "quote_missing"
        ]
    );
}

#[test]
fn the_stores_failures_exit_as_reads_do() {
    let sandbox = Sandbox::new("cite_store_failures");
    fs::create_dir_all(sandbox.dir.join("store/notes")).expect("a folder of bilbo 0.20");
    let draft = format!("See bilbo:{ID}\nbilbo:{ID}#r8-11 \"{LINE}\"\n");
    let older = sandbox.cite(&draft);
    let read = sandbox.run(&["read", ID]);

    assert_eq!(older.code, 2, "{:?}", older.stderr);
    assert_eq!(older.stdout, "");
    assert_eq!(read.code, 2, "{:?}", read.stderr);
    assert_eq!(older.stderr.len(), 2, "{:?}", older.stderr);
    assert_eq!(older.stderr[0], mention(1, ID));
    assert_eq!(older.stderr[1], read.stderr[0]);

    let bare = Sandbox::new("cite_store_missing");
    let run = bare.cite(&draft);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [
            mention(1, ID),
            format!("bilbo: no store at {}", bare.dir.join("store").display())
        ]
    );
}

#[test]
fn a_wait_that_ends_is_said_and_the_check_goes_on() {
    let sandbox = Sandbox::kept("cite_wait_ends");
    let layout = sandbox.layout();
    let held: Vec<fs::File> = ["store.lock", "store.writer"]
        .into_iter()
        .map(|name| {
            let file = fs::File::create(layout.state.join(name)).expect("a lock file");
            file.lock().expect("take the lock");
            file
        })
        .collect();
    let (sender, receiver) = mpsc::channel();
    let mut vars = sandbox.vars();
    vars.insert("BILBO_STORE_WAIT".to_owned(), OsString::from("5m"));
    let draft = format!("bilbo:{ID}#r8-11 \"{LINE}\"\n");
    let runner =
        thread::spawn(move || sandbox::run(vars, &["cite"], draft.as_bytes(), Some(sender)));

    assert_eq!(receiver.recv().expect("a waiting notice"), WAITING);
    for file in &held {
        file.unlock().expect("release the lock");
    }
    let finished = runner.join().expect("the run finishes");

    assert_eq!(finished.code, 0, "{:?}", finished.stderr);
    assert_eq!(
        finished.stdout,
        [
            row(1, "ok", &format!("{ID}#r8-11"), "#r10"),
            counts(1, 1, 0, 0)
        ]
        .concat()
    );
}

#[test]
fn a_later_failure_of_the_store_keeps_the_mentions_and_prints_no_row() {
    let sandbox = Sandbox::new("cite_later_failure");
    let first = sandbox.dir.join("garden notes/first.md");
    let second = sandbox.dir.join("garden notes/second.md");
    let one = "01JC5Q3V7XKM4P8R2T6W9YB0D1";
    let two = "01JC5Q3V7XKM4P8R2T6W9YB0D2";
    write(
        &first,
        format!("---\nid: {one}\n---\n\nthe first file holds its own words here\n").as_bytes(),
    );
    sandbox.keep(&first);
    stores::backdate(&sandbox.layout().state, 120);
    write(
        &second,
        format!("---\nid: {two}\n---\n\nthe second file holds other words here\n").as_bytes(),
    );
    sandbox.keep(&second);
    let layout = sandbox.layout();
    let segments: Vec<PathBuf> = fs::read_dir(&layout.root)
        .expect("the root")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "seg"))
        .collect();
    assert_eq!(segments.len(), 1, "{segments:?}");
    let mut bytes = fs::read(&segments[0]).expect("a segment");
    let last = bytes.len() - 1;
    bytes[last] ^= 0xff;
    fs::write(&segments[0], bytes).expect("damage the segment");
    assert_eq!(sandbox.run(&["read", one]).code, 0);
    let damaged = sandbox.run(&["read", two]);
    assert_eq!(damaged.code, 1, "{:?}", damaged.stderr);

    let draft = format!(
        "See bilbo:{one}\nbilbo:{one}#r5 \"the first file holds its own words here\"\n\
         bilbo:{two}#r5 \"the second file holds other words here\"\n"
    );
    let run = sandbox.cite(&draft);

    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr.len(), 2, "{:?}", run.stderr);
    assert_eq!(run.stderr[0], mention(1, one));
    assert_eq!(run.stderr[1], damaged.stderr[0]);
    assert_eq!(run.notices, Vec::<String>::new());
}
