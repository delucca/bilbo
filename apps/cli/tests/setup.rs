use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use bilbo_cli::console::env::{Env, Who};
use bilbo_cli::console::outcome::Failure;
use bilbo_cli::console::settings;
use bilbo_cli::console::view::View;
use bilbo_store::layout::Layout;
use bilbo_store::segments::Store;

mod scratch;

struct Run {
    code: u8,
    stdout: String,
    stderr: Vec<String>,
    notices: Vec<String>,
}

fn bilbo(vars: HashMap<String, OsString>, args: &[&str]) -> Run {
    bilbo_as(vars, args, Who::Nobody, Box::new(io::empty()))
}

fn person(vars: HashMap<String, OsString>, args: &[&str], answers: &str) -> Run {
    bilbo_as(
        vars,
        args,
        Who::Person,
        Box::new(io::Cursor::new(answers.as_bytes().to_vec())),
    )
}

fn bilbo_as(
    vars: HashMap<String, OsString>,
    args: &[&str],
    who: Who,
    stdin: Box<dyn io::Read>,
) -> Run {
    let said = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&said);
    let mut env = Env {
        var: std::rc::Rc::new(move |name| vars.get(name).cloned()),
        stdin,
        who,
        program: None,
        notice: Box::new(move |message| {
            sink.lock().expect("notices").extend(message.plain_lines());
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
    let (code, stdout, lines) = match bilbo_cli::run(&argv, &mut env, settings) {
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
    };
    let notices = said.lock().expect("notices").clone();
    let mut stderr = notices.clone();
    stderr.extend(lines);
    Run {
        code,
        stdout,
        stderr,
        notices,
    }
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
        let dir = loop {
            let dir = scratch::scratch_dir(test);
            match fs::create_dir(&dir) {
                Ok(()) => break dir,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("{}: {error}", dir.display()),
            }
        };
        let sandbox = Sandbox { dir };
        for folder in ["home", "config"] {
            fs::create_dir_all(sandbox.dir.join(folder)).expect("create scratch");
        }
        sandbox
    }

    fn file(&self) -> PathBuf {
        self.dir.join("config/config.toml")
    }

    fn put(&self, text: &str) {
        fs::write(self.file(), text).expect("a config file");
    }

    fn vars(&self) -> HashMap<String, OsString> {
        scratch::vars(&self.dir)
    }

    fn notes(&self) -> PathBuf {
        self.dir.join("home/.local/share/bilbo/notes")
    }

    fn text(&self) -> String {
        fs::read_to_string(self.file()).expect("the config file")
    }

    fn bare(&self) -> (HashMap<String, OsString>, PathBuf) {
        let mut vars = self.vars();
        vars.remove("BILBO_CONFIG");
        let home = self.dir.join("xdg");
        fs::create_dir_all(&home).expect("a config home");
        vars.insert("XDG_CONFIG_HOME".to_owned(), home.clone().into_os_string());
        (vars, home.join("bilbo/config.toml"))
    }

    fn writes_though_read_only(&self) -> bool {
        let probe = self.dir.join("probe-write");
        fs::write(&probe, "").expect("a file");
        fs::set_permissions(&probe, fs::Permissions::from_mode(0o444)).expect("a mode");
        let writes = fs::OpenOptions::new().append(true).open(&probe).is_ok();
        fs::set_permissions(&probe, fs::Permissions::from_mode(0o644)).expect("a mode");
        let _ = fs::remove_file(&probe);
        writes
    }

    fn reads_though_closed(&self) -> bool {
        let probe = self.dir.join("probe-read");
        fs::create_dir_all(probe.join("inner")).expect("a folder");
        let _closed = Closed::new(&probe);
        fs::metadata(probe.join("inner")).is_ok()
    }
}

struct Closed(PathBuf);

impl Closed {
    fn new(folder: &std::path::Path) -> Closed {
        fs::set_permissions(folder, fs::Permissions::from_mode(0o000)).expect("a mode");
        Closed(folder.to_path_buf())
    }
}

impl Drop for Closed {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
    }
}

fn has_a_scheduler() -> bool {
    cfg!(any(target_os = "macos", target_os = "linux"))
}

#[test]
fn with_nothing_on_path_the_tools_are_skipped_and_nothing_is_started() {
    let sandbox = Sandbox::new("setup-nothing-on-path");
    sandbox.put("");
    let run = bilbo(sandbox.vars(), &["setup"]);
    let (scheduler, status, code) = if cfg!(target_os = "macos") {
        ("launchctl", "failed", 1)
    } else {
        ("systemctl", "skipped", 0)
    };
    let timers = if has_a_scheduler() {
        format!(
            "refresh-timer\t{status}\t{scheduler} is not on PATH\nderive-timer\t{status}\t{scheduler} is not on PATH\n"
        )
    } else {
        "refresh-timer\tskipped\tthis platform has neither launchd nor systemd\nderive-timer\tskipped\tthis platform has neither launchd nor systemd\n".to_owned()
    };
    let notes = sandbox.notes();
    assert_eq!(
        run.stdout,
        format!(
            "notes\tinstalled\tmade {} and followed it in {}, after the default follows it would replace\nclaude\tskipped\tclaude is not on PATH\ncodex\tskipped\tcodex is not on PATH\ncodex-hooks\tskipped\tthe codex step was skipped\nagy\tskipped\tagy is not on PATH\n{timers}",
            notes.display(),
            sandbox.file().display()
        ),
        "{:?}",
        run.stderr
    );
    assert_eq!(run.code, code, "{:?}", run.stderr);
    for folder in ["store", "state", "cache"] {
        assert!(!sandbox.dir.join(folder).exists(), "{folder} was made");
    }
}

#[test]
fn a_logs_folder_or_a_units_folder_inside_the_root_is_a_config_error() {
    if !has_a_scheduler() {
        return;
    }
    let sandbox = Sandbox::new("setup-inside-root");
    let root = sandbox.dir.join("store");
    let link = sandbox.dir.join("link");
    fs::create_dir_all(&root).expect("a root");
    symlink(&root, &link).expect("a link to the root");
    for logs in [root.join("library"), link.join("library")] {
        sandbox.put(&format!("setup.timer.logs = \"{}\"\n", logs.display()));
        let run = bilbo(sandbox.vars(), &["setup"]);
        assert_eq!(run.code, 2, "{logs:?}: {:?}", run.stderr);
        assert_eq!(run.stdout, "");
        assert_eq!(
            run.stderr,
            [format!(
                "bilbo: setup.timer.logs names {}, inside the store root {}, which holds only segments; set setup.timer.logs to a folder outside the root",
                logs.display(),
                root.display()
            )],
            "{logs:?}"
        );
        assert!(!root.join("library").exists(), "{logs:?}: nothing was made");
    }

    sandbox.put("");
    let home = sandbox.dir.join("home");
    let (above, units) = if cfg!(target_os = "macos") {
        (home.join("Library"), home.join("Library/LaunchAgents"))
    } else {
        (home.join(".config"), home.join(".config/systemd/user"))
    };
    let mut vars = sandbox.vars();
    vars.insert("BILBO_HOME".to_owned(), above.clone().into_os_string());
    let run = bilbo(vars, &["setup"]);
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: the units' folder {} is inside the store root {}, which holds only segments; set paths.root to a folder outside it",
            units.display(),
            above.display()
        )]
    );
    assert!(!units.exists(), "nothing was made");
}

const FOLLOWS: &str = "follow = []\n";

fn tree(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(&folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() && !path.is_symlink() {
                pending.push(path.clone());
            }
            found.push(path);
        }
    }
    found.sort();
    found
}

fn only_line(run: &Run) -> &str {
    assert_eq!(run.stdout, "", "no row");
    assert_eq!(run.stderr.len(), 1, "{:?}", run.stderr);
    &run.stderr[0]
}

#[test]
fn a_units_folder_or_a_home_the_settings_refuse_ends_setup() {
    if !has_a_scheduler() {
        return;
    }
    let sandbox = Sandbox::new("setup-refused-home");
    sandbox.put(&format!("{FOLLOWS}setup.notes = \"\"\n"));
    let root = sandbox.dir.join("store");
    let data = sandbox.dir.join("data");
    let mut base = sandbox.vars();
    base.insert("XDG_DATA_HOME".to_owned(), data.into_os_string());
    if cfg!(target_os = "macos") {
        base.insert(
            "BILBO_SETUP_CODEX_ENABLED".to_owned(),
            OsString::from("false"),
        );
    }
    let refused = |vars: HashMap<String, OsString>, said: &str, name: &str| {
        let before = tree(&sandbox.dir);
        let run = bilbo(vars, &["setup"]);
        assert_eq!(run.code, 2, "{name}: {:?}", run.stderr);
        assert_eq!(only_line(&run), format!("bilbo: {said}"), "{name}");
        assert_eq!(tree(&sandbox.dir), before, "{name}: nothing was made");
    };
    if cfg!(target_os = "macos") {
        let mut relative = base.clone();
        relative.insert("HOME".to_owned(), OsString::from("h"));
        refused(
            relative,
            "HOME is not an absolute path: h",
            "a relative HOME",
        );
        let dotted = format!("{}/home/../home", sandbox.dir.display());
        let mut with_dots = base.clone();
        with_dots.insert("HOME".to_owned(), OsString::from(&dotted));
        refused(
            with_dots,
            &format!("HOME has a . or .. component: {dotted}"),
            "a HOME with a dot-dot",
        );
        let mut unset = base.clone();
        unset.remove("HOME");
        refused(unset, "HOME is not set", "no HOME");
    } else {
        let sub = root.join("sub");
        fs::create_dir_all(&sub).expect("a folder in the root");
        let link = sandbox.dir.join("link");
        symlink(&sub, &link).expect("a link into the root");
        let through = format!("{}/link/..", sandbox.dir.display());
        let mut dotted = base.clone();
        dotted.insert("XDG_CONFIG_HOME".to_owned(), OsString::from(&through));
        refused(
            dotted,
            &format!("XDG_CONFIG_HOME has a . or .. component: {through}"),
            "an XDG_CONFIG_HOME with a dot-dot",
        );
        let mut unset = base.clone();
        unset.insert(
            "XDG_CONFIG_HOME".to_owned(),
            sandbox.dir.join("config-home").into_os_string(),
        );
        unset.remove("HOME");
        refused(
            unset.clone(),
            "HOME is not set",
            "no HOME for Codex's hooks",
        );
        unset.insert(
            "BILBO_SETUP_CODEX_ENABLED".to_owned(),
            OsString::from("false"),
        );
        let run = bilbo(unset, &["setup"]);
        assert_eq!(run.code, 0, "{:?}", run.stderr);
        assert!(
            run.stdout
                .contains("codex\tskipped\tsetup.codex.enabled is false")
        );
    }
}

