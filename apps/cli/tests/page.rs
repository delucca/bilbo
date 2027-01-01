use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use bilbo_cli::console::env::{Env, Who};
use bilbo_cli::console::outcome::Failure;
use bilbo_cli::console::settings;
use bilbo_cli::console::view::View;
use bilbo_pages::held::{Record, Stem};

use crate::runner::{self, Run};
use crate::scratch;

const MAIN_HTML: &str = include_str!("../../../libs/pages/rust/fixtures/pages/main.html");
const MAIN_MD: &str = include_str!("../../../libs/pages/rust/fixtures/pages/main.md");
const COMPOST: &str = "https://example.org/garden/compost";
const FILE: &str = "# Compost\nLayer greens and browns.\nTurn it monthly.\nKeep it damp.\nWater it in dry weeks.\n";
const USAGE: [&str; 3] = [
    "bilbo: usage: bilbo remember <file|folder> | <url> | <file> --origin <origin>",
    "bilbo:        bilbo remember [<capture> --lines <ranges> | - | --edit]",
    "bilbo: see 'bilbo remember --help'",
];
const TITLE_WARNING: &str =
    "bilbo: no level-1 heading gives a title: the title is the origin; --title gives one";
const MOVED_WARNING: &str =
    "bilbo: the kept lines hold a level-1 heading, so every heading in them moved one level down";

fn tune(
    mut indexing: bilbo_cli::console::indexing::Indexing<'_>,
) -> bilbo_cli::console::indexing::Indexing<'_> {
    indexing.tokenizer = &runner::shared_tokenizer;
    indexing
}

struct Sandbox {
    dir: std::path::PathBuf,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Sandbox {
    fn new(test: &str) -> Sandbox {
        let dir = scratch::scratch_dir(test);
        runner::claim(&dir);
        for folder in ["home", "config", "saved"] {
            fs::create_dir_all(dir.join(folder)).expect("create scratch");
        }
        fs::write(dir.join("config/config.toml"), "").expect("an empty config file");
        Sandbox { dir }
    }

    fn vars(&self) -> HashMap<String, OsString> {
        let mut vars = scratch::vars(&self.dir);
        vars.insert("BILBO_SEARCH_WORKERS".to_owned(), OsString::from("2"));
        vars
    }

    fn config(&self, text: &str) {
        fs::write(self.dir.join("config/config.toml"), text).expect("a config file");
    }

    fn save(&self, name: &str, bytes: impl AsRef<[u8]>) -> String {
        let path = self.dir.join("saved").join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("folders");
        fs::write(&path, bytes).expect("a saved file");
        path.to_str().expect("UTF-8").to_owned()
    }

    fn run(&self, args: &[&str]) -> Run {
        let vars = self.vars();
        runner::bilbo_with(Rc::new(move |name| vars.get(name).cloned()), args, &tune)
    }

    fn run_os(&self, args: &[OsString]) -> Run {
        let vars = self.vars();
        let mut env = Env {
            terminal: None,
            var: Rc::new(move |name| vars.get(name).cloned()),
            stdin: Box::new(io::empty()),
            who: Who::Nobody,
            program: None,
            notice: Box::new(|_| {}),
        };
        let argv: Vec<OsString> = std::iter::once(OsString::from("bilbo"))
            .chain(args.iter().cloned())
            .collect();
        let settings = settings::load(
            &*env.var,
            &|path| fs::read(path),
            &bilbo_cli::kind_keys(),
            &bilbo_cli::provider_keys(),
        )
        .map_err(Failure::from);
        let Err(failure) =
            bilbo_cli::run_tuned(&bilbo_cli::bilbo(), &argv, &mut env, settings, &tune)
        else {
            panic!("a usage error");
        };
        Run {
            code: failure.exit_code(),
            stdout: String::new(),
            stderr: failure.stderr_lines(&View::PLAIN),
        }
    }

    fn person(&self, args: &[&str]) -> String {
        let vars = self.vars();
        let mut env = Env {
            terminal: None,
            var: Rc::new(move |name| vars.get(name).cloned()),
            stdin: Box::new(io::empty()),
            who: Who::Nobody,
            program: None,
            notice: Box::new(|_| {}),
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
        bilbo_cli::run_tuned(&bilbo_cli::bilbo(), &argv, &mut env, settings, &tune)
            .expect("an outcome")
            .stdout(&View::HUMAN)
    }

    fn keep(&self, name: &str, bytes: &str, extra: &[&str]) -> (String, Run) {
        let path = self.save(name, bytes);
        let mut args = vec!["remember", path.as_str(), "--origin", COMPOST];
        args.extend_from_slice(extra);
        let run = self.run(&args);
        (kept_id(&run), run)
    }

    fn entry(&self, id: &str) -> Vec<String> {
        let overview = self.run(&["read", id]);
        assert_eq!(overview.code, 0, "{:?}", overview.stderr);
        let last = overview
            .stdout
            .lines()
            .find_map(|line| line.strip_prefix("records: "))
            .expect("a records line");
        let page = self.run(&["read", &format!("{id}#r1-{last}")]);
        assert_eq!(page.code, 0, "{:?}", page.stderr);
        text_of(&page.stdout)
    }

    fn nothing_made(&self) {
        for folder in ["store", "state", "cache"] {
            assert!(!self.dir.join(folder).exists(), "{folder} was made");
        }
    }
}

fn kept_id(run: &Run) -> String {
    run.stderr
        .iter()
        .find_map(|line| {
            let (_, id) = line.split_once(" as ")?;
            Some(id.split(' ').next()?.to_owned())
        })
        .unwrap_or_default()
}

fn text_of(page: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for line in page.lines() {
        if line.starts_with("end: ") {
            break;
        }
        let rest = line.strip_prefix("#r").and_then(|rest| {
            let (range, text) = rest.split_once(' ')?;
            range
                .chars()
                .all(|c| c.is_ascii_digit() || c == '-')
                .then_some(text)
        });
        lines.push(rest.unwrap_or(line).to_owned());
    }
    lines
}

fn counts(new: u8, appended: u8, generation: u8, unchanged: u8, refused: u8) -> String {
    format!(
        "new {new}, appended {appended}, new generation {generation}, unchanged {unchanged}, refused {refused}"
    )
}

fn front(id: &str, origin: &str, digest: &str) -> Vec<String> {
    vec![
        "---".to_owned(),
        format!("id: {id}"),
        format!("fetched: {}", bilbo_entries::day::utc(SystemTime::now())),
        format!("origin: \"url: {origin}\""),
        digest.to_owned(),
        "capture: external".to_owned(),
        "---".to_owned(),
    ]
}

fn without_digest(mut lines: Vec<String>) -> (Vec<String>, String) {
    let digest = lines.remove(4);
    assert!(
        digest.strip_prefix("digest: sha256:").is_some_and(
            |hex| hex.len() == 64 && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
        ),
        "{digest}"
    );
    (lines, digest)
}

fn today() -> String {
    bilbo_entries::day::utc(SystemTime::now())
}

fn expected_front(
    id: &str,
    origin: &str,
    mut lines: Vec<String>,
    days: &[String; 2],
) -> Vec<String> {
    let (rest, digest) = without_digest(std::mem::take(&mut lines));
    let mut want = front(id, origin, &digest);
    want.remove(4);
    let day = rest[2].clone();
    assert!(
        days.iter().any(|known| day == format!("fetched: {known}")),
        "{day}"
    );
    want[2] = day;
    assert_eq!(rest[..6], want[..6]);
    rest
}

#[test]
fn a_saved_markdown_file_with_an_origin_is_kept_as_a_page_and_read_back_byte_for_byte() {
    let sandbox = Sandbox::new("page_markdown");
    let before = today();
    let (id, run) = sandbox.keep("compost.md", FILE, &[]);
    let days = [before, today()];
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(run.stderr, [format!("bilbo: kept {COMPOST} as {id}")]);
    assert_eq!(
        run.stdout.lines().next(),
        Some(counts(1, 0, 0, 0, 0).as_str())
    );
    assert!(run.stdout.contains("records 13, "), "{}", run.stdout);
    let read = sandbox.run(&["read", &id]);
    assert!(read.stdout.contains("kind: markdown\n"), "{}", read.stdout);
    assert!(
        read.stdout
            .contains(&format!("label: url:{COMPOST} (capture)\n")),
        "{}",
        read.stdout
    );
    let lines = sandbox.entry(&id);
    let rest = expected_front(&id, COMPOST, lines, &days);
    assert_eq!(
        rest[6..],
        [
            "# Compost",
            "",
            "Layer greens and browns.",
            "Turn it monthly.",
            "Keep it damp.",
            "Water it in dry weeks."
        ]
    );
    assert_eq!(rest.len(), 12);
}

#[test]
fn a_saved_html_file_is_converted_and_says_capture_external() {
    let sandbox = Sandbox::new("page_html");
    let path = sandbox.save("main.html", MAIN_HTML);
    let origin = "https://example.org/manifest";
    let before = today();
    let run = sandbox.run(&["remember", &path, "--origin", origin]);
    let days = [before, today()];
    let id = kept_id(&run);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [
            MOVED_WARNING.to_owned(),
            format!("bilbo: kept {origin} as {id}")
        ]
    );
    assert_eq!(
        run.stdout.lines().next(),
        Some(counts(1, 0, 0, 0, 0).as_str())
    );
    assert!(run.stdout.contains("records 29, "), "{}", run.stdout);
    let lines = sandbox.entry(&id);
    let mut rest = expected_front(&id, origin, lines, &days);
    let body = rest.split_off(6);
    assert!(
        !rest.iter().any(|line| line.starts_with("kept:")),
        "{rest:?}"
    );
    let source: Vec<&str> = MAIN_MD.lines().collect();
    let mut want = vec!["# The Manifest".to_owned(), String::new()];
    for (index, line) in source.iter().enumerate() {
        let number = index + 1;
        if number == 13 {
            continue;
        }
        want.push(match *line {
            heading if heading.starts_with('#') => format!("#{heading}"),
            plain => plain.to_owned(),
        });
    }
    assert_eq!(body, want);
}

#[test]
fn the_same_origin_again_is_unchanged_and_a_changed_text_is_a_new_generation() {
    let sandbox = Sandbox::new("page_again");
    let (id, first) = sandbox.keep("compost.md", FILE, &[]);
    assert_eq!(first.code, 0, "{:?}", first.stderr);
    let before = sandbox.entry(&id);
    let same = sandbox.keep("compost.md", FILE, &[]).1;
    assert_eq!(same.code, 0, "{:?}", same.stderr);
    assert_eq!(
        same.stderr,
        [format!(
            "bilbo: {COMPOST} is already kept as {id}: its text is the same"
        )]
    );
    assert_eq!(
        same.stdout.lines().next(),
        Some(counts(0, 0, 0, 1, 0).as_str())
    );
    assert_eq!(sandbox.entry(&id), before);

    let changed = FILE.replace("monthly", "weekly");
    let run = sandbox.keep("compost.md", &changed, &[]).1;
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: kept {COMPOST} as {id} again: its text changed; bilbo read {id}#g1 prints the outline of what it held"
        )]
    );
    assert_eq!(
        run.stdout.lines().next(),
        Some(counts(0, 0, 1, 0, 0).as_str())
    );
    let first_text = sandbox.run(&["read", &format!("{id}#g1:r1-13")]);
    assert!(
        first_text.stdout.contains("Turn it monthly."),
        "{}",
        first_text.stdout
    );
    let newest = sandbox.run(&["read", &format!("{id}#r1-13")]);
    assert!(
        newest.stdout.contains("Turn it weekly."),
        "{}",
        newest.stdout
    );
    assert!(!newest.stdout.contains("monthly"), "{}", newest.stdout);
    assert!(
        !first_text.stdout.contains("weekly"),
        "{}",
        first_text.stdout
    );
    let older = sandbox.run(&["read", &format!("{id}#g1")]);
    assert_eq!(older.code, 0, "{:?}", older.stderr);
    assert!(
        older.stdout.contains("generation: 1 of 2\n"),
        "{}",
        older.stdout
    );
    assert!(older.stdout.contains("of 13 records"), "{}", older.stdout);
}

#[test]
fn a_forgotten_page_is_taken_back_by_its_origin() {
    let sandbox = Sandbox::new("page_forgotten");
    let (id, first) = sandbox.keep("compost.md", FILE, &[]);
    assert_eq!(first.code, 0, "{:?}", first.stderr);
    let forgotten = sandbox.run(&["forget", &id]);
    assert_eq!(forgotten.code, 0, "{:?}", forgotten.stderr);
    let run = sandbox.keep("compost.md", FILE, &[]).1;
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: kept {COMPOST} again: its entry {id} was forgotten"
        )]
    );
    assert_eq!(
        run.stdout.lines().next(),
        Some(counts(0, 1, 0, 0, 0).as_str())
    );
    let read = sandbox.run(&["read", &id]);
    assert!(
        read.stdout
            .contains(&format!("label: url:{COMPOST} (capture)\n")),
        "{}",
        read.stdout
    );
}

#[test]
fn a_pages_tags_stand_and_recall_in_the_tag_finds_it() {
    let sandbox = Sandbox::new("page_tags");
    let (id, run) = sandbox.keep("compost.md", FILE, &["--tag", "garden"]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [
            format!("bilbo: kept {COMPOST} as {id}"),
            "bilbo: tagged 1 entry".to_owned(),
            "bilbo: tag:garden is new".to_owned()
        ]
    );
    let found = sandbox.run(&["recall", "--in", "tag:garden", "greens"]);
    assert_eq!(found.code, 0, "{:?}", found.stderr);
    assert!(
        found.stderr.contains(&"bilbo: searched 1 entry".to_owned()),
        "{:?}",
        found.stderr
    );
    let short = &id[id.len() - 10..];
    let header = found.stdout.lines().next().expect("a header");
    let fields: Vec<&str> = header.split('\t').collect();
    assert!(fields[0].starts_with(&format!("=== {short}#r")), "{header}");
    assert_eq!(fields[2..], [format!("url:{COMPOST}")]);
}

fn usage_after(reason: &str) -> Vec<String> {
    std::iter::once(reason)
        .chain(USAGE)
        .map(str::to_owned)
        .collect()
}

#[test]
fn each_command_line_has_one_error_and_opens_nothing() {
    let sandbox = Sandbox::new("page_forms");
    let file = sandbox.save("compost.md", FILE);
    let file = file.as_str();
    let bad = "Bad Tag";
    let cases: Vec<(Vec<&str>, String)> = vec![
        (
            vec!["-", "--title="],
            "bilbo: --title needs a value".into(),
        ),
        (
            vec![file, "--origin", "ftp://x", "--follow"],
            "bilbo: --follow does not stand with a page: a follow is a file or folder".into(),
        ),
        (
            vec![file, "--origin", "ftp://x", "--kind", "markdown"],
            "bilbo: --kind does not stand with a page: a page is kept as markdown".into(),
        ),
        (
            vec![file, "--origin", "doc:x", "--kind", "markdown", "--title", " "],
            "bilbo: --kind does not stand with a page: a page is kept as markdown".into(),
        ),
        (
            vec![file, "--origin", "doc:x", "--follow", "--title", " "],
            "bilbo: --follow does not stand with a page: a follow is a file or folder".into(),
        ),
        (
            vec![file, "--origin", "doc:x", "--title", " ", "--tag", bad],
            "bilbo: --title must be one line that is not blank, with no control character".into(),
        ),
        (vec!["--origin", "doc:x"], "bilbo: --origin needs a target".into()),
        (vec!["--columns"], "bilbo: --columns needs a target".into()),
        (
            vec!["--columns", "--title", "x"],
            "bilbo: --title needs a target".into(),
        ),
        (
            vec!["-", "--origin", "doc:x"],
            "bilbo: --origin does not stand with a note: a note is no page".into(),
        ),
        (
            vec!["-", "--columns", "--title", "x"],
            "bilbo: --title does not stand with a note: a note is no page".into(),
        ),
        (
            vec!["--edit", "--columns"],
            "bilbo: --columns does not stand with a note: a note is no page".into(),
        ),
        (
            vec!["-", "--kind", "markdown", "--origin", "doc:x"],
            "bilbo: --kind does not stand with a note: its kind is note".into(),
        ),
        (
            vec![file, "--origin", "doc:x", "--kind", "markdown"],
            "bilbo: --kind does not stand with a page: a page is kept as markdown".into(),
        ),
        (
            vec![file, "--origin", "doc:x", "--follow", "--kind", "markdown"],
            "bilbo: --kind does not stand with a page: a page is kept as markdown".into(),
        ),
        (
            vec![file, "--origin", "doc:x", "--follow"],
            "bilbo: --follow does not stand with a page: a follow is a file or folder".into(),
        ),
        (
            vec![file, "--origin", "doc:x", "--kind", "markdown", "--tag", bad],
            "bilbo: --kind does not stand with a page: a page is kept as markdown".into(),
        ),
        (
            vec![file, "--origin", "doc:x", "--follow", "--tag", bad],
            "bilbo: --follow does not stand with a page: a follow is a file or folder".into(),
        ),
        (
            vec![file, "--origin", "doc:x", "--look", "--tag", bad],
            "bilbo: --tag does not stand with --look: a look keeps nothing".into(),
        ),
        (
            vec![file, "--title", "x"],
            "bilbo: --title needs a URL, or a file with --origin".into(),
        ),
        (
            vec![file, "--columns", "--title", "x"],
            "bilbo: --title needs a URL, or a file with --origin".into(),
        ),
        (
            vec![file, "--columns"],
            "bilbo: --columns needs a URL, or a file with --origin".into(),
        ),
        (
            vec![file, "--origin", "ftp://x"],
            "bilbo: --origin 'ftp://x' is neither an http or https URL nor doc:<name>".into(),
        ),
        (
            vec![file, "--origin", "https://"],
            "bilbo: the URL 'https://' names no host".into(),
        ),
        (
            vec![file, "--origin", "https://me@example.org/a"],
            "bilbo: the URL 'https://me@example.org/a' holds a user name or a password: give it without them".into(),
        ),
        (
            vec![file, "--origin", "https://example.org/a#top"],
            "bilbo: the URL 'https://example.org/a#top' holds the fragment '#top': give the page's URL without it".into(),
        ),
        (
            vec![file, "--origin", "https://example.org/a b"],
            "bilbo: the URL 'https://example.org/a b' holds white space, a control character, '\"' or '\\'".into(),
        ),
        (
            vec![file, "--origin", "doc:"],
            "bilbo: --origin 'doc:' needs a name of one line with no '\"' and no '\\'".into(),
        ),
        (
            vec![file, "--origin", "doc:a\"b"],
            "bilbo: --origin 'doc:a\"b' needs a name of one line with no '\"' and no '\\'".into(),
        ),
        (
            vec![file, "--origin", "doc:x", "--title", "  "],
            "bilbo: --title must be one line that is not blank, with no control character".into(),
        ),
        (
            vec![file, "--origin", "doc:x", "--title", "a\tb"],
            "bilbo: --title must be one line that is not blank, with no control character".into(),
        ),
        (
            vec![file, "--origin", "ftp://x", "--title", " "],
            "bilbo: --origin 'ftp://x' is neither an http or https URL nor doc:<name>".into(),
        ),
        (
            vec![file, "--origin", "ftp://x", "--tag", bad],
            "bilbo: --origin 'ftp://x' is neither an http or https URL nor doc:<name>".into(),
        ),
    ];
    for (args, reason) in &cases {
        let mut argv = vec!["remember"];
        argv.extend_from_slice(args);
        let run = sandbox.run(&argv);
        assert_eq!(run.code, 2, "{args:?}: {:?}", run.stderr);
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, usage_after(reason), "{args:?}");
        sandbox.nothing_made();
    }
    let tag = sandbox.run(&["remember", file, "--origin", "doc:x", "--tag", bad]);
    assert_eq!(tag.code, 2, "{:?}", tag.stderr);
    assert!(
        tag.stderr[0].starts_with("bilbo: --tag 'Bad Tag' is not a tag: "),
        "{:?}",
        tag.stderr
    );
    let follow = sandbox.run(&["remember", file, "--follow", "--tag", "x"]);
    assert_eq!(
        follow.stderr[0],
        "bilbo: --tag does not stand with --follow: a follow keeps no tag"
    );
    sandbox.nothing_made();
}

