//! The rules of `exclude` through the program: what a pass keeps, forgets and says.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use bilbo_cli::console::settings;
use bilbo_store::entries::Entries;
use bilbo_store::id::Id;
use bilbo_store::labels::CaptureLabel;
use bilbo_store::layout::Layout;
use bilbo_store::segments::{Options, Store};

use crate::note_line;
use crate::notes;
use crate::runner::{self, Run};
use crate::sandbox;
use crate::scratch;

const SESSION: &str = "8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b";

const RESTRICTED: &str = "---\nsensitivity: restricted\n---\n# Walnut plan\n\nThe walnut bed.\n";
const PUBLIC: &str = "# Beet plan\n\nThe beet bed.\n";
const FIELD: &str = "[[exclude]]\nfield = \"sensitivity\"\nvalues = [\"restricted\"]\n";
const BY_FIELD: &str = "exclude names the field sensitivity with the value restricted";

fn tune(
    mut indexing: bilbo_cli::console::indexing::Indexing<'_>,
) -> bilbo_cli::console::indexing::Indexing<'_> {
    indexing.tokenizer = &runner::shared_tokenizer;
    indexing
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
    /// A notes folder, followed, under no rule.
    fn new(test: &str) -> Sandbox {
        let dir = scratch::scratch_dir(test);
        runner::claim(&dir);
        for folder in ["home", "config", "notes/private"] {
            fs::create_dir_all(dir.join(folder)).expect("create scratch");
        }
        let sandbox = Sandbox { dir };
        sandbox.configure("");
        sandbox
    }

    fn follow(&self) -> String {
        format!(
            "[[follow]]\npath = \"{}\"\nkind = \"markdown\"\n\n",
            self.path("notes").display()
        )
    }

    fn configure(&self, rules: &str) {
        self.config(&format!("{}{rules}", self.follow()));
    }

    fn config(&self, text: &str) {
        fs::write(self.dir.join("config/config.toml"), text).expect("a config file");
    }

    fn config_text(&self) -> String {
        fs::read_to_string(self.dir.join("config/config.toml")).expect("the config file")
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn rule(&self, name: &str) -> String {
        format!("[[exclude]]\npath = \"{}\"\n", self.path(name).display())
    }

    fn by_path(&self, name: &str) -> String {
        format!("exclude names the path {}", self.path(name).display())
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        sandbox::write(&path, text);
        fs::File::options()
            .write(true)
            .open(&path)
            .expect("open")
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .expect("backdate");
        path
    }

    fn vars(&self) -> HashMap<String, OsString> {
        let mut vars = scratch::vars(&self.dir);
        for (name, value) in [
            ("BILBO_SEARCH_WORKERS", "2"),
            ("BILBO_DIGEST_MARKDOWN_MOST", "6"),
            ("BILBO_DIGEST_SESSION_MOST", "6"),
            ("BILBO_DIGEST_NOTE_MOST", "6"),
            ("BILBO_DIGEST_CONVERSATION_MOST", "0"),
            ("BILBO_DIGEST_MARKDOWN_FLOOR", "0"),
            ("BILBO_DIGEST_SESSION_FLOOR", "0"),
            ("BILBO_DIGEST_NOTE_FLOOR", "0"),
            ("BILBO_DIGEST_CONVERSATION_FLOOR", "0"),
            ("BILBO_DIGEST_SESSION_OLD_AFTER", "36500d"),
            ("BILBO_DIGEST_SESSION_SUBAGENTS", "false"),
            ("BILBO_DIGEST_SESSION_PARTS", "false"),
            ("BILBO_DIGEST_NOTE_WIDTH", "300"),
            ("BILBO_DIGEST_SUMMARY_ENABLED", "true"),
        ] {
            vars.insert(name.to_owned(), OsString::from(value));
        }
        vars
    }

    fn run(&self, args: &[&str]) -> Run {
        let vars = self.vars();
        runner::bilbo_with(Rc::new(move |name| vars.get(name).cloned()), args, &tune)
    }

    fn refresh(&self) -> Run {
        let run = self.run(&["refresh"]);
        assert_eq!(run.code, 0, "{:?}", run.stderr);
        run
    }

    fn layout(&self) -> Layout {
        let vars = self.vars();
        settings::load(
            &|name| vars.get(name).cloned(),
            &|path| fs::read(path),
            &bilbo_cli::kind_keys(),
            &bilbo_cli::provider_keys(),
        )
        .expect("settings")
        .layout()
    }

    fn entry(&self, file: &Path) -> Option<Id> {
        let store =
            Store::open(&self.layout(), Options::default(), &mut |_| {}).expect("open the store");
        let label = CaptureLabel::file(file).expect("a label");
        store
            .by_capture(&label)
            .expect("a lookup")
            .map(|head| head.id)
    }

    /// What a search for `word` found, and how many entries it says it searched.
    fn recall(&self, word: &str) -> (Run, String) {
        let run = self.run(&["recall", word]);
        let searched = run
            .stderr
            .iter()
            .find(|line| line.starts_with("bilbo: searched "))
            .expect("the count of what was searched")
            .clone();
        (run, searched)
    }

    fn digest(&self, prompt: &str) -> String {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let hook = format!(
            "{{\"session_id\":\"00000000-0000-4000-8000-{next:012}\",\"prompt\":\"{prompt}\"}}"
        );
        let run = sandbox::run(self.vars(), &["digest"], hook.as_bytes(), None);
        assert_eq!(run.code, 0, "{:?}", run.stderr);
        run.stdout
    }

    /// A pass that was asked for while another bilbo held the store.
    fn ask_again(&self) {
        fs::write(self.layout().state.join("store.again"), b"1").expect("the flag");
    }
}