#[test]
fn setups_checks_come_in_their_order_before_a_home_is_needed() {
    let sandbox = Sandbox::new("setup-check-order");
    sandbox.put(FOLLOWS);
    let root = sandbox.dir.join("store");
    let mut vars = sandbox.vars();
    vars.remove("HOME");
    vars.insert(
        "XDG_DATA_HOME".to_owned(),
        sandbox.dir.join("data").into_os_string(),
    );
    let run = bilbo(vars.clone(), &["setup", "--plugin", "relative"]);
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(
        only_line(&run),
        "bilbo: --plugin is not an absolute path: relative"
    );

    fs::create_dir_all(root.join("notes")).expect("a 0.20 root");
    let run = bilbo(vars.clone(), &["setup"]);
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(
        only_line(&run),
        format!(
            "bilbo: {}/notes belongs to bilbo 0.20; set BILBO_HOME or paths.root to another folder",
            root.display()
        )
    );
    fs::remove_dir(root.join("notes")).expect("the folder is taken away");

    if has_a_scheduler() {
        let logs = root.join("library");
        sandbox.put(&format!(
            "{FOLLOWS}setup.timer.logs = \"{}\"\n",
            logs.display()
        ));
        let run = bilbo(vars.clone(), &["setup"]);
        assert_eq!(run.code, 2, "{:?}", run.stderr);
        assert_eq!(
            only_line(&run),
            format!(
                "bilbo: setup.timer.logs names {}, inside the store root {}, which holds only segments; set setup.timer.logs to a folder outside the root",
                logs.display(),
                root.display()
            )
        );
        sandbox.put(FOLLOWS);
    }

    let run = bilbo(vars, &["setup"]);
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(only_line(&run), "bilbo: HOME is not set");
}

#[test]
fn a_folder_check_that_cannot_look_ends_setup_with_exit_2() {
    if !has_a_scheduler() {
        return;
    }
    let sandbox = Sandbox::new("setup-cannot-look");
    let (a, b) = (sandbox.dir.join("a"), sandbox.dir.join("b"));
    symlink(&b, &a).expect("a link");
    symlink(&a, &b).expect("a link back");
    let logs = a.join("x");
    sandbox.put(&format!(
        "{FOLLOWS}setup.timer.logs = \"{}\"\n",
        logs.display()
    ));
    let layout = Layout {
        root: sandbox.dir.join("store"),
        state: sandbox.dir.join("state/bilbo"),
        cache: sandbox.dir.join("cache/bilbo"),
    };
    let error =
        Store::is_inside_root(&layout, &logs).expect_err("a loop of links cannot be looked at");
    let Failure::Refused(text) = Failure::from(error) else {
        panic!("the store gives a refusal");
    };
    let run = bilbo(sandbox.vars(), &["setup"]);
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(only_line(&run), format!("bilbo: {text}"));
}

fn first_row(run: &Run) -> (String, String, String) {
    let line = run
        .stdout
        .lines()
        .next()
        .unwrap_or_else(|| panic!("a row: {:?} {}", run.stderr, run.code));
    let fields: Vec<&str> = line.split('\t').collect();
    assert_eq!(fields.len(), 3, "{line}");
    assert_eq!(fields[0], "notes");
    (
        fields[0].to_owned(),
        fields[1].to_owned(),
        fields[2].to_owned(),
    )
}

fn row(status: &str, detail: String) -> (String, String, String) {
    ("notes".to_owned(), status.to_owned(), detail)
}

fn follows_of(sandbox: &Sandbox) -> String {
    bilbo(sandbox.vars(), &["config", "follow"]).stdout
}

#[test]
fn a_fresh_home_gets_a_notes_folder_followed_after_the_defaults() {
    let sandbox = Sandbox::new("setup-notes-fresh");
    let (vars, config) = sandbox.bare();
    assert!(!config.exists());
    let notes = sandbox.notes();
    let run = bilbo(vars.clone(), &["setup"]);
    assert_eq!(
        first_row(&run),
        row(
            "installed",
            format!(
                "made {} and followed it in {}, after the default follows it would replace",
                notes.display(),
                config.display()
            )
        ),
        "{:?}",
        run.stderr
    );
    assert!(notes.is_dir());
    assert!(config.is_file(), "the first config file was made");
    let home = sandbox.dir.join("home");
    assert_eq!(
        bilbo(vars, &["config", "follow"]).stdout,
        format!(
            "[{{ path = \"{h}/.claude/projects\", kind = \"session\" }}, {{ path = \"{h}/.codex/sessions\", kind = \"session\" }}, {{ path = \"{n}\", kind = \"markdown\" }}]\n",
            h = home.display(),
            n = notes.display()
        )
    );
}

#[test]
fn a_second_run_keeps_the_notes_folder_and_writes_no_config() {
    let sandbox = Sandbox::new("setup-notes-second");
    sandbox.put("");
    bilbo(sandbox.vars(), &["setup"]);
    let held = fs::read(sandbox.file()).expect("the config");
    let run = bilbo(sandbox.vars(), &["setup"]);
    assert_eq!(
        first_row(&run),
        row(
            "kept",
            format!("{} is followed as markdown", sandbox.notes().display())
        )
    );
    assert_eq!(fs::read(sandbox.file()).expect("the config"), held);
}

fn follow_table(path: &std::path::Path) -> String {
    format!(
        "[[follow]]\npath = \"{}\"\nkind = \"markdown\"\n",
        path.display()
    )
}

#[test]
fn a_config_that_follows_a_markdown_folder_keeps_it() {
    let sandbox = Sandbox::new("setup-notes-own-folder");
    let mine = sandbox.dir.join("mine");
    fs::create_dir_all(&mine).expect("a folder");
    sandbox.put(&follow_table(&mine));
    let list = format!(
        "[{{ path = \"{}\", kind = \"markdown\" }}]\n",
        mine.display()
    );
    let run = bilbo(sandbox.vars(), &["setup"]);
    assert_eq!(
        first_row(&run),
        row(
            "kept",
            format!("{} is followed as markdown", mine.display())
        )
    );
    assert!(!sandbox.notes().exists(), "no second notes folder");
    assert_eq!(follows_of(&sandbox), list);

    let one = sandbox.dir.join("one.md");
    fs::write(&one, "# one\n").expect("a file");
    let gone = sandbox.dir.join("gone");
    for (name, follow) in [("a file", one), ("a folder that is gone", gone)] {
        sandbox.put(&follow_table(&follow));
        let run = bilbo(sandbox.vars(), &["setup"]);
        assert_eq!(
            first_row(&run),
            row(
                "installed",
                format!(
                    "made {} and followed it in {}",
                    sandbox.notes().display(),
                    sandbox.file().display()
                )
            ),
            "{name}: {:?}",
            run.stderr
        );
        assert_eq!(
            follows_of(&sandbox),
            format!(
                "[{{ path = \"{}\", kind = \"markdown\" }}, {{ path = \"{}\", kind = \"markdown\" }}]\n",
                follow.display(),
                sandbox.notes().display()
            ),
            "{name}"
        );
        assert!(sandbox.notes().is_dir(), "{name}: the folder is on disk");
        fs::remove_dir_all(sandbox.dir.join("home/.local"))
            .expect("the notes folder is taken away");
    }

    let real = sandbox.dir.join("data/notes");
    fs::create_dir_all(&real).expect("a folder");
    let link = sandbox.dir.join("notes-link");
    symlink(&real, &link).expect("a link");
    sandbox.put(&follow_table(&link));
    let run = bilbo(sandbox.vars(), &["setup"]);
    assert_eq!(
        first_row(&run),
        row(
            "kept",
            format!("{} is followed as markdown", link.display())
        ),
        "{:?}",
        run.stderr
    );
    assert!(!sandbox.notes().exists());
    assert_eq!(
        follows_of(&sandbox),
        format!(
            "[{{ path = \"{}\", kind = \"markdown\" }}]\n",
            link.display()
        ),
        "the follow is there as configured, and its target was not saved too"
    );

    if !sandbox.reads_though_closed() {
        let locked = sandbox.dir.join("locked");
        fs::create_dir_all(locked.join("notes")).expect("a folder");
        let follow = locked.join("notes");
        let text = follow_table(&follow);
        sandbox.put(&text);
        let _closed = Closed::new(&locked);
        let error = fs::metadata(&follow).expect_err("the folder cannot be looked at");
        let run = bilbo(sandbox.vars(), &["setup"]);
        assert_eq!(
            first_row(&run),
            row(
                "failed",
                format!("cannot read {}: {error}", follow.display())
            ),
            "{:?}",
            run.stderr
        );
        assert!(!sandbox.notes().exists(), "no second notes folder");
        assert_eq!(sandbox.text(), text);
    }
}

#[test]
fn a_notes_folder_named_is_made_and_followed_beside_the_one_there() {
    let sandbox = Sandbox::new("setup-notes-named");
    let mine = sandbox.dir.join("mine");
    fs::create_dir_all(&mine).expect("a folder");
    sandbox.put(&format!(
        "[[follow]]\npath = \"{}\"\nkind = \"markdown\"\n",
        mine.display()
    ));
    let other = sandbox.dir.join("other");
    let run = bilbo(
        sandbox.vars(),
        &["setup", "--notes", other.to_str().expect("UTF-8")],
    );
    assert_eq!(
        first_row(&run),
        row(
            "installed",
            format!(
                "made {} and followed it in {}",
                other.display(),
                sandbox.file().display()
            )
        ),
        "{:?}",
        run.stderr
    );
    assert!(other.is_dir());
    assert_eq!(
        follows_of(&sandbox),
        format!(
            "[{{ path = \"{}\", kind = \"markdown\" }}, {{ path = \"{}\", kind = \"markdown\" }}]\n",
            mine.display(),
            other.display()
        )
    );
}

#[test]
fn a_notes_folder_inside_the_root_is_a_config_error() {
    let sandbox = Sandbox::new("setup-notes-inside-root");
    sandbox.put(FOLLOWS);
    let root = sandbox.dir.join("store");
    let link = sandbox.dir.join("link");
    fs::create_dir_all(&root).expect("a root");
    symlink(&root, &link).expect("a link to the root");
    for notes in [root.join("notes"), link.join("notes")] {
        let run = bilbo(
            sandbox.vars(),
            &["setup", "--notes", notes.to_str().expect("UTF-8")],
        );
        assert_eq!(run.code, 2, "{:?}", run.stderr);
        assert_eq!(
            only_line(&run),
            format!(
                "bilbo: setup.notes names {}, inside the store root {}, which holds only segments; set setup.notes to a folder outside the root",
                notes.display(),
                root.display()
            )
        );
        assert!(
            !root.join("notes").exists(),
            "nothing was made under the root"
        );
    }
    let inside = root.join("mine");
    fs::create_dir_all(&inside).expect("a folder in the root");
    sandbox.put(&format!(
        "[[follow]]\npath = \"{}\"\nkind = \"markdown\"\n",
        inside.display()
    ));
    let run = bilbo(sandbox.vars(), &["setup"]);
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(
        only_line(&run),
        format!(
            "bilbo: the followed notes folder {} is inside the store root {}, which holds only segments; follow a notes folder outside the root",
            inside.display(),
            root.display()
        )
    );
}

#[test]
fn a_config_folder_inside_the_root_is_a_config_error() {
    let sandbox = Sandbox::new("setup-config-inside-root");
    let root = sandbox.dir.join("store");
    let mut vars = sandbox.vars();
    vars.remove("BILBO_CONFIG");
    vars.insert(
        "XDG_CONFIG_HOME".to_owned(),
        root.join("notes").into_os_string(),
    );
    vars.insert(
        "XDG_DATA_HOME".to_owned(),
        sandbox.dir.join("data").into_os_string(),
    );
    let run = bilbo(vars, &["setup"]);
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(
        only_line(&run),
        format!(
            "bilbo: the config file's folder {}/notes/bilbo is inside the store root {}, which holds only segments; set paths.root to a folder outside it",
            root.display(),
            root.display()
        )
    );
    assert!(!root.join("notes").exists(), "nothing was made in the root");
}