#[test]
fn one_file_no_kind_claims_is_told_of_origin_and_a_folder_is_not() {
    let sandbox = Sandbox::new("page_needs_origin");
    let file = sandbox.save("beds.html", MAIN_HTML);
    let zeros = "new 0, appended 0, new generation 0, unchanged 0, refused 0\nrecords 0, raw bytes 0, stored bytes 0\n";
    let run = sandbox.run(&["remember", &file]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [
            format!("bilbo: nothing to keep: no kind claims a file under {file}"),
            "bilbo: a saved page needs its origin: --origin <url> or --origin doc:<name>"
                .to_owned()
        ]
    );
    assert_eq!(run.stdout, zeros);
    let folder = sandbox.dir.join("saved");
    let folder = folder.to_str().expect("UTF-8");
    let run = sandbox.run(&["remember", folder]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: nothing to keep: no kind claims a file under {folder}"
        )]
    );
    assert_eq!(run.stdout, zeros);
    let run = sandbox.run(&["remember", &file, "--kind", "markdown"]);
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: nothing to keep: markdown claims no file under {file}"
        )]
    );
}

#[test]
fn a_page_with_no_level_1_heading_is_titled_by_its_origin_and_warns() {
    let sandbox = Sandbox::new("page_untitled");
    let origin = "https://example.org/plain";
    let path = sandbox.save("plain.txt", "Just words.\nMore words.\n");
    let args = ["remember", &path, "--origin", origin];
    let run = sandbox.run(&args);
    let id = kept_id(&run);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [
            TITLE_WARNING.to_owned(),
            format!("bilbo: kept {origin} as {id}")
        ]
    );
    let lines = sandbox.entry(&id);
    assert_eq!(
        lines[7..],
        [
            format!("# {origin}"),
            String::new(),
            "Just words.".into(),
            "More words.".into()
        ]
    );
    let again = sandbox.person(&["remember", &path, "--origin", origin]);
    assert!(again.starts_with("\u{1b}[33m▲\u{1b}[39m  "), "{again:?}");
    let clean = Sandbox::new("page_untitled_clean");
    let path = clean.save("compost.md", FILE);
    let calm = clean.person(&["remember", &path, "--origin", COMPOST]);
    assert!(calm.starts_with("\u{1b}[32m◆\u{1b}[39m  "), "{calm:?}");
}

#[test]
fn a_title_given_wins_and_the_pages_own_heading_moves_down_with_a_warning() {
    let sandbox = Sandbox::new("page_title");
    let (id, run) = sandbox.keep("compost.md", FILE, &["--title", "Raised beds"]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [
            MOVED_WARNING.to_owned(),
            format!("bilbo: kept {COMPOST} as {id}")
        ]
    );
    let lines = sandbox.entry(&id);
    assert_eq!(
        lines[7..],
        [
            "# Raised beds",
            "",
            "## Compost",
            "Layer greens and browns.",
            "Turn it monthly.",
            "Keep it damp.",
            "Water it in dry weeks."
        ]
    );
}

fn refusal(sandbox: &Sandbox, name: &str, bytes: &[u8], reason: &str) {
    let path = sandbox.save(name, bytes);
    let run = sandbox.run(&["remember", &path, "--origin", COMPOST]);
    assert_eq!(run.code, 1, "{name}: {:?}", run.stderr);
    assert_eq!(
        run.stdout,
        format!(
            "{}\nrecords 0, raw bytes 0, stored bytes 0\n",
            counts(0, 0, 0, 0, 1)
        ),
        "{name}"
    );
    assert_eq!(
        run.stderr,
        [format!("bilbo: refused {COMPOST}: {reason}")],
        "{name}"
    );
}

#[test]
fn a_refusal_prints_the_two_lines_with_refused_1() {
    let sandbox = Sandbox::new("page_refused");
    refusal(&sandbox, "bytes.txt", b"ok \xff\n", "not UTF-8 (byte 3)");
    refusal(
        &sandbox,
        "blank.txt",
        b"  \n\t\n",
        "it holds only white space",
    );
    sandbox.config("pages.size = \"1 KiB\"\n");
    let over = format!("{}\n", "a".repeat(1024));
    refusal(
        &sandbox,
        "over.txt",
        over.as_bytes(),
        "it is over pages.size (1 KiB)",
    );
    let exact = format!("{}\n", "a".repeat(1023));
    let (id, run) = sandbox.keep("exact.txt", &exact, &[]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert!(!id.is_empty());

    let deep = |count: usize| format!("{}x{}", "<div>".repeat(count), "</div>".repeat(count));
    let nested = Sandbox::new("page_refused_depth");
    nested.config("pages.html.depth = 8\n");
    refusal(
        &nested,
        "deep.html",
        deep(7).as_bytes(),
        "its elements nest deeper than pages.html.depth (8)",
    );
    let (kept, run) = nested.keep("shallow.html", &deep(6), &[]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert!(!kept.is_empty());
    let default = Sandbox::new("page_refused_default_depth");
    let (kept, run) = default.keep("deep.html", &deep(7), &[]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert!(!kept.is_empty());
}

#[test]
fn the_sections_bilbo_read_outlines_are_the_headings_the_capture_holds() {
    let sandbox = Sandbox::new("page_outline");
    let text = "# One\na line of text\n# Two\na line of text\n## Three\n```\n# Four\n```\n";
    let (id, run) = sandbox.keep("sections.txt", text, &[]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    let lines = sandbox.entry(&id);
    assert_eq!(
        lines[7..],
        [
            "# One",
            "",
            "a line of text",
            "## Two",
            "a line of text",
            "### Three",
            "```",
            "# Four",
            "```"
        ]
    );
    let outline = sandbox.run(&["read", &id]);
    assert_eq!(outline.code, 0, "{:?}", outline.stderr);
    let sections: Vec<&str> = outline
        .stdout
        .lines()
        .filter(|line| line.starts_with("#r"))
        .collect();
    assert_eq!(
        sections,
        [
            "#r1-7 frontmatter",
            "#r8-10 One",
            "#r11-12 One > Two",
            "#r13-16 One > Two > Three"
        ]
    );
    let fenced = sandbox.run(&["read", &format!("{id}#r15")]);
    assert!(fenced.stdout.contains("# Four"), "{}", fenced.stdout);
}

fn plant_pair(
    looks: &std::path::Path,
    origin: &str,
    text: &str,
    looked: u64,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let origin = bilbo_pages::origin::Origin::parse(origin).expect("an origin");
    let stem = Stem::of(&origin, text.as_bytes());
    let record = Record {
        label: origin.label(),
        digest: format!("sha256:{}", bilbo_pages::hash::sha256(text.as_bytes())),
        looked,
        external: true,
        file: String::new(),
        read_as: bilbo_pages::media::ReadAs::Text,
        extractor: String::new(),
        title: Some(1),
    };
    let record_text = record.text().expect("a record");
    fs::create_dir_all(looks).expect("a looks folder");
    fs::set_permissions(looks, fs::Permissions::from_mode(0o700)).expect("a mode");
    let (capture, held) = (
        looks.join(stem.capture_name()),
        looks.join(stem.record_name()),
    );
    for (file, bytes) in [(&capture, text), (&held, record_text.as_str())] {
        fs::write(file, bytes).expect("a planted file");
        fs::set_permissions(file, fs::Permissions::from_mode(0o600)).expect("a mode");
    }
    (capture, held)
}

#[test]
fn a_state_folder_inside_the_root_is_the_config_error_it_is_today() {
    let sandbox = Sandbox::new("page_state_inside");
    let path = sandbox.save("compost.md", FILE);
    let mut vars = sandbox.vars();
    let root = sandbox.dir.join("store");
    vars.insert("BILBO_HOME".to_owned(), root.clone().into_os_string());
    vars.insert(
        "XDG_STATE_HOME".to_owned(),
        root.join("state").into_os_string(),
    );
    let refused = format!(
        "bilbo: the state folder {}/state/bilbo is inside the store root {}, which holds only segments; set paths.state to a folder outside the root",
        root.display(),
        root.display()
    );
    let run = |vars: &HashMap<String, OsString>, args: &[&str]| {
        let vars = vars.clone();
        runner::bilbo_with(Rc::new(move |name| vars.get(name).cloned()), args, &tune)
    };
    let first = run(&vars, &["remember", &path, "--origin", COMPOST]);
    assert_eq!(first.code, 2, "{:?}", first.stderr);
    assert_eq!(first.stdout, "");
    assert_eq!(first.stderr, std::slice::from_ref(&refused));
    assert!(!root.exists());

    let looks = root.join("state/bilbo/.looks");
    let (capture, record) = plant_pair(&looks, "doc:Old", "# Old\nsome text\n", 1_000_000_000);
    let named = capture.to_str().expect("UTF-8");
    for args in [
        vec!["remember", path.as_str(), "--origin", COMPOST],
        vec!["remember", named, "--lines", "1-2"],
        vec!["remember", named],
    ] {
        let ran = run(&vars, &args);
        assert_eq!(ran.code, 2, "{args:?}: {:?}", ran.stderr);
        assert_eq!(ran.stdout, "");
        assert_eq!(ran.stderr, std::slice::from_ref(&refused), "{args:?}");
        assert!(capture.exists() && record.exists(), "{args:?}");
        assert!(!looks.join(".lock").exists(), "{args:?}");
    }
}

#[test]
fn a_refusal_under_the_lock_prints_the_counts_with_refused_1() {
    let sandbox = Sandbox::new("page_lock_refusal");
    sandbox.config("tag.cap = 1\n");
    let (_, run) = sandbox.keep("compost.md", FILE, &["--tag", "a", "--tag", "b"]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        run.stdout,
        format!(
            "{}\nrecords 0, raw bytes 0, stored bytes 0\n",
            counts(0, 0, 0, 0, 1)
        )
    );
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: refused {COMPOST}: its entry would carry more than tag.cap tags (1)"
        )]
    );
    let plain = Sandbox::new("page_lock_refusal_line");
    let opaque = format!("# Beds\n{}\"{}\"\n", "x\n".repeat(8), "Zm9v".repeat(75));
    let (_, run) = plain.keep("beds.md", &opaque, &[]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: refused {COMPOST}: the store would keep only a placeholder for line 18 of its text, which it takes for encoded data"
        )]
    );
    assert_eq!(
        run.stdout,
        format!(
            "{}\nrecords 0, raw bytes 0, stored bytes 0\n",
            counts(0, 0, 0, 0, 1)
        )
    );
}

#[test]
fn a_page_kept_whose_close_fails_exits_1_with_its_counts() {
    let sandbox = Sandbox::new("page_close_fails");
    let folder = sandbox.dir.join("cache/bilbo/index");
    fs::create_dir_all(folder.join("models")).expect("a folder of someone else's");
    let origin = "https://example.org/garden/tomato";
    let path = sandbox.save("tomato.md", "# Tomato\nStake them early.\n");
    let run = sandbox.run(&["remember", &path, "--origin", origin]);
    let id = kept_id(&run);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    let mut lines = run.stdout.lines();
    assert_eq!(lines.next(), Some(counts(1, 0, 0, 0, 0).as_str()));
    let body = "# Tomato\n\nStake them early.\n";
    let text = format!(
        "---\nid: {id}\nfetched: {}\norigin: \"url: {origin}\"\ndigest: sha256:{}\ncapture: external\n---\n{body}",
        today(),
        bilbo_pages::hash::sha256(body.as_bytes())
    );
    let second = lines.next().expect("the second line");
    let stored = second
        .strip_prefix(&format!(
            "records 10, raw bytes {}, stored bytes ",
            text.len()
        ))
        .expect("the records and the raw bytes");
    assert!(
        stored.parse::<u64>().is_ok_and(|bytes| bytes > 0),
        "{second}"
    );
    assert_eq!(lines.next(), None);
    assert_eq!(run.stdout, format!("{}\n{second}\n", counts(1, 0, 0, 0, 0)));
    assert_eq!(
        run.stderr,
        [
            format!("bilbo: kept {origin} as {id}"),
            format!(
                "bilbo: the search index was not updated: {} holds files that are not bilbo's index; bilbo will not touch it",
                folder.display()
            )
        ]
    );
}

#[test]
fn a_value_from_outside_never_ends_a_line() {
    let sandbox = Sandbox::new("page_outside");
    let missing = sandbox.dir.join("saved/a\nb.md");
    let missing = missing.to_str().expect("UTF-8");
    let run = sandbox.run(&["remember", missing, "--origin", COMPOST]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: cannot read {}/saved/a\\nb.md: no such file or folder",
            sandbox.dir.display()
        )]
    );

    let origin = "https://example.org/tab";
    let path = sandbox.save("tab.md", "# A\tB\nbody\n");
    let run = sandbox.run(&["remember", &path, "--origin", origin]);
    let id = kept_id(&run);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [
            TITLE_WARNING.to_owned(),
            MOVED_WARNING.to_owned(),
            format!("bilbo: kept {origin} as {id}")
        ]
    );
    assert_eq!(sandbox.entry(&id)[7], format!("# {origin}"));

    let origin = "https://example.org/marks";
    let marks = "\u{feff}\u{feff}# Beds\nText\n";
    let path = sandbox.save("marks.md", marks);
    let run = sandbox.run(&["remember", &path, "--origin", origin]);
    let id = kept_id(&run);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    let lines = sandbox.entry(&id);
    assert_eq!(
        lines[7..],
        [
            format!("# {origin}"),
            String::new(),
            "\u{feff}# Beds".into(),
            "Text".into()
        ]
    );
}

#[test]
fn a_pass_over_a_follow_withdraws_no_page() {
    let sandbox = Sandbox::new("page_follow_pass");
    let folder = sandbox.dir.join("saved");
    let folder_text = folder.to_str().expect("UTF-8").to_owned();
    sandbox.config(&format!(
        "[[follow]]\npath = \"{folder_text}\"\nkind = \"markdown\"\n"
    ));
    let a = sandbox.save("a.md", "# A\nfirst\n");
    let b = sandbox.save("b.md", "# B\nsecond\n");
    for file in [&a, &b] {
        let at = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(file)
            .expect("open")
            .set_modified(at)
            .expect("backdate");
    }
    let first = sandbox.run(&["remember", &folder_text]);
    assert_eq!(first.code, 0, "{:?}", first.stderr);
    let origin = format!("https://example.org{folder_text}/x.md");
    let kept = sandbox.run(&["remember", &a, "--origin", &origin]);
    assert_eq!(kept.code, 0, "{:?}", kept.stderr);
    let id = kept_id(&kept);
    let before = sandbox.run(&["read", &id]);
    fs::remove_file(&b).expect("remove b.md");
    let pass = sandbox.run(&["refresh"]);
    assert_eq!(pass.code, 0, "{:?}", pass.stderr);
    assert!(
        pass.stderr
            .iter()
            .any(|line| line.contains("withdrew") && line.contains("b.md")),
        "{:?}",
        pass.stderr
    );
    assert!(
        pass.stderr
            .iter()
            .all(|line| !line.contains("a.md") && !line.contains("example.org")),
        "{:?}",
        pass.stderr
    );
    let after = sandbox.run(&["read", &id]);
    assert_eq!(after.stdout, before.stdout);
}

#[test]
fn a_uuid_in_a_pages_url_names_no_session() {
    let sandbox = Sandbox::new("page_uuid");
    let uuid = "8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b";
    let origin = format!("https://example.org/garden/{uuid}.jsonl");
    let path = sandbox.save("session.md", FILE);
    let kept = sandbox.run(&["remember", &path, "--origin", &origin]);
    assert_eq!(kept.code, 0, "{:?}", kept.stderr);
    let other = "5c3a9e1f-0b7d-4c2e-9a41-7f2d8e6b1c03";
    for (asked, control) in [(uuid, other), (&uuid[..8], &other[..8])] {
        let got = sandbox.run(&["read", asked]);
        let want = sandbox.run(&["read", control]);
        assert_eq!(got.code, want.code, "{asked}");
        assert_eq!(got.stdout, want.stdout, "{asked}");
        let said: Vec<String> = got
            .stderr
            .iter()
            .map(|line| line.replace(asked, "U"))
            .collect();
        let wanted: Vec<String> = want
            .stderr
            .iter()
            .map(|line| line.replace(control, "U"))
            .collect();
        assert_eq!(said, wanted, "{asked}");
    }
}