fn said(run: &Run, line: &str) -> bool {
    run.stderr.iter().any(|said| said == line)
}

fn totals(run: &Run) -> &str {
    run.stdout.lines().next().unwrap_or_default()
}

#[test]
fn a_restricted_document_never_reaches_the_store() {
    let sandbox = Sandbox::new("exclude-never-kept");
    let secret = sandbox.write("notes/walnut.md", RESTRICTED);
    let public = sandbox.write("notes/beet.md", PUBLIC);
    sandbox.configure(FIELD);

    let first = sandbox.refresh();
    assert_eq!(
        first.stderr,
        [format!("bilbo: excluded {}: {BY_FIELD}", secret.display())]
    );
    assert_eq!(
        totals(&first),
        "new 1, appended 0, new generation 0, unchanged 0, refused 0"
    );
    assert_eq!(sandbox.entry(&secret), None);
    assert!(sandbox.entry(&public).is_some());
    let (found, searched) = sandbox.recall("walnut");
    assert_eq!(found.stdout, "");
    assert_eq!(searched, "bilbo: searched 1 entry");
}

#[test]
fn an_entry_a_new_rule_names_leaves_recall_and_digest_at_the_next_pass() {
    let sandbox = Sandbox::new("exclude-sweep");
    let secret = sandbox.write(
        "notes/private/walnut.md",
        "# Walnut plan\n\nThe walnut bed.\n",
    );
    sandbox.write("notes/beet.md", PUBLIC);
    sandbox.refresh();
    let id = sandbox.entry(&secret).expect("kept under no rule");
    let line = note_line::line(id, "The walnut bed was asked about.", None, &[]);
    notes::noted(&sandbox.layout(), id, &[line]);
    sandbox.run(&["reindex"]);
    assert_eq!(sandbox.recall("walnut").1, "bilbo: searched 3 entries");
    assert!(sandbox.digest("walnut beet bed").contains("Walnut"));

    sandbox.configure(&sandbox.rule("notes/private"));
    let pass = sandbox.refresh();
    let why = sandbox.by_path("notes/private");
    assert_eq!(
        pass.stderr,
        [
            format!("bilbo: excluded {}: {why}", secret.display()),
            format!(
                "bilbo: forgot {} and 1 entry belonging to it: {why}; once no rule names it, \
                 bilbo remember {} keeps it again",
                secret.display(),
                secret.display()
            ),
        ]
    );
    assert_eq!(
        totals(&pass),
        "new 0, appended 0, new generation 0, unchanged 1, refused 0"
    );
    let (found, searched) = sandbox.recall("walnut");
    assert_eq!(found.stdout, "");
    assert_eq!(searched, "bilbo: searched 1 entry");
    assert_eq!(found.stderr.len(), 2, "{:?}", found.stderr);
    let listed = sandbox.digest("walnut beet bed");
    assert!(listed.contains("Beet"), "{listed}");
    assert!(
        !listed.contains("Walnut") && !listed.contains("walnut"),
        "{listed}"
    );

    let again = sandbox.refresh();
    assert_eq!(
        again.stderr,
        [format!("bilbo: excluded {}: {why}", secret.display())]
    );
}