fn failed_line(run: &Run) -> String {
    let names: Vec<&str> = run
        .stdout
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let step = fields.next()?;
            (fields.next() == Some("failed")).then_some(step)
        })
        .collect();
    let (noun, them) = if names.len() == 1 {
        ("step", "it")
    } else {
        ("steps", "them")
    };
    format!(
        "bilbo: {} {noun} failed: {}; bilbo setup tries {them} again",
        names.len(),
        names.join(", ")
    )
}

#[test]
fn a_config_setup_cannot_write_fails_the_step_and_says_the_lines() {
    let sandbox = Sandbox::new("setup-config-read-only");
    if !sandbox.writes_though_read_only() {
        sandbox.put("");
        fs::set_permissions(sandbox.file(), fs::Permissions::from_mode(0o444)).expect("a mode");
        let notes = sandbox.notes();
        let run = bilbo(sandbox.vars(), &["setup"]);
        let config = sandbox.file().display().to_string();
        assert_eq!(
            first_row(&run),
            row(
                "failed",
                format!("cannot save the follow in {config}: it is read-only")
            ),
            "{:?}",
            run.stderr
        );
        let home = sandbox.dir.join("home");
        let table = |path: String, kind: &str| {
            [
                "bilbo: [[follow]]".to_owned(),
                format!("bilbo: path = \"{path}\""),
                format!("bilbo: kind = \"{kind}\""),
                "bilbo: ".to_owned(),
            ]
        };
        let mut wanted = vec![format!(
            "bilbo: cannot save the follow in {config}: it is read-only; add these lines to it:"
        )];
        wanted.extend(table(
            format!("{}/.claude/projects", home.display()),
            "session",
        ));
        wanted.extend(table(
            format!("{}/.codex/sessions", home.display()),
            "session",
        ));
        wanted.extend(table(notes.display().to_string(), "markdown"));
        wanted.pop();
        wanted.push(failed_line(&run));
        assert_eq!(run.stderr, wanted);
        assert_eq!(run.code, 1);
    }

    let inline = Sandbox::new("setup-config-inline");
    let other = inline.dir.join("other");
    fs::create_dir_all(&other).expect("a folder");
    inline.put(&format!(
        "follow = [{{ path = \"{}\", kind = \"session\" }}]\n",
        other.display()
    ));
    let run = bilbo(inline.vars(), &["setup"]);
    let config = inline.file().display().to_string();
    assert_eq!(
        first_row(&run),
        row(
            "failed",
            format!("cannot save the follow in {config}: it declares follow as an inline array")
        ),
        "{:?}",
        run.stderr
    );
    assert_eq!(
        run.stderr,
        [
            format!(
                "bilbo: cannot save the follow in {config}: it declares follow as an inline array; add this table to its follow array:"
            ),
            format!(
                "bilbo: {{ path = \"{}\", kind = \"markdown\" }}",
                inline.notes().display()
            ),
            failed_line(&run),
        ]
    );
    assert_eq!(run.code, 1);
}

#[test]
fn a_config_setup_cannot_write_that_follows_the_folder_is_kept() {
    let sandbox = Sandbox::new("setup-config-kept");
    let notes = sandbox.notes();
    fs::create_dir_all(&notes).expect("the notes folder");
    let text = format!(
        "[[follow]]\npath = \"{}\"\nkind = \"markdown\"\n",
        notes.display()
    );
    sandbox.put(&text);
    if !sandbox.writes_though_read_only() {
        fs::set_permissions(sandbox.file(), fs::Permissions::from_mode(0o444)).expect("a mode");
        let run = bilbo(sandbox.vars(), &["setup"]);
        assert_eq!(
            first_row(&run),
            row(
                "kept",
                format!("{} is followed as markdown", notes.display())
            )
        );
        assert_eq!(sandbox.text(), text);
    }

    let linked = Sandbox::new("setup-config-link");
    let notes = linked.notes();
    fs::create_dir_all(&notes).expect("the notes folder");
    let target = linked.dir.join("real.toml");
    fs::write(
        &target,
        text.replace(
            &sandbox.notes().display().to_string(),
            &notes.display().to_string(),
        ),
    )
    .expect("a target");
    symlink(&target, linked.file()).expect("a link");
    let before = (
        fs::read(&target).expect("the target"),
        fs::metadata(&target)
            .expect("meta")
            .modified()
            .expect("a time"),
    );
    let run = bilbo(linked.vars(), &["setup"]);
    assert_eq!(
        first_row(&run),
        row(
            "kept",
            format!("{} is followed as markdown", notes.display())
        )
    );
    assert!(linked.file().is_symlink(), "the link is still a link");
    assert_eq!(
        (
            fs::read(&target).expect("the target"),
            fs::metadata(&target)
                .expect("meta")
                .modified()
                .expect("a time")
        ),
        before
    );
}

#[test]
fn a_notes_folder_followed_as_another_kind_fails_the_step() {
    let sandbox = Sandbox::new("setup-notes-other-kind");
    let notes = sandbox.notes();
    let text = format!(
        "[[follow]]\npath = \"{}\"\nkind = \"session\"\n",
        notes.display()
    );
    sandbox.put(&text);
    let run = bilbo(sandbox.vars(), &["setup"]);
    assert_eq!(
        first_row(&run),
        row(
            "failed",
            format!(
                "{} is followed as session, and a notes folder is followed as markdown",
                notes.display()
            )
        )
    );
    assert_eq!(sandbox.text(), text);
    assert_eq!(run.code, 1);
}

#[test]
fn a_notes_folder_followed_with_no_kind_or_twice_is_decided_by_its_follows() {
    let sandbox = Sandbox::new("setup-notes-follows");
    let notes = sandbox.notes();
    fs::create_dir_all(&notes).expect("the notes folder");
    let table = |kind: Option<&str>| match kind {
        Some(kind) => format!(
            "[[follow]]\npath = \"{}\"\nkind = \"{kind}\"\n",
            notes.display()
        ),
        None => format!("[[follow]]\npath = \"{}\"\n", notes.display()),
    };
    let cases: Vec<(&str, String, &str, String)> = vec![
        (
            "no kind",
            table(None),
            "failed",
            format!(
                "{} is followed with no kind, and a notes folder is followed as markdown; give that follow kind = \"markdown\"",
                notes.display()
            ),
        ),
        (
            "markdown and session",
            format!("{}{}", table(Some("markdown")), table(Some("session"))),
            "failed",
            format!(
                "{} is followed as session, and a notes folder is followed as markdown",
                notes.display()
            ),
        ),
        (
            "markdown twice",
            format!("{}{}", table(Some("markdown")), table(Some("markdown"))),
            "kept",
            format!("{} is followed as markdown", notes.display()),
        ),
    ];
    for (name, text, status, detail) in cases {
        sandbox.put(&text);
        for _ in 0..2 {
            let run = bilbo(sandbox.vars(), &["setup"]);
            assert_eq!(first_row(&run), row(status, detail.clone()), "{name}");
            assert_eq!(sandbox.text(), text, "{name}");
        }
    }
}

#[test]
fn a_path_that_is_no_folder_fails_the_step_and_saves_no_follow() {
    let sandbox = Sandbox::new("setup-notes-no-folder");
    sandbox.put("");
    let file = sandbox.dir.join("not-a-folder");
    fs::write(&file, "x").expect("a file");
    let run = bilbo(
        sandbox.vars(),
        &["setup", "--notes", file.to_str().expect("UTF-8")],
    );
    assert_eq!(
        first_row(&run),
        row("failed", format!("{} is not a folder", file.display()))
    );
    assert_eq!(sandbox.text(), "");
    assert_eq!(run.code, 1, "{:?}", run.stderr);

    let laid = Sandbox::new("setup-notes-no-folder-config-in-root");
    let xdg = laid.dir.join("xdg");
    let root = xdg.join("bilbo");
    let mut vars = laid.vars();
    vars.remove("BILBO_CONFIG");
    vars.insert("XDG_CONFIG_HOME".to_owned(), xdg.clone().into_os_string());
    vars.insert("BILBO_HOME".to_owned(), root.clone().into_os_string());
    vars.insert(
        "XDG_DATA_HOME".to_owned(),
        laid.dir.join("data").into_os_string(),
    );
    let outside = laid.dir.join("elsewhere");
    fs::write(&outside, "x").expect("a file");
    let run = bilbo(
        vars,
        &["setup", "--notes", outside.to_str().expect("UTF-8")],
    );
    assert_eq!(
        first_row(&run),
        row("failed", format!("{} is not a folder", outside.display()))
    );
    assert_eq!(run.stdout.lines().count(), 7, "{:?}", run.stderr);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert!(!root.exists(), "nothing was made in the root");

    let beneath = Sandbox::new("setup-notes-beneath-a-file");
    beneath.put("");
    let plain = beneath.dir.join("plain");
    fs::write(&plain, "x").expect("a file");
    let child = plain.join("child");
    let run = bilbo(
        beneath.vars(),
        &["setup", "--notes", child.to_str().expect("UTF-8")],
    );
    assert_eq!(
        first_row(&run),
        row("failed", format!("{} is not a folder", child.display())),
        "{:?}",
        run.stderr
    );
    assert_eq!(run.stdout.lines().count(), 7, "{:?}", run.stderr);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert!(plain.is_file(), "the file is as it was");
    assert_eq!(beneath.text(), "");
    assert!(!beneath.notes().exists(), "nothing was made");

    let kinded = Sandbox::new("setup-notes-no-folder-session");
    let file = kinded.dir.join("a-file");
    fs::write(&file, "x").expect("a file");
    kinded.put(&format!(
        "[[follow]]\npath = \"{}\"\nkind = \"session\"\n",
        file.display()
    ));
    let run = bilbo(
        kinded.vars(),
        &["setup", "--notes", file.to_str().expect("UTF-8")],
    );
    assert_eq!(
        first_row(&run),
        row("failed", format!("{} is not a folder", file.display()))
    );
    assert_eq!(run.code, 1, "{:?}", run.stderr);
}

#[test]
fn a_notes_folder_at_or_under_the_config_file_is_refused_before_anything_is_made() {
    let sandbox = Sandbox::new("setup-notes-at-config");
    let (vars, config) = sandbox.bare();
    for (name, folder, said) in [
        (
            "at",
            config.clone(),
            format!("{0} is the config file {0}", config.display()),
        ),
        (
            "under",
            config.join("sub"),
            format!(
                "{} is under the config file {}",
                config.join("sub").display(),
                config.display()
            ),
        ),
    ] {
        let run = bilbo(
            vars.clone(),
            &["setup", "--notes", folder.to_str().expect("UTF-8")],
        );
        assert_eq!(
            first_row(&run),
            row("failed", said),
            "{name}: {:?}",
            run.stderr
        );
        assert_eq!(
            run.stdout.lines().count(),
            7,
            "{name}: the other rows follow"
        );
        assert_eq!(run.code, 1, "{name}: {:?}", run.stderr);
        assert!(!config.exists(), "{name}: the config's path was made");
        assert!(
            !config.parent().expect("a folder").exists(),
            "{name}: the config's folder was made"
        );
    }
}

#[test]
fn an_empty_setup_notes_skips_the_step() {
    let sandbox = Sandbox::new("setup-notes-empty");
    sandbox.put("setup.notes = \"\"\n");
    let run = bilbo(sandbox.vars(), &["setup"]);
    assert_eq!(
        first_row(&run),
        row("skipped", "setup.notes is empty".to_owned())
    );
    assert!(!sandbox.notes().exists());
    assert_eq!(sandbox.text(), "setup.notes = \"\"\n");
}