const MANIFEST: &str = "https://example.org/manifest";

impl Sandbox {
    fn state(&self) -> std::path::PathBuf {
        self.dir.join("state/bilbo")
    }

    fn looks(&self) -> std::path::PathBuf {
        self.state().join(".looks")
    }

    fn run_with(&self, args: &[&str], extra: &[(&str, std::path::PathBuf)]) -> Run {
        let mut vars = self.vars();
        for (name, value) in extra {
            vars.insert((*name).to_owned(), value.clone().into_os_string());
        }
        runner::bilbo_with(Rc::new(move |name| vars.get(name).cloned()), args, &tune)
    }

    fn look(&self, path: &str) -> Run {
        self.run(&["remember", path, "--origin", MANIFEST, "--look"])
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.looks())
            .expect("the looks folder")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }
}

fn mode(path: &std::path::Path) -> u32 {
    fs::metadata(path).expect("a file").permissions().mode() & 0o7777
}

fn capture_of(run: &Run) -> std::path::PathBuf {
    let line = run
        .stdout
        .lines()
        .find_map(|line| line.strip_prefix("capture: "))
        .unwrap_or_else(|| panic!("no capture line in {}", run.stdout));
    std::path::PathBuf::from(line)
}

fn record_of(capture: &std::path::Path) -> std::path::PathBuf {
    capture.with_extension("look")
}

fn old(path: &std::path::Path, seconds: u64) {
    fs::File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(SystemTime::now() - Duration::from_secs(seconds))
        .expect("backdate");
}

#[test]
fn a_look_whose_record_would_be_over_the_size_holds_nothing() {
    let sandbox = Sandbox::new("look_record_size");
    sandbox.config("pages.size = \"1 KiB\"\n");
    let saved = sandbox.save("note.txt", "# Soil\n\nWater it in dry weeks.\n");
    let origin = format!("doc:{}", "a".repeat(1_100));
    let run = sandbox.run(&["remember", &saved, "--origin", &origin, "--look"]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: cannot hold the look in {}: its record would be over pages.size (1 KiB)",
            sandbox.looks().display()
        )]
    );
    assert!(
        sandbox
            .names()
            .iter()
            .all(|name| !name.ends_with(".capture") && !name.ends_with(".look"))
    );
}

const STEM_OF_THE_MANIFEST: &str =
    "3733ee91ca9b9b0559a44dbcbd7b757e-c80e3af5c6d61b19aefd236ee1c2e875";
const DIGEST_OF_MAIN_MD: &str = "c80e3af5c6d61b19aefd236ee1c2e8755a7d99cec5b8a32b70276b6f796e626b";

#[test]
fn a_look_prints_the_four_facts_holds_the_pair_and_makes_no_store() {
    let sandbox = Sandbox::new("look_facts");
    let path = sandbox.save("main.html", MAIN_HTML);
    let run = sandbox.look(&path);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        ["bilbo: navigation suspect: lines 3-11, 9 lines of links only"]
    );
    let capture = capture_of(&run);
    assert_eq!(
        run.stdout,
        format!(
            "capture: {}\nread as: html\ntitle: The Manifest\nlines: 14-19 of 21\n",
            capture.display()
        )
    );
    assert!(!sandbox.dir.join("store").exists());
    assert_eq!(mode(&sandbox.looks()), 0o700);
    let name = capture
        .file_name()
        .expect("a name")
        .to_string_lossy()
        .into_owned();
    let record = name.replace(".capture", ".look");
    assert_eq!(
        sandbox.names(),
        [
            ".lock".to_owned(),
            format!("{STEM_OF_THE_MANIFEST}.capture"),
            format!("{STEM_OF_THE_MANIFEST}.look")
        ]
    );
    for held in sandbox.names() {
        assert_eq!(mode(&sandbox.looks().join(held)), 0o600);
    }
    assert_eq!(fs::read_to_string(&capture).expect("the capture"), MAIN_MD);
    let text = fs::read_to_string(sandbox.looks().join(record)).expect("the record");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 9, "{text}");
    assert_eq!(lines[0], "look: 1");
    assert_eq!(lines[1], format!("label: url:{MANIFEST}"));
    assert_eq!(lines[2], format!("digest: sha256:{DIGEST_OF_MAIN_MD}"));
    assert!(lines[3].starts_with("looked: "));
    assert_eq!(lines[4], "external: yes");
    assert_eq!(lines[5], format!("file: {path}"));
    assert_eq!(lines[6..], ["read: html", "extractor:", "title: 13"]);
}

#[test]
fn a_second_look_of_an_origin_holds_a_second_pair_and_the_same_text_is_one() {
    let sandbox = Sandbox::new("look_second");
    let path = sandbox.save("main.html", MAIN_HTML);
    let first = capture_of(&sandbox.look(&path));
    let before = fs::read(&first).expect("the capture");
    let record_before = fs::read(record_of(&first)).expect("the record");
    let other = sandbox.save("other.html", MAIN_HTML.replace("Body text", "Other text"));
    let second = capture_of(&sandbox.look(&other));
    assert_ne!(first, second);
    assert_eq!(sandbox.names().len(), 5);
    assert_eq!(fs::read(&first).expect("the capture"), before);
    assert_eq!(
        fs::read(record_of(&first)).expect("the record"),
        record_before
    );

    let copy = sandbox.save("copy.html", MAIN_HTML);
    let third = capture_of(&sandbox.look(&copy));
    assert_eq!(third, first);
    assert_eq!(sandbox.names().len(), 5);
    let record = fs::read_to_string(record_of(&first)).expect("the record");
    assert!(record.contains(&format!("file: {copy}\n")), "{record}");
}

fn long_ago(record: &std::path::Path) {
    let text = fs::read_to_string(record).expect("the record");
    let aged: Vec<String> = text
        .lines()
        .map(|line| {
            if line.starts_with("looked: ") {
                "looked: 1000000000".to_owned()
            } else {
                line.to_owned()
            }
        })
        .collect();
    fs::write(record, aged.join("\n") + "\n").expect("an old record");
}

const NOW: u64 = 1_800_000_000;

fn the_instant() -> Box<dyn Fn() -> SystemTime> {
    Box::new(|| SystemTime::UNIX_EPOCH + Duration::from_secs(NOW))
}

fn written(path: &std::path::Path, instant: u64) {
    fs::File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(instant))
        .expect("backdate");
}

fn written_before(path: &std::path::Path, seconds: u64) {
    written(path, NOW - seconds);
}

fn look_at(sandbox: &Sandbox, saved: &str, origin: &str) -> std::path::PathBuf {
    let outcome = by_hand::look(sandbox, Path::new(saved), origin, the_instant());
    assert_eq!(outcome.exit_code(), 0);
    let shown = outcome.stdout(&View::PLAIN);
    let found = shown
        .lines()
        .find_map(|line| line.strip_prefix("capture: "))
        .expect("a capture line");
    std::path::PathBuf::from(found)
}

fn heard(
    ended: Result<bilbo_cli::console::outcome::Outcome, Failure>,
    folder: &std::path::Path,
) -> (u8, String, String) {
    let shown = folder.display().to_string();
    match ended {
        Ok(outcome) => (
            outcome.exit_code(),
            outcome.stdout(&View::PLAIN).replace(&shown, ""),
            outcome
                .stderr_lines(&View::PLAIN)
                .join("\n")
                .replace(&shown, ""),
        ),
        Err(failure) => (
            failure.exit_code(),
            String::new(),
            failure
                .stderr_lines(&View::PLAIN)
                .join("\n")
                .replace(&shown, ""),
        ),
    }
}

fn old_pair(sandbox: &Sandbox, name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let saved = sandbox.save(name, MAIN_HTML.replace("Body text", name));
    let capture = look_at(sandbox, &saved, MANIFEST);
    let record = record_of(&capture);
    long_ago(&record);
    written_before(&capture, 10);
    written_before(&record, 10);
    (capture, record)
}

#[test]
fn a_run_sweeps_what_is_old_after_its_own_answer_and_leaves_the_rest() {
    let sandbox = Sandbox::new("look_sweep");
    sandbox.config("remember.look.old_after = \"1m\"\n");
    let path = sandbox.save("main.html", MAIN_HTML);
    let clean = Sandbox::new("look_sweep_clean");
    clean.config("remember.look.old_after = \"1m\"\n");
    let clean_path = clean.save("main.html", MAIN_HTML);

    let (stale, record) = old_pair(&sandbox, "older.html");
    let (loose, loose_record) = old_pair(&sandbox, "loose.html");
    fs::set_permissions(&loose, fs::Permissions::from_mode(0o644)).expect("a mode");

    let hex = |c: char| c.to_string().repeat(32);
    let looks = sandbox.looks();
    let lonely_old = looks.join(format!("{}-{}.capture", hex('a'), hex('b')));
    let lonely_young = looks.join(format!("{}-{}.capture", hex('c'), hex('d')));
    let part_old = looks.join(format!("{}-{}.capture.part", hex('e'), hex('f')));
    let part_young = looks.join(format!("{}-{}.look.part", hex('1'), hex('2')));
    let other_name = looks.join("notes.txt");
    let draft = looks.join("draft.part");
    let garbled_old = looks.join(format!("{}-{}.look", hex('3'), hex('4')));
    let garbled_young = looks.join(format!("{}-{}.look", hex('5'), hex('6')));
    let lonely_future = looks.join(format!("{}-{}.capture", hex('7'), hex('8')));
    for (file, age) in [
        (&lonely_old, 7200),
        (&lonely_young, 30),
        (&part_old, 7200),
        (&part_young, 30),
        (&other_name, 7200),
        (&draft, 7200),
        (&garbled_old, 7200),
        (&garbled_young, 30),
    ] {
        fs::write(file, "x").expect("a planted file");
        fs::set_permissions(file, fs::Permissions::from_mode(0o600)).expect("a mode");
        written_before(file, age);
    }
    fs::write(&lonely_future, "x").expect("a planted file");
    fs::set_permissions(&lonely_future, fs::Permissions::from_mode(0o600)).expect("a mode");
    written(&lonely_future, NOW + 1);

    let (big, big_record) = {
        let origin = format!("doc:{}", "a".repeat(70_000));
        let saved = sandbox.save("big.html", MAIN_HTML.replace("Body text", "Big text"));
        let capture = look_at(&sandbox, &saved, &origin);
        long_ago(&record_of(&capture));
        written_before(&record_of(&capture), 30);
        (capture.clone(), record_of(&capture))
    };
    let whole = fs::metadata(&big_record).expect("a record").len() as usize;
    let (cut, cut_record) = {
        let origin = format!("doc:{}", "a".repeat(70_000 + 65_536 - whole));
        let saved = sandbox.save("cut.html", MAIN_HTML.replace("Body text", "Cut text"));
        let capture = look_at(&sandbox, &saved, &origin);
        let record = record_of(&capture);
        long_ago(&record);
        assert_eq!(fs::metadata(&record).expect("a record").len(), 65_536);
        let mut text = fs::read_to_string(&record).expect("the record");
        text.push_str("extra: 1\n");
        fs::write(&record, text).expect("a longer record");
        written_before(&record, 30);
        (capture, record)
    };

    let ran = by_hand::look(&sandbox, Path::new(&path), MANIFEST, the_instant());
    let bare = by_hand::look(&clean, Path::new(&clean_path), MANIFEST, the_instant());
    assert_eq!(ran.exit_code(), 0);
    assert_eq!(heard(Ok(ran), &sandbox.dir), heard(Ok(bare), &clean.dir));
    for gone in [
        &stale,
        &record,
        &big,
        &big_record,
        &lonely_old,
        &part_old,
        &garbled_old,
        &lonely_future,
    ] {
        assert!(!gone.exists(), "{gone:?}");
    }
    for kept in [
        &lonely_young,
        &part_young,
        &other_name,
        &draft,
        &garbled_young,
        &loose,
        &loose_record,
        &cut,
        &cut_record,
    ] {
        assert!(kept.exists(), "{kept:?}");
    }
    a_look_that_fails_still_sweeps_and_says_what_it_says_with_nothing_to_sweep();
    a_record_over_the_bound_is_no_record_until_its_file_is_old();
    a_config_file_inside_looks_is_never_swept_as_a_capture();
    a_sweep_compares_an_age_as_a_whole_duration_and_never_sweeps_the_pair_it_published();
}

fn a_look_that_fails_still_sweeps_and_says_what_it_says_with_nothing_to_sweep() {
    let sandbox = Sandbox::new("look_sweep_failed");
    sandbox.config("remember.look.old_after = \"1m\"\n");
    let clean = Sandbox::new("look_sweep_failed_clean");
    clean.config("remember.look.old_after = \"1m\"\n");
    let first = clean.save("seed.html", MAIN_HTML);
    look_at(&clean, &first, MANIFEST);
    let missing = |s: &Sandbox| s.dir.join("saved/missing.html").display().to_string();
    let binary = |s: &Sandbox| s.save("binary.html", [0xff_u8, 0xfe, 0x00]);
    for source in [missing as fn(&Sandbox) -> String, binary] {
        let (capture, record) = old_pair(&sandbox, "old.html");
        let ran = by_hand::look_raw(
            sandbox.vars(),
            Path::new(&source(&sandbox)),
            MANIFEST,
            the_instant(),
        );
        let control = by_hand::look_raw(
            clean.vars(),
            Path::new(&source(&clean)),
            MANIFEST,
            the_instant(),
        );
        let (code, stdout, said) = heard(ran, &sandbox.dir);
        let (control_code, control_stdout, control_said) = heard(control, &clean.dir);
        assert_ne!(code, 0);
        assert_eq!((code, &said), (control_code, &control_said));
        assert_eq!(stdout, "");
        assert_eq!(control_stdout, "");
        assert!(!capture.exists() && !record.exists());
    }
}

fn a_record_over_the_bound_is_no_record_until_its_file_is_old() {
    let sandbox = Sandbox::new("look_sweep_bound");
    sandbox.config("remember.look.old_after = \"1m\"\npages.size = \"1 KiB\"\n");
    let plant = |origin: &str| {
        let capture_text = "# Bound\n\nthe text\n";
        let origin = bilbo_pages::origin::Origin::parse(origin).expect("an origin");
        let stem = Stem::of(&origin, capture_text.as_bytes());
        let record = Record {
            label: origin.label(),
            digest: format!(
                "sha256:{}",
                bilbo_pages::hash::sha256(capture_text.as_bytes())
            ),
            looked: 1_000_000_000,
            external: true,
            file: String::new(),
            read_as: bilbo_pages::media::ReadAs::Text,
            extractor: String::new(),
            title: Some(1),
        };
        let text = record.text().expect("a record");
        let names = (stem.capture_name(), stem.record_name());
        (names, capture_text.to_owned(), text)
    };
    let probe = plant(&format!("doc:{}", "a".repeat(100))).2.len();
    let (names, capture_text, record_text) =
        plant(&format!("doc:{}", "a".repeat(100 + 1_025 - probe)));
    assert_eq!(record_text.len(), 1_025);
    let seed = sandbox.save("seed.html", MAIN_HTML);
    look_at(&sandbox, &seed, MANIFEST);
    let (capture, record) = (sandbox.looks().join(names.0), sandbox.looks().join(names.1));
    for (file, text) in [(&capture, &capture_text), (&record, &record_text)] {
        fs::write(file, text).expect("a planted file");
        fs::set_permissions(file, fs::Permissions::from_mode(0o600)).expect("a mode");
        written_before(file, 30);
    }
    let other = sandbox.save("other.html", MAIN_HTML);
    look_at(&sandbox, &other, MANIFEST);
    assert!(record.exists() && capture.exists());
    written_before(&record, 7200);
    look_at(&sandbox, &other, MANIFEST);
    assert!(!record.exists());
}

fn a_config_file_inside_looks_is_never_swept_as_a_capture() {
    let sandbox = Sandbox::new("look_sweep_config");
    let seed = sandbox.save("seed.html", MAIN_HTML);
    look_at(&sandbox, &seed, MANIFEST);
    let named = sandbox
        .looks()
        .join(format!("{}-{}.capture", "a".repeat(32), "b".repeat(32)));
    fs::write(&named, "remember.look.old_after = \"1m\"\n").expect("a config");
    fs::set_permissions(&named, fs::Permissions::from_mode(0o600)).expect("a mode");
    written_before(&named, 7200);
    let mut vars = sandbox.vars();
    vars.insert("BILBO_CONFIG".to_owned(), named.clone().into_os_string());
    let ran = by_hand::look_raw(vars, Path::new(&seed), MANIFEST, the_instant());
    assert_eq!(heard(ran, &sandbox.dir).0, 0);
    assert!(named.exists());
}

fn a_sweep_compares_an_age_as_a_whole_duration_and_never_sweeps_the_pair_it_published() {
    let sandbox = Sandbox::new("look_sweep_age");
    sandbox.config("remember.look.old_after = \"60001ms\"\n");
    let path = sandbox.save("main.html", MAIN_HTML);
    let hex = |c: char| c.to_string().repeat(32);
    let looks = sandbox.looks();
    look_at(&sandbox, &path, MANIFEST);
    let plant = |name: String, instant: u64| {
        let file = looks.join(name);
        fs::write(&file, "x").expect("a planted file");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("a mode");
        written(&file, instant);
        file
    };
    let young = plant(format!("{}-{}.capture", hex('a'), hex('b')), NOW - 60);
    let young_part = plant(format!("{}-{}.look.part", hex('c'), hex('d')), NOW - 60);
    let aged = plant(format!("{}-{}.capture", hex('e'), hex('f')), NOW - 61);
    let aged_part = plant(format!("{}-{}.look.part", hex('1'), hex('2')), NOW - 61);
    let outcome = by_hand::look(&sandbox, Path::new(&path), MANIFEST, the_instant());
    assert_eq!(outcome.exit_code(), 0);
    assert!(young.exists() && young_part.exists());
    assert!(!aged.exists() && !aged_part.exists());

    let calls = Rc::new(std::cell::Cell::new(0_u32));
    let seen = Rc::clone(&calls);
    let slow: Box<dyn Fn() -> SystemTime> = Box::new(move || {
        seen.set(seen.get() + 1);
        let later = if seen.get() == 1 { 0 } else { 172_800 };
        SystemTime::UNIX_EPOCH + Duration::from_secs(NOW + later)
    });
    let other = sandbox.save("other.html", MAIN_HTML.replace("Body text", "Other"));
    let outcome = by_hand::look(&sandbox, Path::new(&other), MANIFEST, slow);
    assert_eq!(outcome.exit_code(), 0);
    let shown = outcome.stdout(&View::PLAIN);
    let printed = shown
        .lines()
        .find_map(|line| line.strip_prefix("capture: "))
        .expect("a capture line");
    assert!(Path::new(printed).exists(), "{printed}");
    assert!(record_of(Path::new(printed)).exists());
}