#[test]
fn a_rule_that_names_nothing_there_and_a_rule_over_a_follow_say_so() {
    let sandbox = Sandbox::new("exclude-said");
    let public = sandbox.write("notes/beet.md", PUBLIC);
    sandbox.configure(&sandbox.rule("notes/gone"));
    let pass = sandbox.refresh();
    assert_eq!(
        pass.stderr,
        [format!(
            "bilbo: exclude names {}: no such file or folder",
            sandbox.path("notes/gone").display()
        )]
    );

    sandbox.configure(&sandbox.rule("notes"));
    let stopped = sandbox.run(&["refresh"]);
    assert_eq!(stopped.code, 1, "{:?}", stopped.stderr);
    let notes = sandbox.path("notes");
    assert_eq!(
        stopped.stderr,
        [format!(
            "bilbo: exclude names the path {}, which is or holds the followed {}: take one of the two out of the config",
            notes.display(),
            notes.display()
        )]
    );
    assert!(sandbox.entry(&public).is_some(), "nothing was forgotten");
}

#[test]
fn a_note_moved_into_an_excluded_folder_leaves_recall_when_its_follow_keeps_no_other() {
    let sandbox = Sandbox::new("exclude-left");
    let secret = sandbox.write("vault/secret.md", PUBLIC);
    let hazel = sandbox.write("vault/hazel.md", "# Hazel plan\n\nThe hazel hedge.\n");
    let vault = sandbox.path("vault");
    let follows = format!(
        "[[follow]]\npath = \"{}\"\nkind = \"markdown\"\n\n",
        vault.display()
    );
    sandbox.config(&follows);
    sandbox.refresh();
    fs::remove_file(&secret).expect("gone");
    fs::remove_file(&hazel).expect("gone");
    let rules = sandbox.rule("vault/secret.md");
    sandbox.config(&format!("{follows}{rules}"));

    let run = sandbox.refresh();
    let left = format!(
        "bilbo: recall still gives 1 entry whose file is gone from {}; a follow that keeps no file withdraws nothing",
        vault.display()
    );
    assert!(said(&run, &left), "{:?}", run.stderr);
    let (found, _) = sandbox.recall("hazel");
    assert_eq!(found.code, 0, "{:?}", found.stderr);

    sandbox.write(
        "vault/private/hazel.md",
        "# Hazel plan\n\nThe hazel hedge.\n",
    );
    let rules = format!("{rules}\n{}", sandbox.rule("vault/private"));
    sandbox.config(&format!("{follows}{rules}"));
    let run = sandbox.refresh();
    let withdrew = format!("bilbo: withdrew {}: its file is gone", hazel.display());
    assert!(
        run.stderr.iter().any(|line| line.starts_with(&withdrew)),
        "{:?}",
        run.stderr
    );
    assert!(
        !run.stderr
            .iter()
            .any(|line| line.contains("recall still gives")),
        "{:?}",
        run.stderr
    );
    let (found, _) = sandbox.recall("hazel");
    assert_eq!(found.code, 1, "{:?}", found.stdout);
}

#[test]
fn an_excluded_file_named_by_hand_says_which_rule_named_it() {
    let sandbox = Sandbox::new("exclude-by-hand");
    let secret = sandbox.write("notes/private/walnut.md", PUBLIC);
    sandbox.configure(&sandbox.rule("notes/private"));
    let why = sandbox.by_path("notes/private");

    let file = sandbox.run(&["remember", secret.to_str().expect("UTF-8")]);
    assert_eq!(file.code, 1);
    assert_eq!(
        file.stderr,
        [
            format!("bilbo: excluded {}: {why}", secret.display()),
            format!(
                "bilbo: nothing to keep: exclude leaves out {}",
                secret.display()
            ),
        ]
    );

    let private = sandbox.path("notes/private");
    let followed = sandbox.run(&["remember", private.to_str().expect("UTF-8"), "--follow"]);
    assert_eq!(followed.code, 1);
    assert_eq!(
        followed.stderr,
        [
            format!("bilbo: excluded {}: {why}", secret.display()),
            format!(
                "bilbo: nothing to keep: exclude leaves out every file under {}",
                private.display()
            ),
            format!(
                "bilbo: not saved as a follow: {why}, which is or holds {}",
                private.display()
            ),
        ]
    );
    assert_eq!(sandbox.config_text().matches("[[follow]]").count(), 1);
    assert_eq!(sandbox.entry(&secret), None);
}