#[test]
fn a_removal_does_not_ask_about_the_root() {
    let sandbox = Sandbox::new("setup-remove-root");
    sandbox.put(FOLLOWS);
    let root = sandbox.dir.join("store");
    fs::create_dir_all(root.join("notes")).expect("a 0.20 root");
    let setup = bilbo(sandbox.vars(), &["setup"]);
    assert_eq!(setup.code, 2, "{:?}", setup.stderr);
    let run = bilbo(sandbox.vars(), &["setup", "--remove"]);
    assert_ne!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(run.stdout.lines().count(), 6, "{}", run.stdout);
    assert!(
        run.stderr.iter().all(|line| !line.contains("0.20")),
        "{:?}",
        run.stderr
    );
    assert!(
        root.join("notes").is_dir(),
        "the removal wrote nothing there"
    );
    if has_a_scheduler() {
        let refused = Sandbox::new("setup-remove-no-home");
        refused.put(FOLLOWS);
        let mut vars = refused.vars();
        vars.remove("HOME");
        vars.remove("XDG_CONFIG_HOME");
        vars.insert(
            "XDG_DATA_HOME".to_owned(),
            refused.dir.join("data").into_os_string(),
        );
        let run = bilbo(vars, &["setup", "--remove"]);
        assert_eq!(
            run.stdout,
            "claude\tskipped\tclaude is not on PATH\ncodex-hooks\tskipped\tthe codex step was skipped\ncodex\tskipped\tcodex is not on PATH\nagy\tskipped\tagy is not on PATH\nrefresh-timer\tfailed\tHOME is not set\nderive-timer\tfailed\tHOME is not set\n",
            "{:?}",
            run.stderr
        );
        assert_eq!(run.code, 1, "{:?}", run.stderr);
        assert_eq!(
            run.stderr.last().map(String::as_str),
            Some(
                "bilbo: 2 steps failed: refresh-timer, derive-timer; bilbo setup --remove tries them again"
            )
        );
    }
}

#[test]
fn a_removal_with_notes_or_plugin_is_a_usage_error_whatever_the_config() {
    let sandbox = Sandbox::new("setup-remove-usage");
    sandbox.put("this is no toml [[[\n");
    for (flag, reason) in [
        ("--notes", "a removal leaves the notes folder"),
        ("--plugin", "a removal reads no plugin folder"),
    ] {
        let run = bilbo(sandbox.vars(), &["setup", "--remove", flag, "x"]);
        assert_eq!(run.code, 2, "{flag}: {:?}", run.stderr);
        assert_eq!(
            run.stderr[0],
            format!("bilbo: {flag} does not stand with --remove: {reason}"),
            "{flag}: {:?}",
            run.stderr
        );
        assert_eq!(
            run.stderr.last().map(String::as_str),
            Some("bilbo: see 'bilbo setup --help'"),
            "{flag}: {:?}",
            run.stderr
        );
        assert!(
            run.stderr.iter().all(|line| !line.contains("config.toml")),
            "{flag}: no line of the config error: {:?}",
            run.stderr
        );
    }
    let run = bilbo(sandbox.vars(), &["setup", "--remove"]);
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert!(
        run.stderr.iter().any(|line| line.contains("config.toml")),
        "{:?}",
        run.stderr
    );
}

mod saving {
    use std::path::{Path, PathBuf};

    use bilbo_cli::console::settings::{
        SETUP_AGY_ENABLED, SETUP_CLAUDE_ENABLED, SETUP_CODEX_ENABLED,
    };
    use bilbo_cli::setup::answers::{Read, Request, Saved, Saving, Stopped, Verify, save_with};
    use bilbo_cli::setup::ask::{Ai, AiNow, Answers, NotesNow, Now, SessionNow, ToolNow};
    use bilbo_entries::follows::Follow;
    use bilbo_settings::key::Origin;
    use std::collections::HashMap;
    use std::ffi::OsString;

    pub fn now(home: &Path) -> Now {
        let tool = |word, switch| ToolNow {
            word,
            switch,
            found: true,
            enabled: true,
            origin: Origin::Default,
        };
        let held = |path: &Path, kind: &str| Follow {
            path: path.to_path_buf(),
            kind: Some(kind.to_owned()),
        };
        Now {
            ask: false,
            root: PathBuf::from("/s/store"),
            shell: "/bin/sh".to_owned(),
            session: "session".to_owned(),
            markdown: "markdown".to_owned(),
            tools: [
                tool("claude", &SETUP_CLAUDE_ENABLED),
                tool("codex", &SETUP_CODEX_ENABLED),
                tool("agy", &SETUP_AGY_ENABLED),
            ],
            follow: Origin::Default,
            sessions: vec![SessionNow {
                word: "claude",
                path: home.join(".claude/projects"),
            }],
            list: vec![
                held(&home.join(".claude/projects"), "session"),
                held(&home.join(".codex/sessions"), "session"),
            ],
            own: home.join("notes"),
            notes: NotesNow {
                key: "setup.notes",
                origin: Origin::Default,
                variable: false,
                held: None,
                destination: None,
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
                offers: Vec::new(),
                way: None,
            },
        }
    }

    pub fn answers() -> Answers {
        Answers {
            asked: true,
            ai: Some(Ai {
                enabled: false,
                offer: None,
                program: None,
                names: None,
                command: None,
            }),
            ..Answers::default()
        }
    }

    type Vars = Box<dyn Fn(&str) -> Option<OsString>>;

    pub struct Wiring {
        run: Vars,
        unit: Vars,
        kinds: Vec<&'static bilbo_cli::console::settings::KindKey>,
        groups: Vec<&'static bilbo_cli::console::settings::Group>,
    }

    fn reader(vars: HashMap<String, OsString>) -> Vars {
        Box::new(move |name| vars.get(name).cloned())
    }

    impl Wiring {
        pub fn new(dir: &Path) -> Wiring {
            Wiring {
                run: reader(super::scratch::vars(dir)),
                unit: reader(super::scratch::vars(dir)),
                kinds: bilbo_cli::kind_keys(),
                groups: bilbo_cli::provider_keys(),
            }
        }

        pub fn unit_without_a_home(mut self, dir: &Path) -> Wiring {
            let mut vars = super::scratch::vars(dir);
            vars.remove("HOME");
            self.unit = reader(vars);
            self
        }
    }

    pub fn request<'a>(
        now: &'a Now,
        answers: &'a Answers,
        config: &'a Path,
        read: &'a Read,
        wiring: &'a Wiring,
        verify: &'a Verify<'a>,
    ) -> Request<'a> {
        Request {
            now,
            answers,
            config,
            read,
            table: &|follow| format!("[[follow]]\npath = \"{}\"\n", follow.path.display()),
            decide: &|_, _, _| None,
            verify,
            run: &*wiring.run,
            unit: &*wiring.unit,
            kinds: &wiring.kinds,
            groups: &wiring.groups,
        }
    }

    pub fn written(saved: &Result<Saved, Stopped>) -> bool {
        matches!(saved, Ok(Saved::Written { .. }))
    }

    pub fn hooked(saving: Saving) -> &'static str {
        match saving {
            Saving::Locking => "locking",
            Saving::Held => "held",
            Saving::Read => "read",
        }
    }

    pub fn call(
        config: &Path,
        read: &Read,
        answers: &Answers,
        hook: &mut dyn FnMut(Saving),
    ) -> Result<Saved, Stopped> {
        let dir = dir_of(config);
        let (now, wiring) = (now(&dir.join("home")), Wiring::new(dir));
        save_with(
            &request(&now, answers, config, read, &wiring, &|_| Ok(())),
            hook,
        )
    }

    pub fn plain(config: &Path, read: &Read) -> Result<Saved, Stopped> {
        call(config, read, &answers(), &mut |_| {})
    }

    pub fn dir_of(config: &Path) -> &Path {
        config
            .parent()
            .and_then(Path::parent)
            .expect("the sandbox's folder")
    }
}

#[test]
fn a_file_that_is_no_longer_the_read_is_left_as_it_is() {
    use bilbo_cli::setup::answers::{Read, Saving, Stopped};
    let sandbox = Sandbox::new("setup-save-changed");
    let config = sandbox.file();
    let read = |present: bool, text: &str| Read {
        present,
        bytes: text.as_bytes().to_vec(),
    };
    sandbox.put("# the read\n");
    let before = read(true, "# the read\n");
    fs::write(&config, "# another writer\n").expect("a write");
    assert_eq!(saving::plain(&config, &before), Err(Stopped::Changed));
    assert_eq!(sandbox.text(), "# another writer\n");

    fs::remove_file(&config).expect("removed");
    let absent = read(false, "");
    fs::write(&config, "").expect("an empty file");
    assert_eq!(saving::plain(&config, &absent), Err(Stopped::Changed));
    assert_eq!(sandbox.text(), "");

    let empty = read(true, "");
    fs::remove_file(&config).expect("removed");
    assert_eq!(saving::plain(&config, &empty), Err(Stopped::Changed));
    assert!(!config.exists());

    fs::write(&config, "# the read\n").expect("the read again");
    let changing = saving::call(&config, &before, &saving::answers(), &mut |saving| {
        if saving == Saving::Held {
            fs::write(&config, "# another, under the lock\n").expect("a change at Held");
        }
    });
    assert_eq!(changing, Err(Stopped::Changed));
    assert_eq!(sandbox.text(), "# another, under the lock\n");
    fs::write(&config, "# the read\n").expect("the read again");
    assert!(saving::written(&saving::plain(&config, &before)));
    assert!(sandbox.text().starts_with("# the read\n"));
    assert!(sandbox.text().contains("[derive]\nenabled = false\n"));
}

#[test]
fn two_saves_at_once_one_lands_and_the_other_refuses() {
    use bilbo_cli::setup::answers::{Read, Saved, Saving, Stopped};
    use bilbo_settings::edit;
    use std::sync::mpsc;
    use std::thread;
    let sandbox = Sandbox::new("setup-save-race");
    sandbox.put("# the read\n");
    let config = sandbox.file();
    let (held, holding) = mpsc::channel();
    let (go, waiting) = mpsc::channel::<()>();
    let (second_at_lock, second_waits) = mpsc::channel();
    let first_config = config.clone();
    let first = thread::spawn(move || {
        let read = Read {
            present: true,
            bytes: b"# the read\n".to_vec(),
        };
        let mut shut_out = false;
        let saved = saving::call(&first_config, &read, &saving::answers(), &mut |saving| {
            if saving == Saving::Held {
                let own = edit::lock_file(&first_config).expect("a handle of its own");
                shut_out = own.try_lock().is_err();
            }
            if saving == Saving::Read {
                held.send(()).expect("sent");
                waiting.recv().expect("let go");
            }
        });
        (saved, shut_out)
    });
    holding.recv().expect("the first holds the lock");
    let second_config = config.clone();
    let second = thread::spawn(move || {
        let read = Read {
            present: true,
            bytes: b"# the read\n".to_vec(),
        };
        let other = bilbo_cli::setup::ask::Answers {
            asked: true,
            switches: vec![("setup.agy.enabled", false)],
            ..bilbo_cli::setup::ask::Answers::default()
        };
        let mut shut_out = false;
        let saved = saving::call(&second_config, &read, &other, &mut |saving| {
            if saving == Saving::Locking {
                second_at_lock.send(saving::hooked(saving)).expect("sent");
            }
            if saving == Saving::Held {
                let own = edit::lock_file(&second_config).expect("a handle of its own");
                shut_out = own.try_lock().is_err();
            }
        });
        (saved, shut_out)
    });
    assert_eq!(second_waits.recv().expect("the second tries"), "locking");
    go.send(()).expect("let go");
    let (landed, shut_out) = first.join().expect("the first");
    assert!(shut_out, "the lock was free at the point it is held");
    let Ok(Saved::Written { bytes, .. }) = landed else {
        panic!("{landed:?}");
    };
    let (refused, second_shut_out) = second.join().expect("the second");
    assert_eq!(refused, Err(Stopped::Changed));
    assert!(
        second_shut_out,
        "the second's lock was free where it is held"
    );
    let text = sandbox.text();
    assert_eq!(bytes, text.as_bytes());
    assert!(text.starts_with("# the read\n"));
    assert!(text.contains("[derive]\nenabled = false\n"));
    assert!(!text.contains("setup.agy"));
}