#[test]
fn the_sweeps_clock_is_read_under_the_lock() {
    let sandbox = Sandbox::new("look_clock");
    let path = sandbox.save("main.html", MAIN_HTML);
    let lock = sandbox.looks().join(".lock");
    let found = Rc::new(RefCell::new(Vec::<Option<bool>>::new()));
    let seen = Rc::clone(&found);
    let clock: Box<dyn Fn() -> SystemTime> = Box::new(move || {
        let held = fs::File::open(&lock)
            .ok()
            .map(|file| file.try_lock().is_err());
        seen.borrow_mut().push(held);
        SystemTime::now()
    });
    let outcome = by_hand::look(&sandbox, Path::new(&path), MANIFEST, clock);
    assert_eq!(outcome.exit_code(), 0);
    let found = found.borrow();
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[1], Some(true), "{found:?}");
}

#[test]
fn a_looks_warnings_are_said_in_their_order_and_it_exits_0() {
    let sandbox = Sandbox::new("look_warnings");
    let mut lines = vec!["intro".to_owned()];
    lines.extend((0..7).map(|n| format!("- [P{n}](/p{n})")));
    lines.extend((9..20).map(|n| format!("text {n}")));
    lines.extend((0..7).map(|n| format!("- [Q{n}](/q{n})")));
    lines.extend((27..40).map(|n| format!("text {n}")));
    lines.push("```".to_owned());
    lines.push("code".to_owned());
    assert_eq!(lines.len(), 41);
    let path = sandbox.save("links.txt", lines.join("\n") + "\n");
    let run = sandbox.run(&["remember", &path, "--origin", "doc:links", "--look"]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [
            "bilbo: unclosed fence: the code fence on line 40 is never closed",
            "bilbo: navigation suspect: lines 2-8, 7 lines of links only",
            "bilbo: navigation suspect: lines 20-26, 7 lines of links only",
        ]
    );
    assert!(
        run.stdout
            .ends_with("read as: text\ntitle: -\nlines: 1-41 of 41\n"),
        "{}",
        run.stdout
    );
}

#[test]
fn a_look_stands_with_no_title_and_no_tag() {
    let sandbox = Sandbox::new("look_forms");
    let file = sandbox.save("compost.md", FILE);
    let file = file.as_str();
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (
            vec![file, "--origin", "doc:x", "--look", "--title", "x"],
            "bilbo: --title does not stand with --look: a look keeps nothing",
        ),
        (
            vec![file, "--origin", "doc:x", "--look", "--tag", "a"],
            "bilbo: --tag does not stand with --look: a look keeps nothing",
        ),
        (
            vec![
                file, "--origin", "doc:x", "--look", "--tag", "a", "--title", "x",
            ],
            "bilbo: --title does not stand with --look: a look keeps nothing",
        ),
        (
            vec![file, "--look"],
            "bilbo: --look needs a URL, or a file with --origin",
        ),
        (vec!["--look"], "bilbo: --look needs a target"),
        (
            vec!["--look", "--origin", "doc:x"],
            "bilbo: --origin needs a target",
        ),
        (
            vec!["-", "--look"],
            "bilbo: --look does not stand with a note: a note is no page",
        ),
        (
            vec![file, "--origin", "doc:x", "--look", "--kind", "markdown"],
            "bilbo: --kind does not stand with a page: a page is kept as markdown",
        ),
    ];
    for (args, reason) in cases {
        let mut argv = vec!["remember"];
        argv.extend_from_slice(&args);
        let run = sandbox.run(&argv);
        assert_eq!(run.code, 2, "{args:?}: {:?}", run.stderr);
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, usage_after(reason), "{args:?}");
        sandbox.nothing_made();
    }
}

#[test]
fn a_look_with_the_state_folder_inside_the_root_is_the_stores_config_error() {
    let sandbox = Sandbox::new("look_state_inside");
    let path = sandbox.save("main.html", MAIN_HTML);
    let root = sandbox.dir.join("store");
    let run = sandbox.run_with(
        &["remember", &path, "--origin", MANIFEST, "--look"],
        &[
            ("BILBO_HOME", root.clone()),
            ("XDG_STATE_HOME", root.join("state")),
        ],
    );
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: the state folder {}/state/bilbo is inside the store root {}, which holds only segments; set paths.state to a folder outside the root",
            root.display(),
            root.display()
        )]
    );
    assert!(!root.exists());
}

#[test]
fn no_follow_claims_a_held_file() {
    let sandbox = Sandbox::new("look_follow");
    let folder = sandbox.dir.join("saved");
    let folder_text = folder.to_str().expect("UTF-8").to_owned();
    sandbox.config(&format!(
        "[[follow]]\npath = \"{folder_text}\"\nkind = \"markdown\"\n"
    ));
    let note = sandbox.save("a.md", "# A\nfirst\n");
    old(Path::new(&note), 3600);
    let first = sandbox.run_with(
        &["remember", &folder_text],
        &[("XDG_STATE_HOME", folder.join("state"))],
    );
    assert_eq!(first.code, 0, "{:?}", first.stderr);
    let page = sandbox.save("main.html", MAIN_HTML);
    let state = folder.join("state");
    let run = sandbox.run_with(
        &["remember", &page, "--origin", MANIFEST, "--look"],
        &[("XDG_STATE_HOME", state)],
    );
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    let pass = sandbox.run_with(&["refresh"], &[("XDG_STATE_HOME", folder.join("state"))]);
    assert_eq!(pass.code, 0, "{:?}", pass.stderr);
    assert_eq!(
        pass.stdout.lines().next(),
        Some(counts(0, 0, 0, 1, 0).as_str())
    );
    let held = sandbox.run_with(
        &[
            "remember",
            &folder.join("state/bilbo/.looks").display().to_string(),
        ],
        &[("XDG_STATE_HOME", folder.join("state"))],
    );
    assert_eq!(held.code, 1, "{:?}", held.stderr);
    assert!(
        held.stderr[0].ends_with("is no capture of a look: --lines takes the path a look printed"),
        "{:?}",
        held.stderr
    );
}

#[test]
fn a_held_name_that_is_the_config_file_or_the_file_given_is_never_written() {
    let sandbox = Sandbox::new("look_names");
    let path = sandbox.save("main.html", MAIN_HTML);
    let capture = capture_of(&sandbox.look(&path));
    let record = record_of(&capture);
    let config = sandbox.dir.join("config/config.toml");
    let lock = sandbox.looks().join(".lock");
    let given = Path::new(&path).to_path_buf();
    for (name, other, what) in [
        (&lock, &config, "the config file"),
        (&capture, &config, "the config file"),
        (&record, &config, "the config file"),
        (&capture, &given, "the file the run was given"),
    ] {
        let kept = fs::read(&capture).expect("the capture");
        let record_kept = fs::read(&record).expect("the record");
        let lock_kept = fs::read(&lock).expect("the lock");
        let named = fs::read(other).expect("the other file");
        fs::remove_file(name).expect("remove");
        fs::hard_link(other, name).expect("a second name");
        let run = sandbox.look(&path);
        assert_eq!(run.code, 1, "{name:?}: {:?}", run.stderr);
        assert_eq!(run.stdout, "");
        assert_eq!(
            run.stderr,
            [format!(
                "bilbo: cannot hold the look in {}: {} is {what}",
                sandbox.looks().display(),
                name.display()
            )]
        );
        assert_eq!(fs::read(other).expect("the other file"), named);
        fs::remove_file(name).expect("remove the link");
        for (held, bytes) in [(&capture, kept), (&record, record_kept), (&lock, lock_kept)] {
            if !held.exists() {
                fs::write(held, bytes).expect("restore");
                fs::set_permissions(held, fs::Permissions::from_mode(0o600)).expect("a mode");
            }
        }
    }

    let folder = sandbox.dir.join("saved");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).expect("a mode");
    let run = sandbox.look(&path);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).expect("a mode");
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: cannot hold the look in {}: {path}: permission denied",
            sandbox.looks().display()
        )]
    );
}

#[test]
fn a_looks_folder_or_file_that_is_not_this_users_private_one_is_refused() {
    let sandbox = Sandbox::new("look_private");
    let path = sandbox.save("main.html", MAIN_HTML);
    let capture = capture_of(&sandbox.look(&path));
    let record = record_of(&capture);
    fs::set_permissions(&record, fs::Permissions::from_mode(0o644)).expect("a mode");
    let kept = fs::read(&record).expect("the record");
    let run = sandbox.look(&path);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert!(
        run.stderr[0].starts_with(&format!(
            "bilbo: cannot hold the look in {}: ",
            sandbox.looks().display()
        )),
        "{:?}",
        run.stderr
    );
    assert_eq!(fs::read(&record).expect("the record"), kept);
    assert_eq!(mode(&record), 0o644);
    fs::set_permissions(&record, fs::Permissions::from_mode(0o600)).expect("a mode");

    let lock = sandbox.looks().join(".lock");
    fs::remove_file(&lock).expect("remove the lock");
    std::os::unix::fs::symlink(sandbox.dir.join("home"), &lock).expect("a link");
    let missing = sandbox.dir.join("saved/missing.html");
    let run = sandbox.look(missing.to_str().expect("UTF-8"));
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert!(
        run.stderr[0].starts_with("bilbo: cannot hold the look in "),
        "{:?}",
        run.stderr
    );
    fs::remove_file(&lock).expect("remove the link");

    let looks = sandbox.looks();
    let moved = sandbox.dir.join("moved");
    fs::rename(&looks, &moved).expect("move the folder");
    std::os::unix::fs::symlink(&moved, &looks).expect("a link");
    let run = sandbox.look(&path);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert!(
        run.stderr[0].starts_with(&format!(
            "bilbo: cannot hold the look in {}: ",
            looks.display()
        )),
        "{:?}",
        run.stderr
    );
}

#[test]
fn a_look_leaves_no_part_and_clears_one_a_stopped_look_left() {
    let sandbox = Sandbox::new("look_part");
    let path = sandbox.save("main.html", MAIN_HTML);
    let capture = capture_of(&sandbox.look(&path));
    let part = sandbox.looks().join(format!(
        "{}.part",
        capture.file_name().expect("a name").to_string_lossy()
    ));
    fs::write(&part, "stopped").expect("a part");
    fs::set_permissions(&part, fs::Permissions::from_mode(0o600)).expect("a mode");
    let run = sandbox.look(&path);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert!(!part.exists());
    assert!(sandbox.names().iter().all(|name| !name.ends_with(".part")));
}

#[test]
fn a_state_folder_whose_path_cannot_be_printed_is_refused_before_anything_is_read() {
    let sandbox = Sandbox::new("look_unprintable");
    let missing = sandbox.dir.join("saved/missing.html");
    let missing = missing.to_str().expect("UTF-8");
    let weird = sandbox.dir.join("weird\nname");
    fs::create_dir_all(&weird).expect("a folder");
    let link = sandbox.dir.join("link");
    std::os::unix::fs::symlink(&weird, &link).expect("a link");
    let tail =
        "its path cannot be printed as it is; set paths.state to a folder whose path is plain text";
    for (state, shown) in [
        (sandbox.dir.join("st\nate"), "st\\nate"),
        (link, "weird\\nname"),
        (sandbox.dir.join("x\u{202e}y"), "x\u{202e}y"),
    ] {
        let run = sandbox.run_with(
            &["remember", missing, "--origin", MANIFEST, "--look"],
            &[("XDG_STATE_HOME", state)],
        );
        assert_eq!(run.code, 1, "{shown}: {:?}", run.stderr);
        assert_eq!(run.stdout, "");
        assert_eq!(run.stderr.len(), 1, "{:?}", run.stderr);
        let line = &run.stderr[0];
        assert!(
            line.starts_with("bilbo: cannot hold the look in ")
                && line.contains(shown)
                && line.ends_with(tail)
                && !line.contains("cannot read"),
            "{line}"
        );
    }
}

mod by_hand {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::mpsc::Sender;
    use std::time::{Duration, SystemTime};

    use bilbo_cli::console::env::{Env, Who};
    use bilbo_cli::console::message::Message;
    use bilbo_cli::console::outcome::Outcome;
    use bilbo_cli::console::progress::{Progress, Wall};
    use bilbo_cli::console::settings;
    use bilbo_cli::console::terminal::{Session, Source, Spinning, Start, Terminal};
    use bilbo_cli::console::view::View;
    use bilbo_pages::convert::{Convert, Converted, OverBound};
    use bilbo_pages::extract::{Extract, Extracted, Failure};
    use bilbo_pages::fetch::{Body, Chain, Fault, Fetch, Head};
    use bilbo_pages::keys::ConvertBounds;

    use super::{Sandbox, runner};
    use crate::rounds::round;

    pub struct Pdf {
        pub when: Rc<Cell<u64>>,
        pub moves_to: Option<u64>,
    }

    impl Extract for Pdf {
        fn extract(&self, _pdf: &[u8], _layout: bool) -> Result<Extracted, Failure> {
            if let Some(later) = self.moves_to {
                self.when.set(later);
            }
            Ok(Extracted {
                output: b"left\nright\n".to_vec(),
                name: "pdftotext".to_owned(),
                version: None,
            })
        }
    }

    pub struct Ran {
        pub outcome: Outcome,
        pub spun: Vec<String>,
        pub sampled: Vec<String>,
        pub clock_asked: u64,
    }

    type Texts = Rc<RefCell<Vec<String>>>;
    type Followed = Rc<RefCell<Option<Source>>>;

    struct Sampling {
        inner: Box<dyn bilbo_search::index::Index>,
        seen: Texts,
        followed: Followed,
    }

    impl bilbo_search::index::Index for Sampling {
        fn position(
            &mut self,
        ) -> Result<Option<bilbo_search::position::Position>, bilbo_search::index::IndexError>
        {
            self.inner.position()
        }

        fn clear(&mut self) -> Result<(), bilbo_search::index::IndexError> {
            self.inner.clear()
        }

        fn add(
            &mut self,
            doc: &bilbo_search::index::Doc<'_>,
        ) -> Result<(), bilbo_search::index::IndexError> {
            let text = self
                .followed
                .borrow()
                .as_ref()
                .map(|source| source())
                .unwrap_or_default();
            self.seen.borrow_mut().push(text);
            self.inner.add(doc)
        }

        fn commit(
            &mut self,
            position: &bilbo_search::position::Position,
        ) -> Result<bilbo_search::index::Stats, bilbo_search::index::IndexError> {
            self.inner.commit(position)
        }

        fn extents(
            &mut self,
            entry: bilbo_store::id::Id,
        ) -> Result<Vec<bilbo_search::index::Extent>, bilbo_search::index::IndexError> {
            self.inner.extents(entry)
        }

        fn delete(
            &mut self,
            entry: bilbo_store::id::Id,
            from: u64,
        ) -> Result<(), bilbo_search::index::IndexError> {
            self.inner.delete(entry, from)
        }

        fn rollback(&mut self) {
            self.inner.rollback();
        }
    }

    struct Recording(Texts, Followed);

    struct Heard(Texts, Followed);

    impl Spinning for Heard {
        fn say(&self, text: &str) {
            self.0.borrow_mut().push(text.to_owned());
        }

        fn follow(&self, source: Source) {
            *self.1.borrow_mut() = Some(source);
        }

        fn stop(self: Box<Self>) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Terminal for Recording {
        fn open(&self, _: Duration) -> std::io::Result<Box<dyn Session>> {
            Err(std::io::Error::other("no session"))
        }

        fn print(&self, _: &[String]) -> std::io::Result<()> {
            Ok(())
        }

        fn spin(&self, _: Duration, _: Start, text: &str) -> std::io::Result<Box<dyn Spinning>> {
            self.0.borrow_mut().push(text.to_owned());
            Ok(Box::new(Heard(Rc::clone(&self.0), Rc::clone(&self.1))))
        }

        fn view(&self) -> View {
            View::PLAIN
        }
    }

    pub fn keep(sandbox: &Sandbox, target: &Path, origin: &str, pdf: Pdf) -> Ran {
        let asked = Rc::new(Cell::new(0_u64));
        let seen = Rc::clone(&asked);
        let when = Rc::clone(&pdf.when);
        let clock: Box<dyn Fn() -> SystemTime> = Box::new(move || {
            seen.set(seen.get() + 1);
            SystemTime::UNIX_EPOCH + Duration::from_secs(when.get())
        });
        let args = bilbo_cli::remember::Args {
            target: Some(PathBuf::from(target)),
            kind: None,
            tags: Vec::new(),
            follow: false,
            edit: false,
            origin: Some(origin.to_owned()),
            look: false,
            lines: None,
            title: None,
            columns: false,
        };
        let (outcome, spun, sampled) =
            drive(sandbox.vars(), args, clock, Box::new(pdf), Box::new(|_| {}));
        let outcome = outcome.expect("the remember");
        Ran {
            outcome,
            spun,
            sampled,
            clock_asked: asked.get(),
        }
    }

    pub fn look(
        sandbox: &Sandbox,
        target: &Path,
        origin: &str,
        clock: Box<dyn Fn() -> SystemTime>,
    ) -> Outcome {
        look_raw(sandbox.vars(), target, origin, clock).expect("the remember")
    }