#[test]
fn a_saved_page_from_an_excluded_file_is_refused() {
    let sandbox = Sandbox::new("exclude-page");
    let by_path = sandbox.write("notes/private/walnut.md", PUBLIC);
    let by_field = sandbox.write("saved.md", RESTRICTED);
    let unsure = sandbox.write(
        "unsure.md",
        "---\nsensitivity: [restricted\n---\n# Walnut\n",
    );
    sandbox.configure(&format!("{}\n{FIELD}", sandbox.rule("notes/private")));

    for (file, why) in [
        (&by_path, sandbox.by_path("notes/private")),
        (&by_field, BY_FIELD.to_owned()),
        (&unsure, "exclude cannot be judged: ".to_owned()),
    ] {
        for way in [&[][..], &["--look"]] {
            let file = file.to_str().expect("UTF-8");
            let mut args = vec!["remember", file, "--origin", "doc:walnut"];
            args.extend_from_slice(way);
            let run = sandbox.run(&args);
            assert_eq!(run.code, 1, "{args:?} {:?}", run.stderr);
            assert!(!run.stdout.contains("capture:"), "{args:?} {}", run.stdout);
            assert_eq!(run.stderr.len(), 1, "{args:?} {:?}", run.stderr);
            let start = format!("bilbo: refused doc:walnut: {why}");
            assert!(run.stderr[0].starts_with(&start), "{:?}", run.stderr);
        }
    }
    let looks = sandbox.layout().state.join("looks");
    let held = fs::read_dir(looks).map_or(0, |held| {
        held.filter_map(Result::ok)
            .filter(|file| file.path().extension().is_some_and(|ext| ext == "capture"))
            .count()
    });
    assert_eq!(held, 0, "no look holds what a rule names");
}

#[test]
fn a_pass_run_again_for_another_bilbo_sweeps_too() {
    for verb in ["note", "tag", "reindex", "forget"] {
        let sandbox = Sandbox::new(&format!("exclude-again-{verb}"));
        let secret = sandbox.write("notes/private/walnut.md", PUBLIC);
        let public = sandbox.write("notes/beet.md", PUBLIC);
        sandbox.refresh();
        let other = sandbox.entry(&public).expect("kept").to_string();
        sandbox.configure(&sandbox.rule("notes/private"));
        sandbox.ask_again();

        let run = match verb {
            "note" => {
                let run = sandbox::run(
                    sandbox.vars(),
                    &["remember", "-"],
                    b"The beet seeds are in the drawer.\n",
                    None,
                );
                Run {
                    code: run.code,
                    stdout: run.stdout,
                    stderr: run.stderr,
                }
            }
            "tag" => sandbox.run(&["tag", &other, "--add", "garden"]),
            "forget" => sandbox.run(&["forget", &other]),
            _ => sandbox.run(&["reindex"]),
        };

        assert_eq!(run.code, 0, "{verb}: {:?}", run.stderr);
        let forgot = format!("bilbo: forgot {}: ", secret.display());
        assert!(
            run.stderr.iter().any(|line| line.starts_with(&forgot)),
            "{verb}: {:?}",
            run.stderr
        );
    }
}

fn session_files(sandbox: &Sandbox) -> (PathBuf, PathBuf) {
    let project = sandbox.path("home/.claude/projects/-home-me-src-garden");
    let main = project.join(format!("{SESSION}.jsonl"));
    let child = project.join(format!("{SESSION}/subagents/agent-ad63c2b3c9e7a4b3d.jsonl"));
    fs::create_dir_all(child.parent().expect("a parent")).expect("a folder");
    sandbox::write(
        &main,
        include_bytes!(
            "../../../libs/entries/rust/fixtures/session/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl"
        ),
    );
    sandbox::write(
        &child,
        include_bytes!("../../../libs/entries/rust/fixtures/session/agent-ad63c2b3c9e7a4b3d.jsonl"),
    );
    sandbox::write(
        &child.with_extension("meta.json"),
        include_bytes!(
            "../../../libs/entries/rust/fixtures/session/agent-ad63c2b3c9e7a4b3d.meta.json"
        ),
    );
    (main, child)
}

#[test]
fn a_session_folder_can_be_excluded() {
    let sandbox = Sandbox::new("exclude-sessions");
    let (main, child) = session_files(&sandbox);
    let followed = format!(
        "[[follow]]\npath = \"{}\"\nkind = \"session\"\n\n",
        sandbox.path("home/.claude/projects").display()
    );
    sandbox.config(&followed);
    sandbox.refresh();
    assert!(sandbox.entry(&main).is_some() && sandbox.entry(&child).is_some());

    let project = "home/.claude/projects/-home-me-src-garden";
    sandbox.config(&format!("{followed}{}", sandbox.rule(project)));
    let pass = sandbox.refresh();
    let why = sandbox.by_path(project);
    assert!(
        said(&pass, &format!("bilbo: excluded 2 files: {why}")),
        "{:?}",
        pass.stderr
    );
    for file in [&main, &child] {
        let forgot = format!("bilbo: forgot {}: {why}; ", file.display());
        assert!(
            pass.stderr.iter().any(|line| line.starts_with(&forgot)),
            "{:?}",
            pass.stderr
        );
    }
    assert_eq!(sandbox.entry(&main), None);
    assert_eq!(sandbox.entry(&child), None);
}