#[test]
fn a_check_that_fails_makes_nothing_on_the_disk() {
    use bilbo_cli::console::outcome::Failure;
    use bilbo_cli::setup::answers::{Read, Stopped};
    let sandbox = Sandbox::new("setup-save-nothing");
    let config = sandbox.file();
    sandbox.put("# the read\n");
    let read = Read {
        present: true,
        bytes: b"# the read\n".to_vec(),
    };
    let home = sandbox.dir.join("home");
    let (now, answers) = (saving::now(&home), saving::answers());
    let unmade = |config: &std::path::Path| {
        let mut names: Vec<String> = fs::read_dir(config.parent().expect("a folder"))
            .expect("the folder")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        assert_eq!(names, ["config.toml"]);
    };

    let sentence = "the config file's folder is inside the store root, which holds only segments; set paths.root to a folder outside it".to_owned();
    let wiring = saving::Wiring::new(&sandbox.dir);
    let ended = bilbo_cli::setup::answers::save(&saving::request(
        &now,
        &answers,
        &config,
        &read,
        &wiring,
        &|_| Err(Failure::Config(sentence.clone())),
    ));
    assert_eq!(ended, Err(Stopped::Failed(Failure::Config(sentence))));
    unmade(&config);
    assert_eq!(sandbox.text(), "# the read\n");

    let wiring = saving::Wiring::new(&sandbox.dir).unit_without_a_home(&sandbox.dir);
    let refused = bilbo_cli::setup::answers::save(&saving::request(
        &now,
        &answers,
        &config,
        &read,
        &wiring,
        &|_| Ok(()),
    ));
    match refused {
        Err(Stopped::Refused(refusal)) => assert_eq!(
            refusal.reason,
            "the default of follow needs HOME, which is not set"
        ),
        other => panic!("{other:?}"),
    }
    unmade(&config);
    assert_eq!(sandbox.text(), "# the read\n");

    let mut unlisted = saving::now(&home);
    unlisted.list.pop();
    let wiring = saving::Wiring::new(&sandbox.dir);
    let refused = bilbo_cli::setup::answers::save(&saving::request(
        &unlisted,
        &answers,
        &config,
        &read,
        &wiring,
        &|_| Ok(()),
    ));
    match refused {
        Err(Stopped::Refused(refusal)) => {
            assert_eq!(refusal.reason, "follow: bilbo could not place it");
        }
        other => panic!("{other:?}"),
    }
    unmade(&config);
    assert_eq!(sandbox.text(), "# the read\n");

    let target = sandbox.dir.join("managed.toml");
    fs::write(&target, "# managed\n").expect("a target");
    fs::remove_file(&config).expect("removed");
    symlink(&target, &config).expect("a link");
    let linked = Read {
        present: true,
        bytes: b"# managed\n".to_vec(),
    };
    match saving::plain(&config, &linked) {
        Err(Stopped::Refused(refusal)) => assert_eq!(refusal.reason, "it is a symbolic link"),
        other => panic!("{other:?}"),
    }
    unmade(&config);
    assert_eq!(
        fs::read_to_string(&target).expect("the target"),
        "# managed\n"
    );
}

const TITLES: [&str; 5] = [
    "Which tools should get bilbo's plugin?",
    "Whose sessions should bilbo keep?",
    "Which folders of Markdown notes should bilbo read?",
    "Where should agents write new notes?",
    "Should a model write notes about your sessions?",
];

fn asked_in(run: &Run) -> Vec<usize> {
    run.stderr
        .iter()
        .filter_map(|line| {
            let first = line.trim_start_matches("bilbo: ");
            TITLES.iter().position(|title| *title == first)
        })
        .collect()
}

fn value_of(sandbox: &Sandbox, key: &str) -> String {
    bilbo(sandbox.vars(), &["config", key])
        .stdout
        .trim_end()
        .to_owned()
}

fn saved_line(sandbox: &Sandbox) -> String {
    format!("bilbo: saved the answers in {}", sandbox.file().display())
}

fn lock_file(sandbox: &Sandbox) -> PathBuf {
    sandbox.dir.join("config/config.toml.lock")
}

fn nothing_on_path_rows(notes: &str) -> String {
    let (scheduler, status) = if cfg!(target_os = "macos") {
        ("launchctl", "failed")
    } else {
        ("systemctl", "skipped")
    };
    let timers = if has_a_scheduler() {
        format!(
            "refresh-timer\t{status}\t{scheduler} is not on PATH\nderive-timer\t{status}\t{scheduler} is not on PATH\n"
        )
    } else {
        "refresh-timer\tskipped\tthis platform has neither launchd nor systemd\nderive-timer\tskipped\tthis platform has neither launchd nor systemd\n".to_owned()
    };
    format!(
        "{notes}\nclaude\tskipped\tclaude is not on PATH\ncodex\tskipped\tcodex is not on PATH\ncodex-hooks\tskipped\tthe codex step was skipped\nagy\tskipped\tagy is not on PATH\n{timers}"
    )
}

fn a_folder(sandbox: &Sandbox, name: &str) -> PathBuf {
    let folder = sandbox.dir.join(name);
    fs::create_dir_all(&folder).expect("a folder");
    folder.canonicalize().expect("a canonical folder")
}

#[test]
fn a_person_answers_each_question_and_the_answers_stand_in_the_config() {
    let sandbox = Sandbox::new("setup-person-all");
    sandbox.put("");
    let vault = a_folder(&sandbox, "vault");
    let answers = format!(
        "\n{}\n\n2\n2\ngarden\nshed\n\n/opt/keys/print 'a key'\n",
        vault.display()
    );
    let run = person(sandbox.vars(), &["setup"], &answers);
    assert_eq!(asked_in(&run), [1, 2, 3, 4], "{:?}", run.stderr);
    let d = sandbox.dir.display();
    let expected: Vec<String> = vec![
        "bilbo: Whose sessions should bilbo keep?".to_owned(),
        format!("bilbo: 1  Claude Code's, in {d}/home/.claude/projects: no session file yet", d = d),
        format!("bilbo: 2  Codex's, in {d}/home/.codex/sessions: no session file yet", d = d),
        "bilbo: Type the numbers, then Enter; 0 for none. An empty answer takes every folder listed.".to_owned(),
        "bilbo: bilbo keeps them in its store, on this machine.".to_owned(),
        "bilbo: Which folders of Markdown notes should bilbo read?".to_owned(),
        "bilbo: Type one folder's path, then Enter. An empty answer adds none.".to_owned(),
        "bilbo: bilbo reads these folders and writes no file in them; agents write in the notes folder alone.".to_owned(),
        "bilbo: Another folder?".to_owned(),
        "bilbo: Type its path, then Enter. An empty answer goes on.".to_owned(),
        "bilbo: Where should agents write new notes?".to_owned(),
        format!("bilbo: 1  {d}/home/.local/share/bilbo/notes, bilbo's own folder", d = d),
        format!("bilbo: 2  {d}/vault", d = d),
        "bilbo: Type 1 or 2, then Enter. An empty answer takes 1.".to_owned(),
        "bilbo: The note skill writes there and in no other folder.".to_owned(),
        "bilbo: Should a model write notes about your sessions?".to_owned(),
        "bilbo: 1  no".to_owned(),
        "bilbo: 2  yes, through Anthropic's API, with a key".to_owned(),
        "bilbo: 3  yes, through OpenAI's API, with a key".to_owned(),
        "bilbo: Type 1, 2 or 3, then Enter. An empty answer is no: bilbo sends nothing to a model.".to_owned(),
        "bilbo: With a yes, a timer can send the text of what you name next to a model of that provider, as it stops growing. The model writes notes, and summaries while they are on, and bilbo keeps them.".to_owned(),
        "bilbo: the model is claude-sonnet-5-5".to_owned(),
        "bilbo: change it with 'bilbo config set llm.anthropic.model <model>'".to_owned(),
        "bilbo: What may be sent?".to_owned(),
        "bilbo: Type words of a path, then Enter: a project's name, or a folder's. An entry's id names that one entry. An empty answer names none.".to_owned(),
        "bilbo: The words name every session whose file's path, or a folder it worked in, holds them, every Markdown file whose path holds them, in a folder's name or its own, and every entry tagged with them.".to_owned(),
        "bilbo: Another name?".to_owned(),
        "bilbo: An empty answer goes on.".to_owned(),
        "bilbo: Another name?".to_owned(),
        "bilbo: An empty answer goes on.".to_owned(),
        "bilbo: Which command prints the API key?".to_owned(),
        "bilbo: Type the command that prints the key, with its program's full path, then Enter: a timer's run has none of your shell's PATH. An empty answer saves none.".to_owned(),
        "bilbo: Never put the key itself in the command: the config file keeps the command as typed, and bilbo config prints it. Have the command read the key from a keychain or a private file.".to_owned(),
        format!("bilbo: saved the answers in {d}/config/config.toml", d = d),
    ];
    assert_eq!(run.notices, expected);
    let at = run
        .stderr
        .iter()
        .position(|line| *line == saved_line(&sandbox))
        .unwrap_or_else(|| panic!("the saved line: {:?}", run.stderr));
    assert!(run.stdout.starts_with("notes\t"), "{:?}", run.stdout);
    let order = [
        TITLES[1],
        TITLES[2],
        "Another folder?",
        TITLES[3],
        TITLES[4],
        "the model is claude-sonnet-5-5",
        "What may be sent?",
        "Another name?",
        "Which command prints the API key?",
    ];
    let places: Vec<usize> = order
        .iter()
        .map(|first| {
            run.stderr
                .iter()
                .position(|line| line.trim_start_matches("bilbo: ") == *first)
                .unwrap_or_else(|| panic!("{first}: {:?}", run.stderr))
        })
        .collect();
    assert!(
        places.windows(2).all(|pair| pair[0] < pair[1]),
        "{places:?}"
    );
    assert!(places[places.len() - 1] < at, "the saved line comes last");
    assert_eq!(
        value_of(&sandbox, "setup.notes"),
        vault.display().to_string()
    );
    assert_eq!(
        run.stdout,
        nothing_on_path_rows(&format!(
            "notes\tkept\t{} is followed as markdown",
            vault.display()
        ))
    );
    assert_eq!(value_of(&sandbox, "derive.enabled"), "true");
    assert_eq!(value_of(&sandbox, "llm.provider"), "anthropic");
    assert_eq!(value_of(&sandbox, "llm.anthropic.via"), "api");
    assert_eq!(value_of(&sandbox, "derive.in"), "[\"garden\", \"shed\"]");
    assert_eq!(
        value_of(&sandbox, "llm.anthropic.api.key_command"),
        "[\"/bin/sh\", \"-c\", \"/opt/keys/print 'a key'\"]"
    );
    let home = sandbox.dir.join("home");
    assert_eq!(
        value_of(&sandbox, "follow"),
        format!(
            "[{{ path = \"{h}/.claude/projects\", kind = \"session\" }}, {{ path = \"{h}/.codex/sessions\", kind = \"session\" }}, {{ path = \"{v}\", kind = \"markdown\" }}]",
            h = home.display(),
            v = vault.display()
        )
    );
}