    pub fn look_raw(
        vars: HashMap<String, OsString>,
        target: &Path,
        origin: &str,
        clock: Box<dyn Fn() -> SystemTime>,
    ) -> Result<Outcome, bilbo_cli::console::outcome::Failure> {
        let pdf = Pdf {
            when: Rc::default(),
            moves_to: None,
        };
        let args = bilbo_cli::remember::Args {
            target: Some(PathBuf::from(target)),
            kind: None,
            tags: Vec::new(),
            follow: false,
            edit: false,
            origin: Some(origin.to_owned()),
            look: true,
            lines: None,
            title: None,
            columns: false,
        };
        drive(vars, args, clock, Box::new(pdf), Box::new(|_| {})).0
    }

    pub fn lines(
        vars: HashMap<String, OsString>,
        capture: &Path,
        ranges: &str,
        said: Sender<String>,
    ) -> (u8, Vec<String>) {
        let args = bilbo_cli::remember::Args {
            target: Some(PathBuf::from(capture)),
            kind: None,
            tags: Vec::new(),
            follow: false,
            edit: false,
            origin: None,
            look: false,
            lines: Some(ranges.to_owned()),
            title: None,
            columns: false,
        };
        let pdf = Pdf {
            when: Rc::default(),
            moves_to: None,
        };
        let clock: Box<dyn Fn() -> SystemTime> = Box::new(SystemTime::now);
        let notice: Box<dyn FnMut(&Message)> = Box::new(move |message| {
            for line in message.plain_lines() {
                let _ = said.send(line);
            }
        });
        let (outcome, _, _) = drive(vars, args, clock, Box::new(pdf), notice);
        let outcome = outcome.expect("the remember");
        (outcome.exit_code(), outcome.stderr_lines(&View::PLAIN))
    }

    pub fn keep_lines(sandbox: &Sandbox, capture: &Path, ranges: &str) -> Ran {
        let args = bilbo_cli::remember::Args {
            target: Some(PathBuf::from(capture)),
            kind: None,
            tags: Vec::new(),
            follow: false,
            edit: false,
            origin: None,
            look: false,
            lines: Some(ranges.to_owned()),
            title: None,
            columns: false,
        };
        let pdf = Pdf {
            when: Rc::default(),
            moves_to: None,
        };
        let clock: Box<dyn Fn() -> SystemTime> = Box::new(SystemTime::now);
        let (outcome, spun, sampled) =
            drive(sandbox.vars(), args, clock, Box::new(pdf), Box::new(|_| {}));
        Ran {
            outcome: outcome.expect("the remember"),
            spun,
            sampled,
            clock_asked: 0,
        }
    }

    fn drive(
        vars: HashMap<String, OsString>,
        args: bilbo_cli::remember::Args,
        clock: Box<dyn Fn() -> SystemTime>,
        extract: Box<dyn Extract>,
        notice: Box<dyn FnMut(&Message)>,
    ) -> (
        Result<Outcome, bilbo_cli::console::outcome::Failure>,
        Vec<String>,
        Vec<String>,
    ) {
        drive_with(vars, args, clock, extract, notice, None, None)
    }

    type Doubled = (
        Result<Outcome, bilbo_cli::console::outcome::Failure>,
        Vec<String>,
        Vec<String>,
    );

    fn drive_with(
        vars: HashMap<String, OsString>,
        args: bilbo_cli::remember::Args,
        clock: Box<dyn Fn() -> SystemTime>,
        extract: Box<dyn Extract>,
        notice: Box<dyn FnMut(&Message)>,
        fetch: Option<Box<dyn Fetch>>,
        convert: Option<Box<dyn Convert>>,
    ) -> Doubled {
        let spun: Texts = Rc::default();
        let followed: Followed = Rc::default();
        let mut env = Env {
            terminal: None,
            var: Rc::new(move |name| vars.get(name).cloned()),
            stdin: Box::new(std::io::empty()),
            who: Who::Nobody,
            program: None,
            notice,
        };
        let settings = settings::load(
            &*env.var,
            &|path| std::fs::read(path),
            &bilbo_cli::kind_keys(),
            &bilbo_cli::provider_keys(),
        )
        .expect("settings");
        let readers = bilbo_cli::readers(&settings).expect("the readers");
        let rendering = bilbo_cli::rendering(&settings).expect("the rendering");
        let sampled: Texts = Rc::default();
        let progress = Progress::waiting(
            Some(Rc::new(Recording(Rc::clone(&spun), Rc::clone(&followed)))),
            Box::new(|_| {}),
            Duration::ZERO,
            Duration::ZERO,
            Box::new(Wall),
        );
        let disk = |cache: &Path| -> Box<dyn bilbo_search::index::Index> {
            Box::new(Sampling {
                inner: bilbo_cli::index(cache, &settings.search),
                seen: Rc::clone(&sampled),
                followed: Rc::clone(&followed),
            })
        };
        let counted = bilbo_cli::counting(&disk, &progress);
        let mut indexing = bilbo_cli::indexing(
            &settings,
            &readers,
            &rendering,
            &runner::shared_tokenizer,
            &counted,
            progress.clone(),
        );
        indexing.tokenizer = &runner::shared_tokenizer;
        let note = bilbo_cli::notes();
        let written = bilbo_cli::remember::note::Written {
            kind: note.kind,
            record: note.record,
            label: note.label,
        };
        let mut needs = bilbo_cli::pages(&settings);
        needs.clock = clock;
        needs.extract = extract;
        if let Some(fetch) = fetch {
            needs.fetch = fetch;
        }
        if let Some(convert) = convert {
            needs.convert = convert;
        }
        let outcome = bilbo_cli::remember::run(
            &bilbo_cli::bilbo(),
            args,
            &mut env,
            &settings,
            &round(&settings, &bilbo_cli::kinds(&settings).expect("the kinds")),
            &indexing,
            &bilbo_cli::remember::Handed {
                written: &written,
                page: &needs,
            },
        );
        let spun = spun.borrow().clone();
        let sampled = sampled.borrow().clone();
        (outcome, spun, sampled)
    }

    pub struct Answers {
        pub asked: Rc<RefCell<Vec<String>>>,
        pub reads: Rc<Cell<u32>>,
        script: Rc<RefCell<std::collections::VecDeque<Result<Head, Fault>>>>,
        body: Vec<u8>,
    }

    impl Answers {
        pub fn new(script: Vec<Result<Head, Fault>>, body: &[u8]) -> Self {
            Self {
                asked: Rc::default(),
                reads: Rc::default(),
                script: Rc::new(RefCell::new(script.into())),
                body: body.to_vec(),
            }
        }

        pub fn port(&self) -> Box<dyn Fetch> {
            Box::new(Port {
                asked: Rc::clone(&self.asked),
                reads: Rc::clone(&self.reads),
                script: Rc::clone(&self.script),
                body: self.body.clone(),
            })
        }
    }

    struct Port {
        asked: Rc<RefCell<Vec<String>>>,
        reads: Rc<Cell<u32>>,
        script: Rc<RefCell<std::collections::VecDeque<Result<Head, Fault>>>>,
        body: Vec<u8>,
    }

    struct Reading(Rc<Cell<u32>>, Vec<u8>);

    impl Body for Reading {
        fn read(&mut self) -> Result<Vec<u8>, Fault> {
            self.0.set(self.0.get() + 1);
            Ok(self.1.clone())
        }
    }

    impl Fetch for Port {
        fn begin(&self, _url: &str) -> Box<dyn Chain> {
            Box::new(Port {
                asked: Rc::clone(&self.asked),
                reads: Rc::clone(&self.reads),
                script: Rc::clone(&self.script),
                body: self.body.clone(),
            })
        }
    }

    impl Chain for Port {
        fn ask(&mut self, url: &str) -> Result<(Head, Box<dyn Body>), Fault> {
            self.asked.borrow_mut().push(url.to_owned());
            let head = self
                .script
                .borrow_mut()
                .pop_front()
                .ok_or(Fault::Request)??;
            Ok((
                head,
                Box::new(Reading(Rc::clone(&self.reads), self.body.clone())),
            ))
        }
    }

    pub struct TooBig;

    impl Convert for TooBig {
        fn convert(&self, _html: &str, _bounds: &ConvertBounds) -> Result<Converted, OverBound> {
            Err(OverBound::Size)
        }
    }

    pub fn args(
        target: &str,
        origin: Option<&str>,
        look: bool,
        columns: bool,
    ) -> bilbo_cli::remember::Args {
        bilbo_cli::remember::Args {
            target: Some(PathBuf::from(target)),
            kind: None,
            tags: Vec::new(),
            follow: false,
            edit: false,
            origin: origin.map(str::to_owned),
            look,
            lines: None,
            title: None,
            columns,
        }
    }

    pub fn doubled(
        sandbox: &Sandbox,
        extra: &[(&str, &str)],
        args: bilbo_cli::remember::Args,
        fetch: Option<Box<dyn Fetch>>,
        convert: Option<Box<dyn Convert>>,
    ) -> Result<Outcome, bilbo_cli::console::outcome::Failure> {
        let mut vars = sandbox.vars();
        for (name, value) in extra {
            vars.insert((*name).to_owned(), OsString::from(value));
        }
        let pdf = Pdf {
            when: Rc::default(),
            moves_to: None,
        };
        let clock: Box<dyn Fn() -> SystemTime> = Box::new(SystemTime::now);
        drive_with(
            vars,
            args,
            clock,
            Box::new(pdf),
            Box::new(|_| {}),
            fetch,
            convert,
        )
        .0
    }

    pub fn url(
        sandbox: &Sandbox,
        url: &str,
        look: bool,
        pdf: Pdf,
    ) -> (
        Result<Outcome, bilbo_cli::console::outcome::Failure>,
        Vec<String>,
    ) {
        let args = bilbo_cli::remember::Args {
            target: Some(PathBuf::from(url)),
            kind: None,
            tags: Vec::new(),
            follow: false,
            edit: false,
            origin: None,
            look,
            lines: None,
            title: None,
            columns: false,
        };
        let clock: Box<dyn Fn() -> SystemTime> = Box::new(SystemTime::now);
        let (outcome, spun, _) =
            drive(sandbox.vars(), args, clock, Box::new(pdf), Box::new(|_| {}));
        (outcome, spun)
    }
}

const BEFORE_MIDNIGHT: u64 = 1_796_342_399;

fn said_by_hand(
    ended: &Result<bilbo_cli::console::outcome::Outcome, Failure>,
) -> (u8, String, Vec<String>) {
    match ended {
        Ok(outcome) => (
            outcome.exit_code(),
            outcome.stdout(&View::PLAIN),
            outcome.stderr_lines(&View::PLAIN),
        ),
        Err(failure) => (
            failure.exit_code(),
            String::new(),
            failure.stderr_lines(&View::PLAIN),
        ),
    }
}

fn head(
    status: u16,
    content_type: Option<&[u8]>,
    coding: Option<&[u8]>,
    at: &[&str],
) -> bilbo_pages::fetch::Head {
    bilbo_pages::fetch::Head {
        status,
        locations: at.iter().map(|text| text.as_bytes().to_vec()).collect(),
        content_types: content_type.map(<[u8]>::to_vec).into_iter().collect(),
        codings: coding.map(<[u8]>::to_vec).into_iter().collect(),
    }
}

#[test]
fn each_reason_a_page_is_not_kept_for_is_said_in_its_line() {
    use bilbo_pages::fetch::Fault;
    const URL: &str = "https://example.org/garden/beds";
    const ZEROS: &str = "new 0, appended 0, new generation 0, unchanged 0, refused 0";
    let refused_totals = format!(
        "{}\nrecords 0, raw bytes 0, stored bytes 0\n",
        ZEROS.replace("refused 0", "refused 1")
    );
    let html = Some(&b"text/html"[..]);
    let redirect = |at: &[&str]| head(302, None, None, at);
    let ok = || head(200, html, None, &[]);
    let fetching = |sandbox: &Sandbox,
                    extra: &[(&str, &str)],
                    look: bool,
                    script: Vec<Result<bilbo_pages::fetch::Head, Fault>>,
                    body: &[u8]| {
        let answers = by_hand::Answers::new(script, body);
        let ended = by_hand::doubled(
            sandbox,
            extra,
            by_hand::args(URL, None, look, false),
            Some(answers.port()),
            None,
        );
        (said_by_hand(&ended), answers)
    };

    let sandbox = Sandbox::new("page_reasons");
    for (fault, line) in [
        (
            Fault::Timeout,
            format!("bilbo: cannot fetch {URL}: it did not answer within 1m"),
        ),
        (
            Fault::HostNotFound,
            format!("bilbo: cannot fetch {URL}: the host was not found"),
        ),
        (
            Fault::Request,
            format!("bilbo: cannot fetch {URL}: the request failed"),
        ),
        (
            Fault::Route,
            format!(
                "bilbo: cannot fetch {URL}: the environment names a proxy that is neither http nor https, and bilbo uses no other"
            ),
        ),
    ] {
        let ((code, stdout, stderr), answers) =
            fetching(&sandbox, &[], false, vec![Err(fault)], b"");
        assert_eq!((code, stdout.as_str()), (1, ""), "{line}");
        assert_eq!(stderr, [line]);
        assert_eq!(answers.asked.borrow().len(), 1);
    }
    assert!(!sandbox.dir.join("store").exists());

    let ((code, stdout, stderr), answers) = fetching(
        &sandbox,
        &[("BILBO_PAGES_REDIRECTS", "1")],
        false,
        vec![
            Ok(redirect(&["/b"])),
            Ok(redirect(&["ftp://example.org/x"])),
        ],
        b"",
    );
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert_eq!(
        stderr,
        [format!(
            "bilbo: cannot fetch {URL}: it needed more than 1 redirects"
        )]
    );
    assert_eq!(answers.asked.borrow().len(), 2);

    for (locations, tail) in [
        (
            vec!["/b", "/c"],
            "it answered 302 with a Location bilbo cannot read",
        ),
        (
            vec!["ftp://example.org/x"],
            "it redirects to a URL that is neither http nor https",
        ),
        (
            vec!["http:///x"],
            "it redirects to a URL that names no host",
        ),
        (
            vec!["http://example.org:65536/x"],
            "it redirects to a URL whose port is not a number from 1 to 65535",
        ),
        (
            vec!["http://example.org/a b"],
            "it redirects to a URL that holds white space, a control character, '\"' or '\\'",
        ),
    ] {
        let ((code, stdout, stderr), answers) = fetching(
            &sandbox,
            &[],
            false,
            vec![Ok(redirect(&locations)), Ok(ok())],
            MAIN_HTML.as_bytes(),
        );
        assert_eq!((code, stdout.as_str()), (1, ""), "{tail}");
        assert_eq!(stderr, [format!("bilbo: cannot fetch {URL}: {tail}")]);
        assert_eq!(answers.asked.borrow().len(), 1, "{tail}");
        assert_eq!(answers.reads.get(), 0);
    }

    let gzip = head(200, html, Some(b"gzip"), &[]);
    let ((code, stdout, stderr), answers) = fetching(&sandbox, &[], false, vec![Ok(gzip)], b"x");
    assert_eq!((code, stdout), (1, refused_totals.clone()));
    assert_eq!(
        stderr,
        [format!(
            "bilbo: refused {URL}: it answered with the content coding gzip, which bilbo does not undo"
        )]
    );
    assert_eq!(answers.reads.get(), 0);
    let unreadable = head(200, html, Some(&[0xff]), &[]);
    let ((code, stdout, stderr), _) = fetching(&sandbox, &[], false, vec![Ok(unreadable)], b"x");
    assert_eq!((code, stdout), (1, refused_totals.clone()));
    assert_eq!(
        stderr,
        [format!(
            "bilbo: refused {URL}: it answered a content coding bilbo cannot read"
        )]
    );
    let unreadable = head(200, Some(&[0xff]), None, &[]);
    let ((code, stdout, stderr), _) = fetching(&sandbox, &[], false, vec![Ok(unreadable)], b"x");
    assert_eq!((code, stdout), (1, refused_totals.clone()));
    assert_eq!(
        stderr,
        [format!(
            "bilbo: refused {URL}: it answered a media type bilbo cannot read"
        )]
    );

    let empty = b"<html><body></body></html>";
    let ((code, stdout, stderr), _) = fetching(&sandbox, &[], false, vec![Ok(ok())], empty);
    assert_eq!((code, stdout), (1, refused_totals.clone()));
    assert_eq!(
        stderr,
        [format!("bilbo: refused {URL}: it converted to no text")]
    );
    let ((code, stdout, stderr), _) = fetching(&sandbox, &[], true, vec![Ok(ok())], empty);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert_eq!(
        stderr,
        [format!("bilbo: refused {URL}: it converted to no text")]
    );

    let saved = sandbox.save("beds.html", MAIN_HTML);
    let ended = by_hand::doubled(
        &sandbox,
        &[],
        by_hand::args(&saved, Some(COMPOST), false, false),
        None,
        Some(Box::new(by_hand::TooBig)),
    );
    let (code, stdout, stderr) = said_by_hand(&ended);
    assert_eq!((code, stdout), (1, refused_totals.clone()));
    assert_eq!(
        stderr,
        [format!(
            "bilbo: refused {COMPOST}: its Markdown would be over pages.size (16 MiB)"
        )]
    );

    let looked_text = sandbox.save("plain.txt", "one\n\n\n");
    let capture =
        capture_of(&sandbox.run(&["remember", &looked_text, "--origin", COMPOST, "--look"]));
    let run = lines_of(&sandbox, &capture, "2-3", &[]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, refused_totals);
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: refused {COMPOST}: the kept lines hold no text"
        )]
    );
    assert!(capture.exists() && record_of(&capture).exists());

    let ended = by_hand::doubled(
        &sandbox,
        &[],
        by_hand::args(&saved, Some(COMPOST), false, true),
        None,
        None,
    );
    let (code, _, stderr) = said_by_hand(&ended);
    assert_eq!(code, 0, "{stderr:?}");
    assert!(
        stderr.contains(&format!(
            "bilbo: --columns changed nothing: {COMPOST} is not a PDF"
        )),
        "{stderr:?}"
    );
    let ended = by_hand::doubled(
        &sandbox,
        &[],
        by_hand::args(&saved, Some(COMPOST), true, true),
        None,
        None,
    );
    let (code, stdout, stderr) = said_by_hand(&ended);
    assert_eq!(code, 0, "{stderr:?}");
    assert!(stdout.starts_with("capture: "), "{stdout}");
    assert_eq!(
        stderr.first(),
        Some(&format!(
            "bilbo: --columns changed nothing: {COMPOST} is not a PDF"
        ))
    );
}