#[test]
fn setup_and_follow_leave_exclude_tables_as_they_were() {
    let sandbox = Sandbox::new("exclude-config-bytes");
    sandbox.write("more/beet.md", PUBLIC);
    let tables = format!(
        "# kept out\n{}\n{FIELD}# the end of the rules\n",
        sandbox.rule("notes/private")
    );
    sandbox.configure(&tables);
    let before = sandbox.config_text();

    let more = sandbox.path("more");
    let followed = sandbox.run(&["remember", more.to_str().expect("UTF-8"), "--follow"]);
    assert_eq!(followed.code, 0, "{:?}", followed.stderr);
    let after = sandbox.config_text();
    assert!(after.starts_with(&before), "{after}");
    assert!(after.len() > before.len(), "{after}");

    sandbox.config(&tables);
    let mut vars = sandbox.vars();
    vars.insert("PATH".to_owned(), sandbox.path("none").into_os_string());
    let setup = sandbox::run_as(
        vars,
        &["setup"],
        bilbo_cli::console::env::Who::Nobody,
        Box::new(io::empty()),
        None,
    );
    let written = sandbox.config_text();
    assert!(written.starts_with(&tables), "{written}");
    assert!(
        written.contains("[[follow]]"),
        "{written} {:?}",
        setup.stderr
    );
}

#[test]
fn a_contradiction_at_close_leaves_what_the_verb_did_standing() {
    for verb in ["forget", "follow"] {
        let sandbox = Sandbox::new(&format!("exclude-at-close-{verb}"));
        let public = sandbox.write("notes/beet.md", PUBLIC);
        sandbox.write("more/hazel.md", "# Hazel plan\n\nThe hazel hedge.\n");
        sandbox.refresh();
        let kept = sandbox.entry(&public).expect("kept").to_string();
        sandbox.configure(&sandbox.rule("notes"));
        sandbox.ask_again();

        let more = sandbox.path("more");
        let run = match verb {
            "forget" => sandbox.run(&["forget", &kept]),
            _ => sandbox.run(&["remember", more.to_str().expect("UTF-8"), "--follow"]),
        };

        assert_eq!(run.code, 1, "{verb}: {:?}", run.stderr);
        let notes = sandbox.path("notes");
        let stopped = format!(
            "bilbo: exclude names the path {}, which is or holds the followed {}: take one of the two out of the config",
            notes.display(),
            notes.display()
        );
        assert!(said(&run, &stopped), "{verb}: {:?}", run.stderr);
        if verb == "forget" {
            assert!(run.stdout.starts_with("forgotten 1, "), "{:?}", run.stdout);
        } else {
            assert_eq!(
                sandbox.config_text().matches("[[follow]]").count(),
                2,
                "{:?}",
                run.stderr
            );
        }
    }
}

#[test]
fn a_rule_over_a_default_follow_says_how_to_replace_the_defaults() {
    let sandbox = Sandbox::new("exclude-default-follow");
    sandbox.config(&sandbox.rule("home/.codex"));

    let run = sandbox.run(&["refresh"]);

    assert_eq!(run.code, 1, "{:?}", run.stderr);
    let stopped = format!(
        "bilbo: {}, which is or holds the default follow {}: declare your follows with a \
         [[follow]] list in the config, which replaces the default ones",
        sandbox.by_path("home/.codex"),
        sandbox.path("home/.codex/sessions").display()
    );
    assert!(said(&run, &stopped), "{:?}", run.stderr);
}

#[test]
fn config_set_writes_exclude_and_refuses_beside_a_table() {
    let sandbox = Sandbox::new("exclude-config-set");
    sandbox.config("");
    let set = sandbox.run(&["config", "set", "exclude", "[{ path = \"/srv/private\" }]"]);
    assert_eq!(set.code, 0, "{:?}", set.stderr);
    let shown = sandbox.run(&["config", "exclude"]);
    assert_eq!(shown.stdout, "[{ path = \"/srv/private\" }]\n");

    sandbox.config(FIELD);
    let refused = sandbox.run(&["config", "set", "exclude", "[]"]);
    assert_ne!(refused.code, 0, "{:?}", refused.stdout);
    assert_eq!(sandbox.config_text(), FIELD);
}