struct Forbidden;

impl io::Read for Forbidden {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        panic!("setup read standard input")
    }
}

fn decided_config(sandbox: &Sandbox) -> String {
    let home = sandbox.dir.join("home");
    format!(
        "[setup]\nnotes = \"{n}\"\n\n[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = true\n\n[setup.agy]\nenabled = true\n\n[derive]\nenabled = false\n\n[[follow]]\npath = \"{h}/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"{h}/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"{n}\"\nkind = \"markdown\"\n",
        n = sandbox.notes().display(),
        h = home.display()
    )
}

#[test]
fn a_second_run_asks_nothing_says_nothing_and_writes_nothing() {
    let sandbox = Sandbox::new("setup-person-second");
    fs::create_dir_all(sandbox.notes()).expect("the notes folder");
    sandbox.put(&decided_config(&sandbox));
    let held = fs::read(sandbox.file()).expect("the config");
    let run = bilbo_as(sandbox.vars(), &["setup"], Who::Person, Box::new(Forbidden));
    assert!(
        !run.stderr
            .iter()
            .any(|line| line.contains("saved") || line.contains("no answer changed")),
        "{:?}",
        run.stderr
    );
    assert!(run.notices.is_empty(), "{:?}", run.notices);
    assert_eq!(fs::read(sandbox.file()).expect("the config"), held);
    assert!(!lock_file(&sandbox).exists());
    assert_eq!(
        run.stdout,
        nothing_on_path_rows(&format!(
            "notes\tkept\t{} is followed as markdown",
            sandbox.notes().display()
        ))
    );
}

#[test]
fn after_a_setup_with_nobody_only_the_last_question_is_put() {
    let sandbox = Sandbox::new("setup-person-after-nobody");
    sandbox.put("");
    bilbo(sandbox.vars(), &["setup"]);
    let before = fs::read_to_string(sandbox.file()).expect("the config");
    assert!(before.contains("[[follow]]"));
    let run = person(sandbox.vars(), &["setup"], "\n");
    assert_eq!(asked_in(&run), [4], "{:?}", run.stderr);
    assert!(run.stderr.contains(&saved_line(&sandbox)));
    let after = fs::read_to_string(sandbox.file()).expect("the config");
    assert!(after.starts_with(&before), "{after}");
    assert_eq!(&after[before.len()..], "\n[derive]\nenabled = false\n");
}

#[test]
fn one_answer_and_the_notes_folders_follow_are_one_write() {
    let sandbox = Sandbox::new("setup-person-one-write");
    let home = sandbox.dir.join("home");
    let sessions = format!(
        "[[follow]]\npath = \"{h}/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"{h}/.codex/sessions\"\nkind = \"session\"\n",
        h = home.display()
    );
    sandbox.put(&sessions);
    let run = person(sandbox.vars(), &["setup"], "\n");
    assert_eq!(asked_in(&run), [4], "{:?}", run.stderr);
    let after = sandbox.text();
    assert!(after.starts_with(&sessions), "{after}");
    assert!(after.contains("[derive]\nenabled = false\n"), "{after}");
    assert!(after.ends_with(&follow_table(&sandbox.notes())), "{after}");
    assert_eq!(
        first_row(&run),
        row("installed", format!("made {}", sandbox.notes().display())),
        "{:?}",
        run.stderr
    );
}

#[test]
fn a_run_with_nobody_asks_nothing_and_reads_no_input() {
    let sandbox = Sandbox::new("setup-nobody-no-input");
    sandbox.put("");
    let run = bilbo_as(sandbox.vars(), &["setup"], Who::Nobody, Box::new(Forbidden));
    assert!(run.notices.is_empty(), "{:?}", run.notices);
    assert_eq!(
        run.stdout,
        nothing_on_path_rows(&format!(
            "notes\tinstalled\tmade {} and followed it in {}, after the default follows it would replace",
            sandbox.notes().display(),
            sandbox.file().display()
        ))
    );
}

#[test]
fn a_machine_setup_would_refuse_is_asked_nothing() {
    if !has_a_scheduler() {
        return;
    }
    let sandbox = Sandbox::new("setup-person-refused");
    let root = sandbox.dir.join("store");
    fs::create_dir_all(&root).expect("a root");
    let logs = root.join("library");
    sandbox.put(&format!("setup.timer.logs = \"{}\"\n", logs.display()));
    let run = bilbo_as(sandbox.vars(), &["setup"], Who::Person, Box::new(Forbidden));
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: setup.timer.logs names {}, inside the store root {}, which holds only segments; set setup.timer.logs to a folder outside the root",
            logs.display(),
            root.display()
        )]
    );
}

#[test]
fn no_sessions_and_no_folder_leaves_the_notes_folder_alone_followed() {
    let sandbox = Sandbox::new("setup-person-none");
    sandbox.put("");
    let run = person(sandbox.vars(), &["setup"], "0\n\n\n");
    assert_eq!(asked_in(&run), [1, 2, 4], "{:?}", run.stderr);
    assert_eq!(
        value_of(&sandbox, "follow"),
        format!(
            "[{{ path = \"{}\", kind = \"markdown\" }}]",
            sandbox.notes().display()
        )
    );
    assert_eq!(
        first_row(&run),
        row("installed", format!("made {}", sandbox.notes().display()))
    );
}

#[test]
fn typing_2_at_question_4_makes_that_folder_the_destination() {
    let sandbox = Sandbox::new("setup-person-destination");
    sandbox.put("");
    let vault = a_folder(&sandbox, "vault");
    let run = person(
        sandbox.vars(),
        &["setup"],
        &format!("\n{}\n\n2\n\n", vault.display()),
    );
    assert_eq!(asked_in(&run), [1, 2, 3, 4], "{:?}", run.stderr);
    assert_eq!(
        value_of(&sandbox, "setup.notes"),
        vault.display().to_string()
    );
    assert_eq!(
        first_row(&run),
        row(
            "kept",
            format!("{} is followed as markdown", vault.display())
        )
    );
    assert!(!sandbox.notes().exists(), "bilbo's own folder was made");
}

#[test]
fn a_followed_folder_reached_through_a_link_in_the_root_is_no_destination() {
    let sandbox = Sandbox::new("setup-person-link");
    let root = sandbox.dir.join("store");
    fs::create_dir_all(&root).expect("a root");
    let outside = a_folder(&sandbox, "outside");
    let link = root.join("link");
    symlink(&outside, &link).expect("a link");
    let own = a_folder(&sandbox, "own");
    let home = sandbox.dir.join("home");
    sandbox.put(&format!(
        "[setup]\nnotes = \"{own}\"\n\n[[follow]]\npath = \"{h}/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"{link}\"\nkind = \"markdown\"\n",
        own = own.display(),
        h = home.display(),
        link = link.display()
    ));
    let run = person(sandbox.vars(), &["setup", "--ask"], "\n\n2\n1\n\n");
    let warned: Vec<&String> = run
        .stderr
        .iter()
        .filter(|line| line.contains("inside the store root"))
        .collect();
    assert_eq!(warned.len(), 1, "{:?}", run.stderr);
    assert_eq!(asked_in(&run), [1, 2, 3, 3, 4], "{:?}", run.stderr);
    assert_eq!(
        value_of(&sandbox, "setup.notes"),
        sandbox.notes().display().to_string()
    );
    assert!(sandbox.text().contains(&link.display().to_string()));
}

#[test]
fn the_end_of_input_after_any_answer_leaves_the_machine_as_it_was() {
    let sandbox = Sandbox::new("setup-person-ended");
    let vault = a_folder(&sandbox, "vault");
    let lines = [
        String::new(),
        vault.display().to_string(),
        String::new(),
        "2".to_owned(),
        "2".to_owned(),
        "garden".to_owned(),
        String::new(),
        "/opt/keys/print x".to_owned(),
    ];
    let (vars, config) = sandbox.bare();
    for cut in 0..lines.len() {
        let answers: String = lines[..cut]
            .iter()
            .map(|line| format!("{line}\n"))
            .collect();
        let run = person(vars.clone(), &["setup"], &answers);
        assert_eq!(run.code, 0, "{cut}: {:?}", run.stderr);
        assert_eq!(run.stdout, "", "{cut}");
        assert_eq!(
            run.stderr.last().map(String::as_str),
            Some("bilbo: nothing saved and no step run: the input ended before the last answer"),
            "{cut}"
        );
        assert!(!config.exists(), "{cut}: a config was made");
        assert!(
            !PathBuf::from(format!("{}.lock", config.display())).exists(),
            "{cut}: a lock's file was made"
        );
        assert!(
            !sandbox.notes().exists(),
            "{cut}: the notes folder was made"
        );
    }
}

#[test]
fn a_config_the_answers_cannot_go_into_says_what_to_set_and_runs_no_step() {
    let hand = |sandbox: &Sandbox| -> Vec<String> {
        let home = sandbox.dir.join("home");
        [
            "derive.enabled = false".to_owned(),
            "add these lines to it:".to_owned(),
            "[[follow]]".to_owned(),
            format!("path = \"{}/.claude/projects\"", home.display()),
            "kind = \"session\"".to_owned(),
            String::new(),
            "[[follow]]".to_owned(),
            format!("path = \"{}/.codex/sessions\"", home.display()),
            "kind = \"session\"".to_owned(),
            String::new(),
            "[[follow]]".to_owned(),
            format!("path = \"{}\"", sandbox.notes().display()),
            "kind = \"markdown\"".to_owned(),
        ]
        .to_vec()
    };
    let sandbox = Sandbox::new("setup-person-no-write");
    let target = sandbox.dir.join("managed.toml");
    fs::write(&target, "# managed\n").expect("a target");
    symlink(&target, sandbox.file()).expect("a link");
    let run = person(sandbox.vars(), &["setup"], "\n\n\n");
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    let said = format!(
        "bilbo: cannot save the answers in {}: it is a symbolic link; set them by hand:",
        sandbox.file().display()
    );
    let at = run
        .stderr
        .iter()
        .position(|line| *line == said)
        .unwrap_or_else(|| panic!("{:?}", run.stderr));
    let details: Vec<String> = run.stderr[at + 1..]
        .iter()
        .map(|line| line.trim_start_matches("bilbo: ").to_owned())
        .collect();
    assert_eq!(details, hand(&sandbox));
    assert!(!sandbox.notes().exists(), "the notes folder was made");
    assert_eq!(
        fs::read_to_string(&target).expect("the target"),
        "# managed\n"
    );

    let split = details
        .iter()
        .position(|line| line == "add these lines to it:")
        .expect("the tables' lead");
    let mut by_hand = String::from("# managed\n");
    for line in &details[..split] {
        by_hand.push_str(&format!("{line}\n"));
    }
    for line in &details[split + 1..] {
        by_hand.push_str(&format!("{line}\n"));
    }
    fs::write(&target, by_hand).expect("the lines set by hand");
    let again = person(sandbox.vars(), &["setup"], "");
    assert!(again.notices.is_empty(), "{:?}", again.notices);
    let home = sandbox.dir.join("home");
    assert_eq!(
        value_of(&sandbox, "follow"),
        format!(
            "[{{ path = \"{h}/.claude/projects\", kind = \"session\" }}, {{ path = \"{h}/.codex/sessions\", kind = \"session\" }}, {{ path = \"{n}\", kind = \"markdown\" }}]",
            h = home.display(),
            n = sandbox.notes().display()
        )
    );
    assert_eq!(value_of(&sandbox, "derive.enabled"), "false");
    assert_eq!(
        first_row(&again),
        row("installed", format!("made {}", sandbox.notes().display()))
    );

    let readonly = Sandbox::new("setup-person-read-only");
    if !readonly.writes_though_read_only() {
        readonly.put("");
        fs::set_permissions(readonly.file(), fs::Permissions::from_mode(0o444)).expect("a mode");
        let run = person(readonly.vars(), &["setup"], "\n\n\n");
        assert_eq!(run.code, 2, "{:?}", run.stderr);
        assert_eq!(run.stdout, "");
        let said = format!(
            "bilbo: cannot save the answers in {}: it is read-only; set them by hand:",
            readonly.file().display()
        );
        let at = run
            .stderr
            .iter()
            .position(|line| *line == said)
            .unwrap_or_else(|| panic!("{:?}", run.stderr));
        let details: Vec<String> = run.stderr[at + 1..]
            .iter()
            .map(|line| line.trim_start_matches("bilbo: ").to_owned())
            .collect();
        assert_eq!(details, hand(&readonly));
        assert_eq!(readonly.text(), "");
    }
}