#[test]
fn fetched_is_the_day_the_bytes_were_got() {
    let sandbox = Sandbox::new("page_day");
    let path = sandbox.save("soil.pdf", "%PDF-1.7\n");
    let when = Rc::new(std::cell::Cell::new(BEFORE_MIDNIGHT));
    let ran = by_hand::keep(
        &sandbox,
        Path::new(&path),
        COMPOST,
        by_hand::Pdf {
            when: Rc::clone(&when),
            moves_to: Some(BEFORE_MIDNIGHT + 2),
        },
    );
    assert_eq!(ran.outcome.exit_code(), 0);
    assert_eq!(ran.clock_asked, 1);
    assert_eq!(when.get(), BEFORE_MIDNIGHT + 2);
    let id = ran
        .outcome
        .stderr_lines(&View::PLAIN)
        .iter()
        .find_map(|line| line.rsplit_once(" as ").map(|(_, id)| id.to_owned()))
        .expect("a kept line");
    let lines = sandbox.entry(&id);
    assert_eq!(lines[2], "fetched: 2026-12-03");
}

#[test]
fn a_kept_pages_index_run_says_its_progress_whatever_the_bytes() {
    let sandbox = Sandbox::new("page_progress");
    let at = || by_hand::Pdf {
        when: Rc::new(std::cell::Cell::new(BEFORE_MIDNIGHT)),
        moves_to: None,
    };
    let text = sandbox.save("compost.md", FILE);
    let ran = by_hand::keep(&sandbox, Path::new(&text), COMPOST, at());
    assert_eq!(ran.outcome.exit_code(), 0);
    assert_eq!(ran.spun, ["indexing", "indexing: 1 chunk"]);
    let counted = |ran: &by_hand::Ran| {
        ran.sampled.first().map(String::as_str) == Some("indexing")
            && ran.spun.iter().any(|text| {
                text.strip_prefix("indexing: ")
                    .and_then(|rest| rest.split(' ').next())
                    .and_then(|number| number.parse::<u64>().ok())
                    .is_some_and(|number| number > 0)
            })
    };
    assert!(counted(&ran), "{:?} {:?}", ran.spun, ran.sampled);
    let pdf = sandbox.save("soil.pdf", "%PDF-1.7\n");
    let ran = by_hand::keep(
        &sandbox,
        Path::new(&pdf),
        "https://example.org/papers/soil.pdf",
        at(),
    );
    assert_eq!(ran.outcome.exit_code(), 0);
    assert_eq!(ran.spun[0], "reading the PDF");
    assert_eq!(ran.spun[1], "indexing");
    assert!(counted(&ran), "{:?} {:?}", ran.spun, ran.sampled);

    let capture = looked(&sandbox, "Body text");
    let kept = by_hand::keep_lines(&sandbox, &capture, "14-19");
    assert_eq!(kept.outcome.exit_code(), 0);
    assert!(counted(&kept), "{:?} {:?}", kept.spun, kept.sampled);
}

fn served(replies: Vec<bilbo_provider::Reply>) -> bilbo_provider::Provider {
    bilbo_provider::Provider::start(replies)
}

fn page_reply() -> bilbo_provider::Reply {
    bilbo_provider::Reply::answer(200, MAIN_HTML).with_header("content-type", "text/html")
}

fn manifest_text(id: &str, url: &str, day: &str) -> String {
    let body = manifest_body().join("\n") + "\n";
    format!(
        "---\nid: {id}\nfetched: {day}\norigin: \"url: {url}\"\ndigest: sha256:{}\n---\n{body}",
        bilbo_pages::hash::sha256(body.as_bytes())
    )
}

fn url_entry(sandbox: &Sandbox, id: &str, url: &str, days: &[String; 2]) -> Vec<String> {
    let lines = sandbox.entry(id);
    let day = lines[2].strip_prefix("fetched: ").expect("a fetched line");
    assert!(days.iter().any(|known| known == day), "{day}");
    assert_eq!(lines.join("\n") + "\n", manifest_text(id, url, day));
    lines[6..].to_vec()
}

fn manifest_body() -> Vec<String> {
    let source: Vec<&str> = MAIN_MD.lines().collect();
    let mut want = vec!["# The Manifest".to_owned(), String::new()];
    for (index, line) in source.iter().enumerate() {
        if index + 1 == 13 {
            continue;
        }
        want.push(if line.starts_with('#') {
            format!("#{line}")
        } else {
            (*line).to_owned()
        });
    }
    want
}

#[test]
fn a_url_is_fetched_converted_and_kept_whole() {
    let sandbox = Sandbox::new("url_whole");
    let provider = served(vec![page_reply()]);
    let url = format!("{}/manifest", provider.url());
    let before = today();
    let run = sandbox.run(&["remember", &url, "--tag", "garden"]);
    let days = [before, today()];
    let id = kept_id(&run);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [
            MOVED_WARNING.to_owned(),
            format!("bilbo: kept {url} as {id}"),
            "bilbo: tagged 1 entry".to_owned(),
            "bilbo: tag:garden is new".to_owned(),
        ]
    );
    let day = sandbox.entry(&id)[2].replace("fetched: ", "");
    let raw = manifest_text(&id, &url, &day).len();
    let mut lines = run.stdout.lines();
    assert_eq!(lines.next(), Some(counts(1, 0, 0, 0, 0).as_str()));
    let second = lines.next().expect("the second line");
    let stored = second
        .strip_prefix(&format!("records 28, raw bytes {raw}, stored bytes "))
        .expect("the records and the raw bytes");
    assert!(
        stored.parse::<u64>().is_ok_and(|bytes| bytes > 0),
        "{second}"
    );
    assert_eq!(lines.next(), None);
    assert_eq!(run.stdout, format!("{}\n{second}\n", counts(1, 0, 0, 0, 0)));
    assert_eq!(url_entry(&sandbox, &id, &url, &days), manifest_body());
}

#[test]
fn a_look_of_a_url_holds_what_it_fetched() {
    let sandbox = Sandbox::new("url_look");
    let provider = served(vec![page_reply()]);
    let url = format!("{}/manifest", provider.url());
    let run = sandbox.run(&["remember", &url, "--look"]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        ["bilbo: navigation suspect: lines 3-11, 9 lines of links only"]
    );
    let capture = capture_of(&run);
    assert_eq!(
        run.stdout,
        format!(
            "capture: {}\nread as: html\ntitle: The Manifest\nlines: 14-19 of 21\n",
            capture.display()
        )
    );
    let record = fs::read_to_string(record_of(&capture)).expect("the record");
    assert!(record.contains(&format!("label: url:{url}\n")), "{record}");
    assert!(
        record.contains("external: no\nfile:\nread: html\n"),
        "{record}"
    );
    assert!(!sandbox.dir.join("store").exists());
}

#[test]
fn a_url_the_http_crate_cannot_read_is_said_so_and_never_asked() {
    let sandbox = Sandbox::new("url_unreadable");
    let provider = served(vec![page_reply()]);
    let port = provider
        .url()
        .rsplit(':')
        .next()
        .expect("a port")
        .to_owned();
    let url = format!("http://127.0.0.1{{x}}:{port}/a");
    let run = sandbox.run(&["remember", &url]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: cannot fetch {url}: it is not a URL bilbo can fetch"
        )]
    );
    assert!(provider.requests().is_empty());
    drop(provider);

    let bad = format!("http://127.0.0.1{{x}}:{port}/b");
    let provider = served(vec![
        bilbo_provider::Reply::answer(302, "").with_header("location", &bad),
        page_reply(),
    ]);
    let url = format!("{}/a", provider.url());
    let run = sandbox.run(&["remember", &url]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: cannot fetch {url}: it redirects to a URL bilbo cannot fetch"
        )]
    );
    assert_eq!(provider.requests().len(), 1);
}

#[test]
fn a_redirect_is_said_and_the_origin_stays_as_typed() {
    let sandbox = Sandbox::new("url_redirect");
    let provider = served(vec![
        bilbo_provider::Reply::answer(301, "").with_header("location", "/final"),
        page_reply(),
    ]);
    let url = format!("{}/manifest", provider.url());
    let before = today();
    let run = sandbox.run(&["remember", &url, "--tag", "garden"]);
    let days = [before, today()];
    let id = kept_id(&run);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [
            format!(
                "bilbo: redirected {url}: the answer came from {}/final",
                provider.url()
            ),
            MOVED_WARNING.to_owned(),
            format!("bilbo: kept {url} as {id}"),
            "bilbo: tagged 1 entry".to_owned(),
            "bilbo: tag:garden is new".to_owned(),
        ]
    );
    assert_eq!(url_entry(&sandbox, &id, &url, &days), manifest_body());
    let read = sandbox.run(&["read", &id]);
    assert!(
        read.stdout
            .contains(&format!("label: url:{url} (capture)\n")),
        "{}",
        read.stdout
    );

    let provider = served(vec![
        bilbo_provider::Reply::answer(301, "").with_header("location", "/b?edition=2#part"),
        page_reply(),
    ]);
    let url = format!("{}/a", provider.url());
    let run = sandbox.run(&["remember", &url, "--look"]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr[0],
        format!(
            "bilbo: redirected {url}: the answer came from {}/b?edition=2",
            provider.url()
        )
    );
    let paths: Vec<String> = provider
        .requests()
        .into_iter()
        .map(|request| request.path)
        .collect();
    assert_eq!(paths, ["/a", "/b?edition=2"]);

    let second = served(vec![page_reply()]);
    let provider = served(vec![
        bilbo_provider::Reply::answer(302, "").with_header(
            "location",
            &format!(
                "http://me:secret@{}/x",
                second.url().trim_start_matches("http://")
            ),
        ),
        page_reply(),
    ]);
    let url = format!("{}/a", provider.url());
    let run = sandbox.run(&["remember", &url]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: cannot fetch {url}: it redirects to a URL that holds a user name or a password"
        )]
    );
    let seen = provider.requests();
    assert_eq!(seen.len(), 1);
    assert!(
        seen.iter()
            .all(|request| request.header("authorization").is_empty())
    );
    assert!(
        second.requests().is_empty(),
        "the second provider was asked before the target was judged"
    );
}

#[test]
fn a_status_that_is_no_success_cannot_be_fetched_and_keeps_nothing() {
    let sandbox = Sandbox::new("url_status");
    let provider = served(vec![bilbo_provider::Reply::answer(404, "gone")]);
    let url = format!("{}/gone", provider.url());
    let run = sandbox.run(&["remember", &url]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        [format!("bilbo: cannot fetch {url}: it answered 404")]
    );
    assert!(!sandbox.dir.join("store").exists());
}

#[test]
fn another_media_type_and_a_body_over_the_size_are_refused_with_the_two_lines() {
    let sandbox = Sandbox::new("url_refused");
    sandbox.config("pages.size = \"1 KiB\"\n");
    let zeros = format!(
        "{}\nrecords 0, raw bytes 0, stored bytes 0\n",
        counts(0, 0, 0, 0, 1)
    );
    let big = format!("{}\n", "x".repeat(2047));
    for (reply, reason) in [
        (
            bilbo_provider::Reply::answer(200, "x").with_header("content-type", "image/png"),
            "it answered image/png; bilbo takes HTML, Markdown, plain text and PDF".to_owned(),
        ),
        (
            bilbo_provider::Reply::answer(200, &big).with_header("content-type", "text/plain"),
            "it is over pages.size (1 KiB)".to_owned(),
        ),
    ] {
        for look in [false, true] {
            let provider = served(vec![reply.clone()]);
            let url = format!("{}/x", provider.url());
            let mut args = vec!["remember", url.as_str()];
            if look {
                args.push("--look");
            }
            let run = sandbox.run(&args);
            assert_eq!(run.code, 1, "{:?}", run.stderr);
            assert_eq!(
                run.stdout,
                if look { String::new() } else { zeros.clone() },
                "look {look}"
            );
            assert_eq!(run.stderr, [format!("bilbo: refused {url}: {reason}")]);
        }
    }
}

#[test]
fn a_url_stands_with_no_origin_kind_or_follow_and_is_checked_before_any_request() {
    let sandbox = Sandbox::new("url_forms");
    let provider = served(vec![page_reply()]);
    let url = format!("{}/manifest", provider.url());
    let own = provider.url().replace("http://", "");
    let at_user = format!("http://me@{own}/a");
    let at_fragment = format!("{}/a#top", provider.url());
    let at_space = format!("{}/a b", provider.url());
    let host = own.split(':').next().expect("a host");
    let at_port = format!("http://{host}:65536/page");
    let at_empty_port = format!("http://{host}:/x");
    let url = url.as_str();
    let page = "bilbo: --kind does not stand with a page: a page is kept as markdown";
    let cases: Vec<(Vec<&str>, String)> = vec![
        (
            vec![url, "--origin", "doc:x"],
            "bilbo: --origin does not stand with a URL: the URL is the origin".into(),
        ),
        (vec![url, "--kind", "markdown"], page.into()),
        (
            vec![url, "--follow"],
            "bilbo: --follow does not stand with a page: a follow is a file or folder".into(),
        ),
        (
            vec![url, "--look", "--title", "x"],
            "bilbo: --title does not stand with --look: a look keeps nothing".into(),
        ),
        (
            vec![url, "--look", "--tag", "a"],
            "bilbo: --tag does not stand with --look: a look keeps nothing".into(),
        ),
        (
            vec!["https://", "--look"],
            "bilbo: the URL 'https://' names no host".into(),
        ),
        (
            vec![&at_user],
            format!(
                "bilbo: the URL '{at_user}' holds a user name or a password: give it without them"
            ),
        ),
        (
            vec![&at_fragment],
            format!(
                "bilbo: the URL '{at_fragment}' holds the fragment '#top': give the page's URL without it"
            ),
        ),
        (
            vec![&at_space],
            format!(
                "bilbo: the URL '{at_space}' holds white space, a control character, '\"' or '\\'"
            ),
        ),
        (
            vec![&at_port],
            format!("bilbo: the URL '{at_port}' names a port that is not a number from 1 to 65535"),
        ),
        (
            vec![&at_empty_port],
            format!(
                "bilbo: the URL '{at_empty_port}' names a port that is not a number from 1 to 65535"
            ),
        ),
        (
            vec![url, "--title", " "],
            "bilbo: --title must be one line that is not blank, with no control character".into(),
        ),
    ];
    for (args, reason) in cases {
        let mut argv = vec!["remember"];
        argv.extend_from_slice(&args);
        let run = sandbox.run(&argv);
        assert_eq!(run.code, 2, "{args:?}: {:?}", run.stderr);
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, usage_after(&reason), "{args:?}");
        sandbox.nothing_made();
    }
    assert!(provider.requests().is_empty());

    let own = format!("{}/a", provider.url());
    let mut bytes = own.clone().into_bytes();
    bytes.push(0xFF);
    let target = OsString::from_vec(bytes);
    let utf8 = "bilbo: arguments must be valid UTF-8";
    let with_origin = sandbox.run_os(&[
        OsString::from("remember"),
        target.clone(),
        OsString::from("--origin"),
        OsString::from("doc:x"),
    ]);
    assert_eq!(
        with_origin.stderr,
        usage_after("bilbo: --origin does not stand with a URL: the URL is the origin")
    );
    let alone = sandbox.run_os(&[OsString::from("remember"), target]);
    assert_eq!(alone.stderr, usage_after(utf8));
    assert_eq!((with_origin.code, alone.code), (2, 2));
    assert!(provider.requests().is_empty());
}

#[test]
fn the_fetch_ends_before_the_store_is_held() {
    let sandbox = Sandbox::new("url_unheld");
    let (held, release) = bilbo_provider::Reply::held(MAIN_HTML);
    let provider = served(vec![held]);
    let url = format!("{}/manifest", provider.url());
    let vars = sandbox.vars();
    let args = ["remember".to_owned(), url];
    let running = std::thread::spawn(move || {
        let argv: Vec<&str> = args.iter().map(String::as_str).collect();
        runner::bilbo_with(Rc::new(move |name| vars.get(name).cloned()), &argv, &tune)
    });
    let started = std::time::Instant::now();
    while provider.requests().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(10), "no request");
        std::thread::sleep(Duration::from_millis(5));
    }
    let vars = sandbox.vars();
    let (sent, heard) = std::sync::mpsc::channel();
    let probe = std::thread::spawn(move || {
        let settings = settings::load(
            &|name| vars.get(name).cloned(),
            &|path| fs::read(path),
            &bilbo_cli::kind_keys(),
            &bilbo_cli::provider_keys(),
        )
        .expect("settings");
        let writer = bilbo_store::segments::Store::open(
            &settings.layout(),
            settings.store.options(),
            &mut |_| {},
        );
        let _ = sent.send(writer.is_ok());
    });
    let free = heard.recv_timeout(Duration::from_secs(5));
    release.release();
    let run = running.join().expect("the run ends");
    probe.join().expect("the probe ends");
    assert_eq!(free, Ok(true), "the store was held while the answer was");
    assert_eq!(run.code, 0, "{:?}", run.stderr);
}