#[test]
fn a_key_the_file_holds_where_set_refuses_it_stops_the_whole_save() {
    let sandbox = Sandbox::new("setup-person-dotted");
    let vault = a_folder(&sandbox, "vault");
    let text = "derive.enabled = true\n";
    sandbox.put(text);
    let run = person(
        sandbox.vars(),
        &["setup", "--ask"],
        &format!("\n{}\n\n\n1\n", vault.display()),
    );
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert!(
        run.stderr.contains(&format!(
            "bilbo: cannot save the answers in {}: derive.enabled: line 1 sets it with a dotted key; set them by hand:",
            sandbox.file().display()
        )),
        "{:?}",
        run.stderr
    );
    assert_eq!(sandbox.text(), text);
}

struct Appending {
    answers: std::collections::VecDeque<&'static [u8]>,
    file: PathBuf,
}

impl io::Read for Appending {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let Some(answer) = self.answers.pop_front() else {
            return Ok(0);
        };
        if self.answers.is_empty() {
            fs::write(&self.file, "# another writer\n")?;
        }
        buffer[..answer.len()].copy_from_slice(answer);
        Ok(answer.len())
    }
}

#[test]
fn a_config_that_changed_while_setup_asked_is_not_written() {
    let sandbox = Sandbox::new("setup-person-changed");
    sandbox.put("");
    let reader = Appending {
        answers: std::collections::VecDeque::from([&b"\n"[..], b"\n", b"\n"]),
        file: sandbox.file(),
    };
    let run = bilbo_as(sandbox.vars(), &["setup"], Who::Person, Box::new(reader));
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr.last().map(String::as_str),
        Some("bilbo: the config changed while setup asked; run bilbo setup again")
    );
    assert!(!run.stderr.contains(&saved_line(&sandbox)));
    assert_eq!(sandbox.text(), "# another writer\n");
}

fn hand_written(sandbox: &Sandbox) -> (String, String) {
    let home = sandbox.dir.join("home");
    let codex = format!(
        "[[follow]]\npath = \"{}/.codex/sessions\"\nkind = \"session\"\n\n",
        home.display()
    );
    let text = format!(
        "# mine\n[store]\nseal_at = \"8 MiB\" # why\n\n[setup]\nnotes = '{n}'\n\n[derive]\nenabled = false # no\n\n[[follow]]\npath = \"{h}/.claude/projects\"\nkind = \"session\"\n\n# the codex one\n{codex}[[follow]]\npath = '{n}'\nkind = \"markdown\"\n",
        n = sandbox.notes().display(),
        h = home.display()
    );
    (text, codex)
}

#[test]
fn ask_changes_only_what_was_answered() {
    let sandbox = Sandbox::new("setup-person-ask-change");
    fs::create_dir_all(sandbox.notes()).expect("the notes folder");
    let (text, codex) = hand_written(&sandbox);
    sandbox.put(&text);
    let run = person(sandbox.vars(), &["setup", "--ask"], "1\n\n\n");
    assert!(
        run.stderr.contains(&saved_line(&sandbox)),
        "{:?}",
        run.stderr
    );
    assert_eq!(sandbox.text(), text.replace(&codex, ""));
}

#[test]
fn ask_with_nothing_changed_says_so_and_takes_no_lock() {
    let sandbox = Sandbox::new("setup-person-ask-nothing");
    fs::create_dir_all(sandbox.notes()).expect("the notes folder");
    let (text, _) = hand_written(&sandbox);
    sandbox.put(&text);
    let run = person(sandbox.vars(), &["setup", "--ask"], "\n\n\n");
    assert!(
        run.stderr.contains(&"bilbo: no answer changed".to_owned()),
        "{:?}",
        run.stderr
    );
    assert_eq!(sandbox.text(), text);
    assert!(!lock_file(&sandbox).exists());

    let bare = Sandbox::new("setup-person-ask-nothing-bare");
    let (vars, config) = bare.bare();
    let run = person(vars, &["setup", "--ask"], "\n\n\n");
    assert!(
        run.stderr.contains(&"bilbo: no answer changed".to_owned()),
        "{:?}",
        run.stderr
    );
    let (step, status, detail) = first_row(&run);
    assert_eq!((step.as_str(), status.as_str()), ("notes", "installed"));
    assert!(
        detail.starts_with(&format!(
            "made {} and followed it in",
            bare.notes().display()
        )),
        "{detail}"
    );
    assert!(config.is_file());
}

#[test]
fn ask_keeps_an_empty_notes_key_and_still_changes_the_last_answer() {
    let sandbox = Sandbox::new("setup-person-ask-empty-notes");
    sandbox.put("setup.notes = \"\"\n");
    let run = person(sandbox.vars(), &["setup", "--ask"], "\n\n\n2\ngarden\n\n\n");
    assert!(
        run.stderr.contains(&saved_line(&sandbox)),
        "{:?}",
        run.stderr
    );
    assert_eq!(value_of(&sandbox, "setup.notes"), "");
    assert_eq!(value_of(&sandbox, "derive.enabled"), "true");
    assert_eq!(value_of(&sandbox, "llm.provider"), "anthropic");
    assert_eq!(
        first_row(&run),
        row("skipped", "setup.notes is empty".to_owned())
    );
    assert!(!sandbox.notes().exists());
}

#[test]
fn ask_with_remove_or_with_nobody_is_a_usage_error_also_over_a_config_error() {
    let sandbox = Sandbox::new("setup-ask-usage");
    for config in ["", "this is not toml ["] {
        sandbox.put(config);
        for (words, who, reason) in [
            (
                &["setup", "--ask", "--remove"][..],
                Who::Person,
                "--ask does not stand with --remove: a removal asks nothing",
            ),
            (
                &["setup", "--ask"],
                Who::Nobody,
                "--ask needs a person at a terminal; bilbo config set <key> <value> changes an answer anywhere",
            ),
        ] {
            let run = bilbo_as(sandbox.vars(), words, who, Box::new(Forbidden));
            assert_eq!(run.code, 2, "{words:?}: {:?}", run.stderr);
            assert_eq!(run.stdout, "");
            assert_eq!(run.stderr[0], format!("bilbo: {reason}"), "{words:?}");
            assert!(run.stderr[1].starts_with("bilbo: usage: bilbo setup [--ask]"));
        }
    }
}

#[test]
fn a_removal_reads_no_answer_with_a_person_there() {
    let sandbox = Sandbox::new("setup-person-remove");
    fs::create_dir_all(sandbox.notes()).expect("the notes folder");
    sandbox.put(&decided_config(&sandbox));
    let held = fs::read(sandbox.file()).expect("the config");
    let alone = bilbo(sandbox.vars(), &["setup", "--remove"]);
    let with = bilbo_as(
        sandbox.vars(),
        &["setup", "--remove"],
        Who::Person,
        Box::new(Forbidden),
    );
    assert!(asked_in(&with).is_empty());
    assert_eq!(
        (with.code, with.stdout, with.stderr),
        (alone.code, alone.stdout, alone.stderr)
    );
    assert_eq!(fs::read(sandbox.file()).expect("the config"), held);
}

#[test]
fn a_typed_folder_is_looked_at_on_the_disk() {
    let sandbox = Sandbox::new("setup-person-typed");
    sandbox.put("");
    let root = sandbox.dir.join("store");
    fs::create_dir_all(root.join("inside")).expect("a folder in the root");
    let file = sandbox.dir.join("a-file");
    fs::write(&file, "").expect("a file");
    let vault = a_folder(&sandbox, "vault");
    let link = sandbox.dir.join("link");
    symlink(&vault, &link).expect("a link");
    let missing = sandbox.dir.join("missing");
    let answers = format!(
        "\n{missing}\n{file}\n{inside}\nrelative/folder\n{link}\n\n\n\n",
        missing = missing.display(),
        file = file.display(),
        inside = root.join("inside").display(),
        link = link.display()
    );
    let run = person(sandbox.vars(), &["setup"], &answers);
    for said in [
        format!("bilbo: {} is not a folder", missing.display()),
        format!("bilbo: {} is not a folder", file.display()),
        format!(
            "bilbo: {} is inside the store root {}, which holds only segments",
            root.join("inside").display(),
            root.display()
        ),
        "bilbo: 'relative/folder' is not an absolute path".to_owned(),
    ] {
        assert_eq!(
            run.stderr.iter().filter(|line| **line == said).count(),
            1,
            "{said}: {:?}",
            run.stderr
        );
    }
    let follows = value_of(&sandbox, "follow");
    assert!(follows.contains(&format!(
        "path = \"{}\", kind = \"markdown\"",
        vault.display()
    )));
    assert!(!follows.contains(&link.display().to_string()), "{follows}");
}

#[test]
fn notes_already_in_the_notes_folder_are_said_with_their_count() {
    let sandbox = Sandbox::new("setup-person-count");
    sandbox.put("");
    let notes = sandbox.notes();
    fs::create_dir_all(&notes).expect("the notes folder");
    for name in ["one.md", "two.md", "plain.txt", ".hidden"] {
        fs::write(notes.join(name), "# a note\n").expect("a file");
    }
    let link = sandbox.dir.join("link");
    symlink(&notes, &link).expect("a link to the notes folder");
    let run = person(
        sandbox.vars(),
        &["setup", "--notes", &link.display().to_string()],
        "\n\n\n",
    );
    let written = value_of(&sandbox, "follow");
    assert!(
        written.contains(&format!(
            "path = \"{}\", kind = \"markdown\"",
            notes.display()
        )),
        "{written}"
    );
    assert!(!written.contains(&link.display().to_string()), "{written}");
    let line = format!(
        "bilbo: {} holds 2 Markdown files: bilbo's next refresh reads them",
        notes.display()
    );
    let saved = run
        .stderr
        .iter()
        .position(|said| *said == saved_line(&sandbox))
        .expect("the saved line");
    assert_eq!(run.stderr.get(saved - 1), Some(&line), "{:?}", run.stderr);

    let apart = Sandbox::new("setup-person-count-session");
    let home = apart.dir.join("home");
    let own = apart.notes();
    fs::create_dir_all(&own).expect("the notes folder");
    fs::write(own.join("one.md"), "# a note\n").expect("a file");
    apart.put(&format!(
        "[[follow]]\npath = \"{h}/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"{h}/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"{n}\"\nkind = \"session\"\n",
        h = home.display(),
        n = own.display()
    ));
    let run = person(apart.vars(), &["setup"], "\n");
    assert!(run.stderr.contains(&saved_line(&apart)), "{:?}", run.stderr);
    assert!(
        !run.stderr.iter().any(|said| said.contains("Markdown file")),
        "{:?}",
        run.stderr
    );

    let asking = Sandbox::new("setup-person-count-ask");
    let (vars, _) = asking.bare();
    fs::create_dir_all(asking.notes()).expect("the notes folder");
    fs::write(asking.notes().join("one.md"), "# a note\n").expect("a file");
    let run = person(vars, &["setup", "--ask"], "\n\n\n");
    assert!(run.stderr.contains(&"bilbo: no answer changed".to_owned()));
    assert!(
        !run.stderr.iter().any(|said| said.contains("Markdown file")),
        "{:?}",
        run.stderr
    );
}