#[test]
fn a_handshake_that_fails_says_the_secure_connection_failed_with_the_errors_words() {
    let sandbox = Sandbox::new("url_handshake");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port of this machine");
    let port = listener.local_addr().expect("an address").port();
    listener.set_nonblocking(true).expect("a listener");
    let server = std::thread::spawn(move || {
        use std::io::{Read, Write};
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < until {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(
                    until.saturating_duration_since(std::time::Instant::now()),
                ));
                let mut buffer = [0u8; 512];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let _ = stream.write_all(b"this is plain text, not a handshake\r\n");
                return read > 0;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    });
    let url = format!("https://127.0.0.1:{port}/x");
    let run = sandbox.run(&["remember", &url]);
    assert!(
        server.join().expect("the listener ends"),
        "the handshake never reached the listener"
    );
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr.len(), 1, "{:?}", run.stderr);
    let line = &run.stderr[0];
    let head = format!("bilbo: cannot fetch {url}: the secure connection failed: ");
    let words = line.strip_prefix(&head).unwrap_or_else(|| panic!("{line}"));
    assert!(
        words.chars().next().is_some_and(|c| !c.is_whitespace()),
        "{line}"
    );
    assert!(!line.chars().any(char::is_control), "{line}");
    assert!(!sandbox.dir.join("store").exists());
}

fn lines_of(sandbox: &Sandbox, capture: &Path, ranges: &str, extra: &[&str]) -> Run {
    let path = capture.to_str().expect("UTF-8");
    let mut args = vec!["remember", path, "--lines", ranges];
    args.extend_from_slice(extra);
    sandbox.run(&args)
}

fn looked(sandbox: &Sandbox, text: &str) -> std::path::PathBuf {
    let saved = sandbox.save(
        &format!("{}.html", text.replace(' ', "-")),
        MAIN_HTML.replace("Body text", text),
    );
    capture_of(&sandbox.look(&saved))
}

fn rewrite(record: &Path, key: &str, value: &str) {
    let text = fs::read_to_string(record).expect("a record");
    let changed: Vec<String> = text
        .lines()
        .map(|line| {
            if line.starts_with(&format!("{key}:")) {
                format!("{key}: {value}").trim_end().to_owned()
            } else {
                line.to_owned()
            }
        })
        .collect();
    fs::write(record, changed.join("\n") + "\n").expect("a record");
}

fn refused_with(run: &Run, line: &str) {
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, [format!("bilbo: {line}")]);
}

fn kept_body(sandbox: &Sandbox, id: &str) -> Vec<String> {
    let mut lines = sandbox.entry(id);
    lines.split_off(
        lines
            .iter()
            .rposition(|line| line == "---")
            .expect("a front")
            + 1,
    )
}

#[test]
fn lines_keeps_those_lines_of_the_capture_named_and_reads_nothing_else() {
    let sandbox = Sandbox::new("lines_keep");
    let saved = sandbox.save("main.html", MAIN_HTML);
    let capture = capture_of(&sandbox.look(&saved));
    fs::remove_file(&saved).expect("the saved file goes");
    let run = lines_of(&sandbox, &capture, "14-19", &[]);
    let id = kept_id(&run);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(run.stderr, [format!("bilbo: kept {MANIFEST} as {id}")]);
    assert_eq!(
        run.stdout.lines().next(),
        Some(counts(1, 0, 0, 0, 0).as_str())
    );
    assert!(run.stdout.contains("records 16, "), "{}", run.stdout);
    let entry = sandbox.entry(&id);
    assert_eq!(entry.len(), 16);
    assert_eq!(entry[0], "---");
    assert_eq!(entry[1], format!("id: {id}"));
    assert_eq!(entry[3], format!("origin: \"url: {MANIFEST}\""));
    assert_eq!(entry[5..8], ["kept: 14-19", "capture: external", "---"]);
    let want: Vec<String> = ["# The Manifest", ""]
        .into_iter()
        .chain(MAIN_MD.lines().skip(13).take(6))
        .map(str::to_owned)
        .collect();
    assert_eq!(entry[8..], want);
    assert_eq!(sandbox.names(), [".lock".to_owned()]);

    let provider = served(vec![page_reply()]);
    let url = format!("{}/manifest", provider.url());
    let capture = capture_of(&sandbox.run(&["remember", &url, "--look"]));
    let run = lines_of(&sandbox, &capture, "14-19", &[]);
    let id = kept_id(&run);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(run.stderr, [format!("bilbo: kept {url} as {id}")]);
    assert_eq!(
        run.stdout.lines().next(),
        Some(counts(1, 0, 0, 0, 0).as_str())
    );
    assert!(run.stdout.contains("records 15, "), "{}", run.stdout);
    assert!(!capture.exists() && !record_of(&capture).exists());
    let entry = sandbox.entry(&id);
    assert_eq!(entry[3], format!("origin: \"url: {url}\""));
    assert_eq!(entry[5..7], ["kept: 14-19", "---"]);
    assert_eq!(entry[7..], want);
    assert_eq!(provider.requests().len(), 1);
}

#[test]
fn a_keep_names_one_text_and_the_first_look_stays_keepable_after_the_second() {
    let sandbox = Sandbox::new("lines_two_looks");
    let first = looked(&sandbox, "Body text");
    let second = looked(&sandbox, "Other text");
    assert_ne!(first, second);
    let run = lines_of(&sandbox, &first, "14-19", &[]);
    let id = kept_id(&run);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert!(kept_body(&sandbox, &id).contains(&"Body text of the page.".to_owned()));
    assert!(!first.exists() && second.exists());
    let run = lines_of(&sandbox, &second, "14-19", &[]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: kept {MANIFEST} as {id} again: its text changed; bilbo read {id}#g1 prints the outline of what it held"
        )]
    );
    assert_eq!(
        run.stdout.lines().next(),
        Some(counts(0, 0, 1, 0, 0).as_str())
    );
    let body = kept_body(&sandbox, &id);
    assert!(
        body.contains(&"Other text of the page.".to_owned()),
        "{body:?}"
    );
    assert!(!second.exists());
}

#[test]
fn each_state_of_a_capture_has_its_one_line_and_removes_what_its_row_says() {
    let sandbox = Sandbox::new("lines_states");
    let limit = "remember.look.old_after (24h)";
    let again = |record: &Path| {
        let text = fs::read_to_string(record).expect("a record");
        let file = text
            .lines()
            .find_map(|line| line.strip_prefix("file: "))
            .expect("a file")
            .to_owned();
        format!(
            "; bilbo remember {} --origin {MANIFEST} --look looks again",
            bilbo_cli::console::message::shell_word(&file)
        )
    };

    let outside = sandbox.save("compost.md", FILE);
    let folder = sandbox.looks().display().to_string();
    let capture = looked(&sandbox, "Row one");
    let record = record_of(&capture);
    for named in [Path::new(&outside), record.as_path()] {
        let run = lines_of(&sandbox, named, "1-2", &[]);
        refused_with(
            &run,
            &format!(
                "{} is no capture of a look: --lines takes the path a look printed",
                named.display()
            ),
        );
    }
    let _ = folder;
    assert!(capture.exists() && record.exists() && Path::new(&outside).exists());

    let config = looked(&sandbox, "Row two");
    let config_record = record_of(&config);
    fs::remove_file(&config_record).expect("the record goes");
    fs::write(&config_record, "remember.look.old_after = \"24h\"\n").expect("a config");
    fs::set_permissions(&config_record, fs::Permissions::from_mode(0o600)).expect("a mode");
    let run = sandbox.run_with(
        &[
            "remember",
            config.to_str().expect("UTF-8"),
            "--lines",
            "1-2",
        ],
        &[("BILBO_CONFIG", config_record.clone())],
    );
    refused_with(
        &run,
        &format!("{} is the config file", config_record.display()),
    );
    assert!(config.exists() && config_record.exists());

    let neither = looked(&sandbox, "Row three");
    fs::remove_file(&neither).expect("the capture goes");
    fs::remove_file(record_of(&neither)).expect("the record goes");
    let run = lines_of(&sandbox, &neither, "1-2", &[]);
    refused_with(
        &run,
        &format!(
            "no look holds {}: its lines were kept already, or its look is older than {limit}; look again and choose the lines again",
            neither.display()
        ),
    );

    let loose = looked(&sandbox, "Row four");
    fs::set_permissions(&loose, fs::Permissions::from_mode(0o644)).expect("a mode");
    let run = lines_of(&sandbox, &loose, "1-2", &[]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stderr.len(), 1);
    assert!(
        run.stderr[0].contains(&loose.display().to_string())
            && run.stderr[0].ends_with("; look again"),
        "{:?}",
        run.stderr
    );
    assert!(loose.exists() && record_of(&loose).exists());

    let unfinished = looked(&sandbox, "Row five");
    fs::remove_file(record_of(&unfinished)).expect("the record goes");
    let run = lines_of(&sandbox, &unfinished, "1-2", &[]);
    refused_with(
        &run,
        &format!(
            "no record holds {}: its look did not finish; look again, and when the look prints this path the lines stand",
            unfinished.display()
        ),
    );
    assert!(unfinished.exists());

    let no_record = |what: &str| {
        let capture = looked(&sandbox, what);
        (capture.clone(), record_of(&capture))
    };
    let (garbled, garbled_record) = no_record("Row six");
    fs::write(&garbled_record, "x").expect("a garbled record");
    fs::set_permissions(&garbled_record, fs::Permissions::from_mode(0o600)).expect("a mode");
    let run = lines_of(&sandbox, &garbled, "1-2", &[]);
    refused_with(
        &run,
        &format!(
            "{} is no record of a look; look again",
            garbled_record.display()
        ),
    );
    assert!(garbled.exists() && garbled_record.exists());

    let (swapped, swapped_record) = no_record("Row seven");
    let text = "another text\n";
    fs::write(&swapped, text).expect("another text");
    fs::set_permissions(&swapped, fs::Permissions::from_mode(0o600)).expect("a mode");
    rewrite(
        &swapped_record,
        "digest",
        &format!("sha256:{}", bilbo_pages::hash::sha256(text.as_bytes())),
    );
    let run = lines_of(&sandbox, &swapped, "1-1", &[]);
    refused_with(
        &run,
        &format!(
            "{} is no record of a look; look again",
            swapped_record.display()
        ),
    );
    assert!(swapped.exists() && swapped_record.exists());

    let (made, made_record) = no_record("Row seven b");
    let bytes: &[u8] = b"not text \xff\xfe\n";
    let digest = bilbo_pages::hash::sha256(bytes);
    let origin_part = made
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.split_once('-'))
        .map(|(origin, _)| origin.to_owned())
        .expect("a stem");
    let folder = made.parent().expect("a folder").to_path_buf();
    let binary = folder.join(format!("{origin_part}-{}.capture", &digest[..32]));
    let binary_record = binary.with_extension("look");
    fs::rename(&made, &binary).expect("a new name");
    fs::rename(&made_record, &binary_record).expect("a new name");
    fs::write(&binary, bytes).expect("bytes that are no text");
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o600)).expect("a mode");
    rewrite(&binary_record, "digest", &format!("sha256:{digest}"));
    let run = lines_of(&sandbox, &binary, "1-1", &[]);
    refused_with(
        &run,
        &format!(
            "{} is no record of a look; look again",
            binary_record.display()
        ),
    );
    assert!(binary.exists() && binary_record.exists());

    let (other, other_record) = no_record("Row eight");
    rewrite(&other_record, "label", "url:https://example.org/other");
    let run = lines_of(&sandbox, &other, "1-2", &[]);
    refused_with(
        &run,
        &format!(
            "{} is no record of a look; look again",
            other_record.display()
        ),
    );
    assert!(other.exists() && other_record.exists());

    for (number, title) in [("nine", "999"), ("ten", "14")] {
        let (capture, record) = no_record(&format!("Row {number}"));
        rewrite(&record, "title", title);
        let before = fs::read(&record).expect("a record");
        let run = lines_of(&sandbox, &capture, "1-2", &[]);
        refused_with(
            &run,
            &format!("{} is no record of a look; look again", record.display()),
        );
        assert_eq!(fs::read(&record).expect("a record"), before);
        assert!(capture.exists());
    }

    let ancient = looked(&sandbox, "Row eleven");
    rewrite(&record_of(&ancient), "looked", "1000000000");
    let command = again(&record_of(&ancient));
    let run = lines_of(&sandbox, &ancient, "1-2", &[]);
    refused_with(
        &run,
        &format!("the look of {MANIFEST} is older than {limit}{command}"),
    );
    assert!(!ancient.exists() && !record_of(&ancient).exists());

    let gone = looked(&sandbox, "Row twelve");
    fs::remove_file(&gone).expect("the capture goes");
    let command = again(&record_of(&gone));
    let run = lines_of(&sandbox, &gone, "1-2", &[]);
    refused_with(
        &run,
        &format!("the capture {} is gone{command}", gone.display()),
    );
    assert!(!record_of(&gone).exists());

    let altered = looked(&sandbox, "Row thirteen");
    let mut text = fs::read_to_string(&altered).expect("the capture");
    text.push_str("one more\n");
    fs::write(&altered, text).expect("an altered capture");
    let command = again(&record_of(&altered));
    let run = lines_of(&sandbox, &altered, "1-2", &[]);
    refused_with(
        &run,
        &format!(
            "the text at {} is not the text the look wrote{command}",
            altered.display()
        ),
    );
    assert!(!altered.exists() && !record_of(&altered).exists());

    let lock = sandbox.looks().join(".lock");
    let held = looked(&sandbox, "Row fourteen");
    fs::remove_file(&lock).expect("the lock goes");
    std::os::unix::fs::symlink(&outside, &lock).expect("a link");
    let run = lines_of(&sandbox, &held, "1-2", &[]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert!(
        run.stderr.len() == 1
            && run.stderr[0].contains(&lock.display().to_string())
            && run.stderr[0].ends_with("; look again"),
        "{:?}",
        run.stderr
    );
    assert!(held.exists() && record_of(&held).exists());
    more_states_of_a_capture();
}

fn first_row(path: &Path) -> String {
    format!(
        "{} is no capture of a look: --lines takes the path a look printed",
        path.display()
    )
}

fn more_states_of_a_capture() {
    let sandbox = Sandbox::new("lines_more_states");
    let big = sandbox.save(
        "big.txt",
        format!("# Big\n\n{}", "a line of plain words here\n".repeat(400)),
    );
    let capture = capture_of(&sandbox.look(&big));
    assert!(fs::metadata(&capture).expect("a capture").len() > 8 * 1024);
    sandbox.config("pages.size = \"4 KiB\"\n");
    let run = lines_of(&sandbox, &capture, "1-2", &[]);
    refused_with(
        &run,
        &format!(
            "the capture {} is over pages.size (4 KiB)",
            capture.display()
        ),
    );
    assert!(capture.exists() && record_of(&capture).exists());
    sandbox.config("");
    let run = lines_of(&sandbox, &capture, "1-5", &[]);
    assert_eq!(run.code, 0, "{:?}", run.stderr);

    let name = format!("{}-{}.capture", "a".repeat(32), "b".repeat(32));
    let none = Sandbox::new("lines_no_looks_folder");
    let held = none.looks().join(&name);
    let nothing = |path: &Path| {
        format!(
            "no look holds {}: its lines were kept already, or its look is older than remember.look.old_after (24h); look again and choose the lines again",
            path.display()
        )
    };
    refused_with(&lines_of(&none, &held, "1-2", &[]), &nothing(&held));
    none.nothing_made();
    fs::create_dir_all(none.state()).expect("a state folder");
    refused_with(&lines_of(&none, &held, "1-2", &[]), &nothing(&held));
    assert!(!none.looks().exists());

    let elsewhere = Sandbox::new("lines_other_place");
    let file = elsewhere.dir.join("state-is-a-file");
    fs::write(&file, "x").expect("a file");
    let notes = elsewhere.save("notes.md", FILE);
    let run = elsewhere.run_with(
        &["remember", &notes, "--lines", "1-2"],
        &[("XDG_STATE_HOME", file)],
    );
    refused_with(&run, &first_row(Path::new(&notes)));
    let above = elsewhere.dir.join("store");
    let run = elsewhere.run_with(
        &["remember", &notes, "--lines", "1-2"],
        &[
            ("BILBO_HOME", above.clone()),
            ("XDG_STATE_HOME", above.join("state")),
        ],
    );
    refused_with(&run, &first_row(Path::new(&notes)));

    let swept = Sandbox::new("lines_sweeps_the_others");
    let capture = looked(&swept, "Body text");
    let record = record_of(&capture);
    fs::write(&record, "x").expect("a garbled record");
    old(&record, 2_000_000);
    let (other, other_record) = plant_pair(
        &swept.looks(),
        "doc:Other",
        "# Other\ntext\n",
        1_000_000_000,
    );
    let run = lines_of(&swept, &capture, "1-2", &[]);
    refused_with(
        &run,
        &format!("{} is no record of a look; look again", record.display()),
    );
    assert!(record.exists() && capture.exists());
    assert!(!other.exists() && !other_record.exists());
}

#[test]
fn an_old_capture_whose_text_changed_is_old() {
    let sandbox = Sandbox::new("lines_old_changed");
    let capture = looked(&sandbox, "Body text");
    let record = record_of(&capture);
    let mut text = fs::read_to_string(&capture).expect("the capture");
    text.push_str("one more\n");
    fs::write(&capture, text).expect("an altered capture");
    rewrite(&record, "looked", "1000000000");
    let run = lines_of(&sandbox, &capture, "1-2", &[]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert!(
        run.stderr[0].starts_with(&format!(
            "bilbo: the look of {MANIFEST} is older than remember.look.old_after (24h); bilbo remember "
        )),
        "{:?}",
        run.stderr
    );
    assert!(!capture.exists() && !record.exists());
}

#[test]
fn the_keep_takes_the_origin_and_the_day_from_the_record() {
    let sandbox = Sandbox::new("lines_record");
    sandbox.config("remember.look.old_after = \"30d\"\n");
    let capture = looked(&sandbox, "Body text");
    let record = record_of(&capture);
    let earlier = SystemTime::now() - Duration::from_secs(5 * 86_400);
    let at = earlier
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("a time")
        .as_secs();
    rewrite(&record, "looked", &at.to_string());
    rewrite(&record, "read", "pdf");
    rewrite(&record, "extractor", "pdftotext 26.11.0 -layout");
    let run = lines_of(&sandbox, &capture, "14-19", &[]);
    let id = kept_id(&run);
    assert_eq!(run.code, 0, "{:?}", run.stderr);
    let entry = sandbox.entry(&id);
    assert_eq!(
        entry[2],
        format!("fetched: {}", bilbo_entries::day::utc(earlier))
    );
    assert_eq!(entry[3], format!("origin: \"url: {MANIFEST}\""));
    assert_eq!(
        entry[5..9],
        [
            "kept: 14-19",
            "capture: external",
            "extractor: pdftotext 26.11.0 -layout",
            "---"
        ]
    );
}

#[test]
fn lines_past_the_captures_end_is_refused_and_the_pair_stays() {
    let sandbox = Sandbox::new("lines_past");
    let capture = looked(&sandbox, "Body text");
    let run = lines_of(&sandbox, &capture, "14-22", &[]);
    refused_with(&run, "--lines goes to line 22: the capture holds 21 lines");
    assert!(capture.exists() && record_of(&capture).exists());
    assert!(!sandbox.dir.join("store").exists());
}

#[test]
fn lines_stands_with_no_kind_follow_origin_look_or_columns_and_takes_no_url() {
    let sandbox = Sandbox::new("lines_stands");
    let file = sandbox.save("compost.md", FILE);
    let reason = |option: &str| {
        format!(
            "bilbo: {option} does not stand with --lines: --lines takes the capture a look printed, alone, which holds what the look read"
        )
    };
    let cases: Vec<(Vec<&str>, String)> = vec![
        (
            vec![&file, "--lines", "1-2", "--kind", "markdown"],
            reason("--kind"),
        ),
        (
            vec![&file, "--lines", "1-2", "--follow"],
            reason("--follow"),
        ),
        (
            vec![&file, "--lines", "1-2", "--origin", "doc:x"],
            reason("--origin"),
        ),
        (vec![&file, "--lines", "1-2", "--look"], reason("--look")),
        (
            vec![&file, "--lines", "1-2", "--columns"],
            reason("--columns"),
        ),
        (
            vec![&file, "--columns", "--origin", "doc:x", "--lines", "1-2"],
            reason("--origin"),
        ),
        (
            vec![&file, "--lines", "2-1"],
            "bilbo: --lines '2-1' is not ascending line ranges from 1, as 2-70,83-87".to_owned(),
        ),
        (
            vec![&file, "--lines", "0"],
            "bilbo: --lines '0' is not ascending line ranges from 1, as 2-70,83-87".to_owned(),
        ),
        (
            vec![&file, "--lines", "1-3,3"],
            "bilbo: --lines '1-3,3' is not ascending line ranges from 1, as 2-70,83-87".to_owned(),
        ),
        (
            vec![&file, "--lines", "1-2", "--title", " "],
            "bilbo: --title must be one line that is not blank, with no control character"
                .to_owned(),
        ),
        (
            vec!["--lines", "1-2"],
            "bilbo: --lines needs a target".to_owned(),
        ),
        (
            vec!["-", "--lines", "1-2"],
            "bilbo: --lines does not stand with a note: a note is no page".to_owned(),
        ),
    ];
    for (args, reason) in &cases {
        let mut argv = vec!["remember"];
        argv.extend_from_slice(args);
        let run = sandbox.run(&argv);
        assert_eq!(run.code, 2, "{args:?}: {:?}", run.stderr);
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, usage_after(reason), "{args:?}");
    }
    let provider = served(vec![page_reply()]);
    let url = format!("{}/manifest", provider.url());
    for extra in [
        &[][..],
        &["--origin", "doc:x"][..],
        &["--kind", "markdown"][..],
    ] {
        let mut argv = vec!["remember", url.as_str(), "--lines", "1-2"];
        argv.extend_from_slice(extra);
        let run = sandbox.run(&argv);
        assert_eq!(run.code, 2, "{:?}", run.stderr);
        assert_eq!(
            run.stderr,
            usage_after(
                "bilbo: --lines keeps lines of a capture a look printed, not of a URL: look first, then name the path the look prints"
            )
        );
    }
    assert!(provider.requests().is_empty());
    let missing = sandbox.dir.join("saved/missing.html");
    let run = sandbox.run(&[
        "remember",
        missing.to_str().expect("UTF-8"),
        "--lines",
        "1-2",
        "--origin",
        "doc:x",
    ]);
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    sandbox.nothing_made();
}

#[test]
fn a_keep_of_lines_says_none_of_the_looks_warnings() {
    let sandbox = Sandbox::new("lines_quiet");
    let saved = sandbox.save("main.html", MAIN_HTML);
    let looked = sandbox.look(&saved);
    assert_eq!(
        looked.stderr,
        ["bilbo: navigation suspect: lines 3-11, 9 lines of links only"]
    );
    let run = lines_of(&sandbox, &capture_of(&looked), "14-19", &[]);
    let id = kept_id(&run);
    assert_eq!(run.stderr, [format!("bilbo: kept {MANIFEST} as {id}")]);
}

#[test]
fn a_capture_kept_whose_close_fails_is_removed_and_one_refused_stays() {
    let sandbox = Sandbox::new("lines_refused");
    sandbox.config("tag.cap = 1\n");
    let capture = looked(&sandbox, "Body text");
    let refused = lines_of(&sandbox, &capture, "14-19", &["--tag", "a", "--tag", "b"]);
    assert_eq!(refused.code, 1, "{:?}", refused.stderr);
    assert_eq!(
        refused.stdout.lines().next(),
        Some(counts(0, 0, 0, 0, 1).as_str())
    );
    assert!(capture.exists() && record_of(&capture).exists());

    let broken = Sandbox::new("lines_close_fails");
    let capture = looked(&broken, "Body text");
    let folder = broken.dir.join("cache/bilbo/index");
    fs::create_dir_all(folder.join("models")).expect("a folder of someone else's");
    let run = lines_of(&broken, &capture, "14-19", &[]);
    let id = kept_id(&run);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        run.stdout.lines().next(),
        Some(counts(1, 0, 0, 0, 0).as_str())
    );
    assert_eq!(
        run.stderr,
        [
            format!("bilbo: kept {MANIFEST} as {id}"),
            format!(
                "bilbo: the search index was not updated: {} holds files that are not bilbo's index; bilbo will not touch it",
                folder.display()
            )
        ]
    );
    assert!(!capture.exists() && !record_of(&capture).exists());
}

#[test]
fn the_command_that_looks_again_is_written_for_a_shell_or_left_out() {
    let sandbox = Sandbox::new("lines_again");
    let provider = served(vec![page_reply(), page_reply(), page_reply(), page_reply()]);
    let url = format!("{}/manifest", provider.url());
    let capture = capture_of(&sandbox.run(&["remember", &url, "--look"]));
    rewrite(&record_of(&capture), "looked", "1000000000");
    let run = lines_of(&sandbox, &capture, "14-19", &[]);
    refused_with(
        &run,
        &format!(
            "the look of {url} is older than remember.look.old_after (24h); bilbo remember {url} --look looks again"
        ),
    );

    let spaced = sandbox.save("it's a page.html", MAIN_HTML);
    let capture = capture_of(&sandbox.look(&spaced));
    rewrite(&record_of(&capture), "looked", "1000000000");
    let run = lines_of(&sandbox, &capture, "14-19", &[]);
    let real = fs::canonicalize(&spaced).expect("a path");
    refused_with(
        &run,
        &format!(
            "the look of {MANIFEST} is older than remember.look.old_after (24h); bilbo remember {} --origin {MANIFEST} --look looks again",
            bilbo_cli::console::message::shell_word(real.to_str().expect("UTF-8"))
        ),
    );
    assert!(run.stderr[0].contains("'\\''"), "{:?}", run.stderr);

    let spaced_real = bilbo_cli::console::message::shell_word(real.to_str().expect("UTF-8"));
    for (extractor, columns) in [
        ("pdftotext 26.11.0", " --columns"),
        ("pdftotext", " --columns"),
        ("pdftotext 26.11.0 -layout", ""),
    ] {
        let capture = capture_of(&sandbox.run(&["remember", &url, "--look"]));
        rewrite(&record_of(&capture), "looked", "1000000000");
        rewrite(&record_of(&capture), "read", "pdf");
        rewrite(&record_of(&capture), "extractor", extractor);
        let run = lines_of(&sandbox, &capture, "14-19", &[]);
        refused_with(
            &run,
            &format!(
                "the look of {url} is older than remember.look.old_after (24h); bilbo remember {url} --look{columns} looks again"
            ),
        );
        let capture = capture_of(&sandbox.look(&spaced));
        rewrite(&record_of(&capture), "looked", "1000000000");
        rewrite(&record_of(&capture), "read", "pdf");
        rewrite(&record_of(&capture), "extractor", extractor);
        let run = lines_of(&sandbox, &capture, "14-19", &[]);
        refused_with(
            &run,
            &format!(
                "the look of {MANIFEST} is older than remember.look.old_after (24h); bilbo remember {spaced_real} --origin {MANIFEST} --look{columns} looks again"
            ),
        );
    }

    let odd = sandbox.save("a\nb.html", MAIN_HTML);
    let capture = capture_of(&sandbox.look(&odd));
    let record = fs::read_to_string(record_of(&capture)).expect("a record");
    assert!(record.contains("\nfile:\n"), "{record}");
    rewrite(&record_of(&capture), "looked", "1000000000");
    let run = lines_of(&sandbox, &capture, "14-19", &[]);
    refused_with(
        &run,
        &format!("the look of {MANIFEST} is older than remember.look.old_after (24h); look again"),
    );
}

#[test]
fn a_held_capture_named_without_lines_is_refused_with_its_count_and_never_kept_as_a_file() {
    let sandbox = Sandbox::new("lines_bare");
    let capture = looked(&sandbox, "Body text");
    let named = capture.to_str().expect("UTF-8");
    for extra in [
        &["--kind", "markdown"][..],
        &["--tag", "garden"][..],
        &[][..],
    ] {
        let mut argv = vec!["remember", named];
        argv.extend_from_slice(extra);
        let run = sandbox.run(&argv);
        refused_with(
            &run,
            &format!(
                "{named} is a capture a look holds: --lines <ranges> keeps its lines, and --lines 1-21 keeps it whole"
            ),
        );
    }
    assert!(capture.exists() && record_of(&capture).exists());
    assert!(!sandbox.dir.join("store").exists());

    let folder = sandbox.looks();
    let run = sandbox.run(&["remember", folder.to_str().expect("UTF-8"), "--follow"]);
    refused_with(
        &run,
        &format!(
            "{} is no capture of a look: --lines takes the path a look printed",
            folder.display()
        ),
    );
    assert_eq!(
        fs::read_to_string(sandbox.dir.join("config/config.toml")).expect("the config"),
        ""
    );

    let outside = sandbox.save("outside.md", "# Outside\nkept nowhere\n");
    let link = folder.join("outside.md");
    std::os::unix::fs::symlink(&outside, &link).expect("a link");
    let run = sandbox.run(&["remember", link.to_str().expect("UTF-8")]);
    refused_with(
        &run,
        &format!(
            "{} is no capture of a look: --lines takes the path a look printed",
            link.display()
        ),
    );
    assert!(!sandbox.dir.join("store").exists());

    let (other, other_record) = plant_pair(
        &sandbox.looks(),
        "doc:Other",
        "# Other\ntext\n",
        1_000_000_000,
    );
    refused_with(
        &sandbox.run(&["remember", named]),
        &format!(
            "{named} is a capture a look holds: --lines <ranges> keeps its lines, and --lines 1-21 keeps it whole"
        ),
    );
    assert!(capture.exists() && record_of(&capture).exists());
    assert!(!other.exists() && !other_record.exists());
}

#[test]
fn look_or_origin_with_a_held_capture_is_refused_and_it_is_read_as_no_saved_file() {
    let sandbox = Sandbox::new("lines_origin");
    let capture = looked(&sandbox, "Body text");
    let named = capture.to_str().expect("UTF-8");
    let leave = |option: &str| {
        format!(
            "{named} is a capture a look holds, and its origin was given at the look: leave {option} out and give --lines"
        )
    };
    for (extra, option) in [
        (vec!["--origin", MANIFEST], "--origin"),
        (vec!["--look"], "--look"),
        (vec!["--origin", MANIFEST, "--look"], "--origin"),
        (vec!["--look", "--origin", MANIFEST], "--origin"),
        (vec!["--origin", "ftp://x"], "--origin"),
    ] {
        let mut argv = vec!["remember", named];
        argv.extend(extra);
        refused_with(&sandbox.run(&argv), &leave(option));
    }
    let record = record_of(&capture);
    refused_with(
        &sandbox.run(&[
            "remember",
            record.to_str().expect("UTF-8"),
            "--origin",
            MANIFEST,
        ]),
        &format!(
            "{} is no capture of a look: --lines takes the path a look printed",
            record.display()
        ),
    );
    let copy = sandbox.save(
        capture
            .file_name()
            .expect("a name")
            .to_str()
            .expect("UTF-8"),
        "Layer greens and browns.\n",
    );
    let run = sandbox.run(&["remember", &copy]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        run.stderr[0],
        format!("bilbo: nothing to keep: no kind claims a file under {copy}")
    );
    rewrite(&record, "looked", "1000000000");
    let run = sandbox.run(&["remember", named, "--look"]);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert!(
        run.stderr[0].starts_with(&format!("bilbo: the look of {MANIFEST} is older than")),
        "{:?}",
        run.stderr
    );
}

struct Waited {
    sandbox: Sandbox,
    capture: std::path::PathBuf,
    stderr: Vec<String>,
}

fn written_while_it_waits(name: &str, again: impl Fn(&Sandbox, &Path, &[u8])) -> Waited {
    let sandbox = Sandbox::new(name);
    let capture = looked(&sandbox, "Body text");
    let record = record_of(&capture);
    let before = fs::read(&record).expect("a record");
    let vars = sandbox.vars();
    let settings = settings::load(
        &|name| vars.get(name).cloned(),
        &|path| fs::read(path),
        &bilbo_cli::kind_keys(),
        &bilbo_cli::provider_keys(),
    )
    .expect("settings");
    let writer = bilbo_store::segments::Store::open(
        &settings.layout(),
        settings.store.options(),
        &mut |_| {},
    )
    .expect("the store is free");
    let (said, heard) = std::sync::mpsc::channel();
    let target = capture.clone();
    let running = std::thread::spawn(move || by_hand::lines(vars, &target, "14-19", said));
    loop {
        let line = heard
            .recv_timeout(Duration::from_secs(20))
            .expect("the keep waits for the store");
        if line.contains("waiting for another bilbo to finish writing the store") {
            break;
        }
    }
    again(&sandbox, &record, &before);
    drop(writer);
    let (code, stderr) = running.join().expect("the run ends");
    assert_eq!(code, 0, "{stderr:?}");
    Waited {
        sandbox,
        capture,
        stderr,
    }
}

#[test]
fn a_keep_whose_record_a_later_look_replaced_leaves_the_pair() {
    let replacement = RefCell::new(Vec::new());
    let later = written_while_it_waits("lines_later", |_, record, _| {
        let recent = SystemTime::now() - Duration::from_secs(3600);
        let at = recent
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("a time");
        rewrite(record, "looked", &at.as_secs().to_string());
        *replacement.borrow_mut() = fs::read(record).expect("the replacement");
    });
    assert!(later.capture.exists());
    assert_eq!(
        fs::read(record_of(&later.capture)).expect("the later record"),
        *replacement.borrow()
    );
    let id = later
        .stderr
        .iter()
        .find_map(|line| line.strip_prefix(&format!("bilbo: kept {MANIFEST} as ")))
        .expect("a kept line")
        .to_owned();
    assert!(later.sandbox.entry(&id).contains(&"kept: 14-19".to_owned()));

    let same = written_while_it_waits("lines_same", |_, record, before| {
        fs::write(record, before).expect("the same bytes again");
    });
    assert!(!same.capture.exists() && !record_of(&same.capture).exists());

    let locked = written_while_it_waits("lines_lock", |sandbox, _, _| {
        let lock = sandbox.looks().join(".lock");
        fs::set_permissions(&lock, fs::Permissions::from_mode(0o644)).expect("a mode");
    });
    let record = record_of(&locked.capture);
    let lock = locked.sandbox.looks().join(".lock");
    assert!(locked.capture.exists() && record.exists());
    assert_eq!(
        locked.stderr.last().map(String::as_str),
        Some(
            format!(
                "bilbo: could not remove {}: {} is not a private file of this user in a folder of this user",
                record.display(),
                lock.display()
            )
            .as_str()
        )
    );
    assert!(
        locked
            .stderr
            .iter()
            .any(|line| line.starts_with(&format!("bilbo: kept {MANIFEST} as "))),
        "{:?}",
        locked.stderr
    );
}

#[test]
fn a_fetched_pdfs_progress_says_fetching_then_reading() {
    let sandbox = Sandbox::new("url_progress");
    let pdf = || by_hand::Pdf {
        when: Rc::new(std::cell::Cell::new(BEFORE_MIDNIGHT)),
        moves_to: None,
    };
    let provider = served(vec![
        bilbo_provider::Reply::answer(200, "%PDF-1.7\nsoil\n")
            .with_header("content-type", "application/pdf"),
        bilbo_provider::Reply::answer(200, "%PDF-1.7\nsoil\n")
            .with_header("content-type", "application/pdf"),
    ]);
    let url = format!("{}/papers/soil.pdf", provider.url());
    let (kept, spun) = by_hand::url(&sandbox, &url, false, pdf());
    assert_eq!(kept.expect("kept").exit_code(), 0);
    assert_eq!(
        spun[..3],
        [
            format!("fetching {url}"),
            "reading the PDF".to_owned(),
            "indexing".to_owned()
        ]
    );
    let (looked, spun) = by_hand::url(&sandbox, &url, true, pdf());
    assert_eq!(looked.expect("looked").exit_code(), 0);
    assert_eq!(
        spun,
        [format!("fetching {url}"), "reading the PDF".to_owned()]
    );

    let odd = format!("{}/\u{202e}x", provider.url());
    let (failed, spun) = by_hand::url(&sandbox, &odd, true, pdf());
    assert!(failed.is_err());
    assert_eq!(spun, [format!("fetching {}/\\u{{202e}}x", provider.url())]);
}