#[test]
fn a_decided_run_over_notes_not_yet_followed_says_nothing() {
    let sandbox = Sandbox::new("setup-person-decided-notes");
    let home = sandbox.dir.join("home");
    sandbox.put(&format!(
        "[derive]\nenabled = false\n\n[[follow]]\npath = \"{h}/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"{h}/.codex/sessions\"\nkind = \"session\"\n",
        h = home.display()
    ));
    let notes = sandbox.notes();
    fs::create_dir_all(&notes).expect("the notes folder");
    fs::write(notes.join("one.md"), "# a note\n").expect("a note");
    let run = bilbo_as(sandbox.vars(), &["setup"], Who::Person, Box::new(Forbidden));
    assert!(
        !run.stderr
            .iter()
            .any(|line| line.contains("Markdown file") || line.contains("saved")),
        "{:?}",
        run.stderr
    );
    let (step, status, detail) = first_row(&run);
    assert_eq!((step.as_str(), status.as_str()), ("notes", "installed"));
    assert!(
        detail.starts_with(&format!("followed {}", notes.display())),
        "{detail}"
    );
}

#[test]
fn a_variable_that_sets_a_key_is_said_and_its_question_is_not_put() {
    let sandbox = Sandbox::new("setup-person-variable");
    fs::create_dir_all(sandbox.notes()).expect("the notes folder");
    let (text, _) = hand_written(&sandbox);
    sandbox.put(&text);
    let mut vars = sandbox.vars();
    vars.insert("BILBO_DERIVE_ENABLED".to_owned(), OsString::from("true"));
    let run = person(vars, &["setup", "--ask"], "\n\n\n");
    assert!(
        run.stderr.contains(
            &"bilbo: BILBO_DERIVE_ENABLED is set and wins over derive.enabled: setup leaves it and does not ask"
                .to_owned()
        ),
        "{:?}",
        run.stderr
    );
    assert!(!asked_in(&run).contains(&4));
    assert_eq!(sandbox.text(), text);
}

#[test]
fn question_5_says_what_a_timers_run_will_read() {
    let sandbox = Sandbox::new("setup-person-model");
    sandbox.put("[llm.anthropic]\nmodel = \"file-model\"\n");
    let mut vars = sandbox.vars();
    vars.insert(
        "BILBO_LLM_ANTHROPIC_MODEL".to_owned(),
        OsString::from("shell-model"),
    );
    let run = person(vars, &["setup"], "\n\n2\n\n\n");
    assert!(
        run.stderr
            .contains(&"bilbo: the model is file-model".to_owned()),
        "{:?}",
        run.stderr
    );
    assert!(!run.stderr.iter().any(|line| line.contains("shell-model")));

    let tool = Sandbox::new("setup-person-by-tool");
    tool.put("[derive]\nenabled = true\n\n[llm]\nprovider = \"openai\"\n\n[llm.openai]\nvia = \"tool\"\n");
    let run = person(tool.vars(), &["setup", "--ask"], &"\n".repeat(20));
    assert!(
        run.stderr
            .iter()
            .any(|line| line.ends_with("An empty answer keeps what is set now: openai by tool.")),
        "{:?}",
        run.stderr
    );

    let empty = Sandbox::new("setup-person-no-model");
    empty.put("[llm.anthropic]\nmodel = \"\"\n");
    let run = person(empty.vars(), &["setup"], "\n\n2\n\n\n");
    assert!(
        run.stderr
            .contains(&"bilbo: no model is set: llm.anthropic.model is empty".to_owned()),
        "{:?}",
        run.stderr
    );
}

#[test]
fn a_notes_flag_beside_an_added_folder_saves_the_notes_key() {
    let sandbox = Sandbox::new("setup-person-notes-flag");
    sandbox.put("");
    let vault = a_folder(&sandbox, "vault");
    let flagged = sandbox.dir.join("flagged");
    let run = person(
        sandbox.vars(),
        &["setup", "--notes", &flagged.display().to_string()],
        &format!("\n{}\n\n\n", vault.display()),
    );
    assert_eq!(asked_in(&run), [1, 2, 4], "{:?}", run.stderr);
    assert_eq!(
        value_of(&sandbox, "setup.notes"),
        flagged.display().to_string()
    );
    let follows = value_of(&sandbox, "follow");
    for folder in [&vault, &flagged] {
        assert!(
            follows.contains(&format!(
                "path = \"{}\", kind = \"markdown\"",
                folder.display()
            )),
            "{follows}"
        );
    }

    let none = Sandbox::new("setup-person-notes-flag-none");
    none.put("");
    let run = person(
        none.vars(),
        &["setup", "--notes", &flagged.display().to_string()],
        "\n\n\n",
    );
    assert_eq!(asked_in(&run), [1, 2, 4], "{:?}", run.stderr);
    assert!(!none.text().contains("notes ="), "{}", none.text());

    let held = Sandbox::new("setup-person-notes-flag-held");
    let same = a_folder(&held, "same");
    let vault = a_folder(&held, "vault");
    let text = format!("setup.notes = \"{}\"\n", same.display());
    held.put(&text);
    let run = person(
        held.vars(),
        &["setup", "--notes", &same.display().to_string()],
        &format!("\n{}\n\n\n", vault.display()),
    );
    assert!(run.stderr.contains(&saved_line(&held)), "{:?}", run.stderr);
    let after = held.text();
    assert!(after.starts_with(&text), "{after}");
    assert!(
        after.contains(&format!("path = \"{}\"", vault.display())),
        "{after}"
    );
}

#[test]
fn a_notes_flag_that_names_a_file_saves_nothing() {
    let sandbox = Sandbox::new("setup-person-notes-flag-file");
    sandbox.put("# mine\n");
    let vault = a_folder(&sandbox, "vault");
    let file = sandbox.dir.join("a-file");
    fs::write(&file, "").expect("a file");
    let run = person(
        sandbox.vars(),
        &["setup", "--notes", &file.display().to_string()],
        &format!("\n{}\n\n\n", vault.display()),
    );
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stdout, "");
    assert!(
        !run.stderr.contains(&saved_line(&sandbox)),
        "{:?}",
        run.stderr
    );
    assert_eq!(
        run.stderr.last(),
        Some(&format!("bilbo: {} is not a folder", file.display())),
        "{:?}",
        run.stderr
    );
    assert_eq!(sandbox.text(), "# mine\n");
}

#[test]
fn a_session_folder_that_cannot_be_listed_is_said_so() {
    let sandbox = Sandbox::new("setup-person-unlisted");
    sandbox.put("");
    if sandbox.reads_though_closed() {
        return;
    }
    let sessions = sandbox.dir.join("home/.claude/projects");
    fs::create_dir_all(sessions.join("inner")).expect("folders");
    let line = |run: &Run| {
        run.stderr
            .iter()
            .find(|line| line.contains("Claude Code's, in"))
            .cloned()
            .unwrap_or_default()
    };
    {
        let _closed = Closed::new(&sessions);
        let run = person(sandbox.vars(), &["setup"], "");
        assert!(line(&run).ends_with(": cannot be read"), "{:?}", run.stderr);
    }
    let _closed = Closed::new(&sessions.join("inner"));
    let run = person(sandbox.vars(), &["setup"], "");
    assert!(
        line(&run).ends_with(": no session file yet, 1 not read"),
        "{:?}",
        run.stderr
    );
}

#[test]
fn bilbos_own_folder_is_not_suggested_when_a_variable_names_the_notes_folder() {
    let sandbox = Sandbox::new("setup-person-own-folder");
    let own = a_folder(&sandbox, "home/.local/share/bilbo/notes");
    let other = a_folder(&sandbox, "other");
    sandbox.put(&format!("setup.suggest = [\"{}\"]\n", own.display()));
    let mut vars = sandbox.vars();
    vars.insert("BILBO_SETUP_NOTES".to_owned(), other.into_os_string());
    let run = person(vars, &["setup"], "\n");
    assert!(
        run.stderr
            .iter()
            .any(|line| line == "bilbo: Which folders of Markdown notes should bilbo read?"),
        "{:?}",
        run.stderr
    );
    assert!(
        !run.stderr
            .iter()
            .any(|line| line.contains(&own.display().to_string())),
        "{:?}",
        run.stderr
    );
}

#[test]
fn question_3_lists_obsidians_vaults_and_the_usual_folders_that_are_there() {
    let sandbox = Sandbox::new("setup-person-suggestions");
    sandbox.put("");
    let first = a_folder(&sandbox, "alpha");
    let documents = a_folder(&sandbox, "home/Documents/zeta");
    let notes = a_folder(&sandbox, "home/Notes");
    let settings = if cfg!(target_os = "macos") {
        sandbox
            .dir
            .join("home/Library/Application Support/obsidian")
    } else {
        sandbox.dir.join("home/.config/obsidian")
    };
    fs::create_dir_all(&settings).expect("obsidian's folder");
    fs::write(
        settings.join("obsidian.json"),
        format!(
            "{{\"vaults\":{{\"a\":{{\"path\":\"{}\"}},\"b\":{{\"path\":\"{}\"}}}}}}",
            first.display(),
            documents.display()
        ),
    )
    .expect("obsidian.json");
    let run = person(sandbox.vars(), &["setup"], "\n");
    let lines: Vec<&str> = run
        .stderr
        .iter()
        .map(|line| line.trim_start_matches("bilbo: "))
        .collect();
    let at = lines
        .iter()
        .position(|line| *line == TITLES[2])
        .unwrap_or_else(|| panic!("{:?}", run.stderr));
    assert_eq!(
        lines[at + 1],
        format!("1  {}, an Obsidian vault", first.display())
    );
    let guard = format!(
        "{} is not followed: macOS keeps bilbo's timer out of {}/home/Documents; move the folder, or follow it by hand once bilbo has access in System Settings",
        documents.display(),
        sandbox.dir.display()
    );
    if cfg!(target_os = "macos") {
        assert!(lines[..at].contains(&guard.as_str()), "{lines:?}");
        assert_eq!(lines[at + 2], format!("2  {}", notes.display()));
        assert!(!lines[at + 3].starts_with("3  "), "{lines:?}");
    } else {
        assert!(!lines.iter().any(|line| line.contains("macOS keeps")));
        assert_eq!(
            lines[at + 2],
            format!("2  {}, an Obsidian vault", documents.display())
        );
        assert_eq!(lines[at + 3], format!("3  {}", notes.display()));
    }
}
