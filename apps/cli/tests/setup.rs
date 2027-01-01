use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bilbo_cli::console::env::{Env, Who};
use bilbo_cli::console::outcome::Failure;
use bilbo_cli::console::settings;
use bilbo_cli::console::terminal::Terminal;
use bilbo_cli::console::view::View;
use bilbo_store::layout::Layout;
use bilbo_store::segments::Store;

use crate::scratch;
use crate::scripted::{Item, Scripted, keys};

struct Run {
    code: u8,
    stdout: String,
    human: String,
    stderr: Vec<String>,
    notices: Vec<String>,
    every_list: Vec<String>,
}

fn bilbo(vars: HashMap<String, OsString>, args: &[&str]) -> Run {
    bilbo_as(vars, args, Who::Nobody, Box::new(io::empty())).0
}

fn walk(vars: HashMap<String, OsString>, args: &[&str], items: Vec<Item>) -> (Run, Scripted) {
    walk_on(vars, args, Scripted::new(items))
}

fn walk_on(vars: HashMap<String, OsString>, args: &[&str], terminal: Scripted) -> (Run, Scripted) {
    let run = exec(
        vars,
        args,
        Who::Person,
        Box::new(Forbidden),
        Some(std::rc::Rc::new(terminal.clone())),
    );
    (run, terminal)
}

fn bilbo_as(
    vars: HashMap<String, OsString>,
    args: &[&str],
    who: Who,
    stdin: Box<dyn io::Read>,
) -> (Run, Scripted) {
    let terminal = Scripted::new(Vec::new());
    let given = matches!(who, Who::Person).then(|| {
        std::rc::Rc::new(terminal.clone())
            as std::rc::Rc<dyn bilbo_cli::console::terminal::Terminal>
    });
    (exec(vars, args, who, stdin, given), terminal)
}

struct Unopened;

impl Terminal for Unopened {
    fn open(
        &self,
        _: std::time::Duration,
    ) -> io::Result<Box<dyn bilbo_cli::console::terminal::Session>> {
        panic!("a run that asks nothing opened a terminal")
    }

    fn print(&self, _: &[String]) -> io::Result<()> {
        panic!("a run that asks nothing wrote to a terminal")
    }

    fn spin(
        &self,
        _: std::time::Duration,
        _: bilbo_cli::console::terminal::Start,
        _: &str,
    ) -> io::Result<Box<dyn bilbo_cli::console::terminal::Spinning>> {
        panic!("a run that asks nothing turned a spinner")
    }

    fn view(&self) -> View {
        View::PLAIN
    }
}

fn exec(
    vars: HashMap<String, OsString>,
    args: &[&str],
    who: Who,
    stdin: Box<dyn io::Read>,
    terminal: Option<std::rc::Rc<dyn Terminal>>,
) -> Run {
    let said = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&said);
    let mut env = Env {
        terminal,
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
    let (code, stdout, human, lines, every_list) = match bilbo_cli::run(&argv, &mut env, settings) {
        Ok(outcome) => (
            outcome.exit_code(),
            outcome.stdout(&View::PLAIN),
            outcome.stdout(&View::HUMAN),
            outcome.stderr_lines(&View::PLAIN),
            [
                outcome.stderr_lines(&View::HUMAN),
                outcome.plain_stderr_lines(&View::PLAIN),
                outcome.plain_stderr_lines(&View::HUMAN),
            ]
            .concat(),
        ),
        Err(failure) => (
            failure.exit_code(),
            String::new(),
            String::new(),
            failure.stderr_lines(&View::PLAIN),
            failure.stderr_lines(&View::HUMAN),
        ),
    };
    let notices = said.lock().expect("notices").clone();
    let mut stderr = notices.clone();
    stderr.extend(lines);
    Run {
        code,
        stdout,
        human,
        stderr,
        notices,
        every_list,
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
fn with_no_tool_found_no_plugin_folder_is_written_by_a_setup_or_a_removal() {
    let sandbox = Sandbox::new("setup-no-carried-copy");
    sandbox.put("");
    let state = sandbox.dir.join("state/bilbo");
    let code = u8::from(cfg!(target_os = "macos"));
    for args in [&["setup"][..], &["setup", "--remove"]] {
        let run = bilbo(sandbox.vars(), args);
        assert_eq!(run.code, code, "{args:?}: {:?}", run.stderr);
        assert!(!state.join("plugin").exists(), "{args:?}");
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

#[test]
fn a_failed_step_of_setup_says_its_error_in_words() {
    let sandbox = Sandbox::new("failed-step-words");
    if sandbox.writes_though_read_only() {
        return;
    }
    let locked = sandbox.dir.join("locked");
    fs::create_dir_all(&locked).expect("a folder");
    let notes = locked.join("notes");
    sandbox.put("# a config\n");
    let mut vars = sandbox.vars();
    vars.insert(
        "BILBO_SETUP_NOTES".to_owned(),
        notes.clone().into_os_string(),
    );
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).expect("a mode");
    let run = bilbo(vars, &["setup"]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("a mode");
    let row = run
        .stdout
        .lines()
        .find(|line| line.starts_with("notes\t"))
        .unwrap_or_else(|| panic!("the notes row: {:?} {}", run.stdout, run.stderr.join("\n")));
    let shown = format!("{row}\n").replace(sandbox.dir.to_str().expect("UTF-8"), "/home/me");
    assert_eq!(shown, include_str!("snapshots/setup-failed.txt"));
}

#[test]
fn a_notes_folder_under_a_regular_file_fails_its_row_whole_through_the_real_keeper() {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use bilbo_cli::setup::notes::{Answer, Decision, Keeper, Plan};
    use bilbo_setup::report::Status;
    use bilbo_setup::steps::Notes;

    let sandbox = Sandbox::new("notes-under-a-file");
    let in_the_way = sandbox.dir.join("in-the-way");
    fs::write(&in_the_way, "x").expect("a file");
    let folder = in_the_way.join("notes");
    let save = |_: &Path| -> Answer { panic!("a decision that plans no save asks for one") };
    let keeper = Keeper {
        decision: Decision {
            plan: Plan::Keep,
            folder: folder.clone(),
            followed: true,
        },
        kind: "markdown",
        config: sandbox.dir.join("config.toml"),
        save: &save,
        said: Rc::new(RefCell::new(Vec::new())),
        made: Rc::new(Cell::new(false)),
    };
    let line = keeper.see_to();
    assert_eq!(line.step, "notes");
    assert_eq!(line.status, Status::Failed, "{line:?}");
    assert_eq!(
        line.detail,
        format!("cannot make {}: it is not a folder", folder.display())
    );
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
            "[{{ path = \"{h}/.claude/projects\", kind = \"session\" }}, {{ path = \"{h}/.codex/sessions\", kind = \"session\" }}, {{ path = \"{h}/.gemini/antigravity-cli/brain\", kind = \"session\" }}, {{ path = \"{n}\", kind = \"markdown\" }}]\n",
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
fn a_conversation_follow_goes_through_setup_untouched_and_unsaid() {
    let sandbox = Sandbox::new("setup-conversation-follow");
    let chats = sandbox.dir.join("chats");
    fs::create_dir_all(&chats).expect("a folder");
    let table = follow_table(&chats).replace("markdown", "conversation");
    sandbox.put(&table);
    let run = bilbo(sandbox.vars(), &["setup"]);
    let list = follows_of(&sandbox);
    assert!(
        list.contains(&format!(
            "{{ path = \"{}\", kind = \"conversation\" }}",
            chats.display()
        )),
        "{list}"
    );
    assert!(sandbox.text().starts_with(&table), "{}", sandbox.text());
    assert!(!run.stdout.contains("chats"), "{}", run.stdout);
    assert!(
        run.stderr.iter().all(|line| !line.contains("chats")),
        "{:?}",
        run.stderr
    );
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
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        let run = bilbo(sandbox.vars(), &["setup"]);
        assert_eq!(
            first_row(&run),
            row(
                "failed",
                format!("cannot read {}: permission denied", follow.display())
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
        wanted.extend(table(
            format!("{}/.gemini/antigravity-cli/brain", home.display()),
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
fn a_removal_never_touches_a_config_at_the_key_files_path() {
    let sandbox = Sandbox::new("setup-remove-config-key");
    let keys = sandbox.dir.join("state/bilbo/keys");
    fs::create_dir_all(&keys).expect("keys");
    for folder in [
        sandbox.dir.join("state"),
        sandbox.dir.join("state/bilbo"),
        keys.clone(),
    ] {
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).expect("a mode");
    }
    let config = keys.join("anthropic");
    let text = "setup.notes = \"\"\n";
    fs::write(&config, text).expect("a config");
    fs::set_permissions(&config, fs::Permissions::from_mode(0o600)).expect("a mode");
    let mut vars = sandbox.vars();
    vars.insert("BILBO_CONFIG".to_owned(), config.clone().into_os_string());
    let run = bilbo(vars, &["setup", "--remove"]);
    let last = run.stdout.lines().last().expect("rows");
    assert_eq!(
        last,
        format!(
            "api-key\tfailed\t{} is the config file: bilbo keeps no key there",
            config.display()
        ),
        "{}",
        run.stdout
    );
    assert_ne!(run.code, 0);
    assert_eq!(fs::read_to_string(&config).expect("the config"), text);

    fs::remove_file(&config).expect("moved");
    let folded = keys.join("Anthropic");
    fs::write(&folded, text).expect("a config");
    fs::set_permissions(&folded, fs::Permissions::from_mode(0o600)).expect("a mode");
    let mut vars = sandbox.vars();
    vars.insert("BILBO_CONFIG".to_owned(), folded.clone().into_os_string());
    let run = bilbo(vars, &["setup", "--remove"]);
    let last = run.stdout.lines().last().expect("rows");
    if keys.join("anthropic").exists() {
        assert_eq!(
            last,
            format!(
                "api-key\tfailed\t{} is the config file: bilbo keeps no key there",
                keys.join("anthropic").display()
            ),
            "{}",
            run.stdout
        );
        assert_ne!(run.code, 0);
    }
    assert_eq!(fs::read_to_string(&folded).expect("the config"), text);

    fs::remove_file(&folded).expect("moved");
    let slot_file = keys.join("anthropic");
    fs::write(&slot_file, "PLUM\n").expect("a key");
    fs::set_permissions(&slot_file, fs::Permissions::from_mode(0o600)).expect("a mode");
    let temporary = keys.join(".anthropic.new");
    fs::write(&temporary, text).expect("a config");
    fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600)).expect("a mode");
    let mut vars = sandbox.vars();
    vars.insert(
        "BILBO_CONFIG".to_owned(),
        temporary.clone().into_os_string(),
    );
    let run = bilbo(vars, &["setup", "--remove"]);
    let last = run.stdout.lines().last().expect("rows");
    assert_eq!(
        last,
        format!(
            "api-key\tfailed\t{} is the config file: bilbo keeps no key there",
            temporary.display()
        ),
        "{}",
        run.stdout
    );
    assert_ne!(run.code, 0);
    assert_eq!(fs::read_to_string(&temporary).expect("the config"), text);
    assert_eq!(fs::read(&slot_file).expect("the key"), b"PLUM\n");

    fs::remove_file(&slot_file).expect("moved");
    fs::remove_file(&temporary).expect("moved");
    let dangling = sandbox.dir.join("config-link");
    symlink(keys.join("anthropic"), &dangling).expect("a dangling link");
    let mut vars = sandbox.vars();
    vars.insert("BILBO_CONFIG".to_owned(), dangling.clone().into_os_string());
    let run = bilbo(vars, &["setup", "--remove"]);
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert!(
        run.stderr
            .iter()
            .any(|line| line.contains("names a file that does not exist")),
        "{:?}",
        run.stderr
    );
    assert!(
        fs::symlink_metadata(&dangling)
            .expect("still a link")
            .file_type()
            .is_symlink()
    );
    assert!(!keys.join("anthropic").exists());

    fs::remove_dir(&keys).expect("no keys folder");
    let (vars, default_config) = sandbox.bare();
    fs::create_dir_all(default_config.parent().expect("a folder")).expect("a config folder");
    symlink(keys.join("anthropic"), &default_config).expect("a link");
    let run = bilbo(vars, &["setup", "--remove"]);
    let last = run.stdout.lines().last().expect("rows");
    assert_eq!(
        last,
        format!(
            "api-key\tfailed\t{} is the config file: bilbo keeps no key there",
            keys.join("anthropic").display()
        ),
        "{}",
        run.stdout
    );
    assert_ne!(run.code, 0);
    assert!(!keys.exists(), "no keys folder is made");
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
    assert_eq!(run.stdout.lines().count(), 7, "{}", run.stdout);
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
            "claude\tskipped\tclaude is not on PATH\ncodex-hooks\tskipped\tthe codex step was skipped\ncodex\tskipped\tcodex is not on PATH\nagy\tskipped\tagy is not on PATH\nrefresh-timer\tfailed\tHOME is not set\nderive-timer\tfailed\tHOME is not set\napi-key\tabsent\tno key under bilbo\n",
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
    struct Bare;

    impl bilbo_cli::setup::screen::Looks for Bare {
        fn kept_out(&self, _: &Path) -> Option<String> {
            None
        }

        fn link(&self, _: &Path) -> bilbo_cli::setup::screen::Linked {
            bilbo_cli::setup::screen::Linked::No
        }

        fn probe(&self, _: &Path) -> bilbo_cli::setup::screen::Probed {
            bilbo_cli::setup::screen::Probed::Nothing
        }

        fn canonical(&self, path: &Path) -> std::path::PathBuf {
            path.to_path_buf()
        }

        fn found(&self) -> Vec<bilbo_cli::setup::screen::Suggested> {
            Vec::new()
        }
    }

    fn typed_state() -> bilbo_cli::setup::screen::State {
        use bilbo_cli::console::keys::Key;
        use bilbo_cli::setup::screen::{
            Command, Decided, InForce, Input, ModelNow, Now, Place, Provider, Scheduler, ToolNow,
            start, step,
        };
        let home = std::path::PathBuf::from("/home/me");
        let provider = |word: &'static str| Provider {
            word,
            model: "a-model".to_owned(),
            command: Command::Empty,
            place: Place::Keychain,
        };
        let now = Now {
            ask: false,
            home: home.clone(),
            config: home.join(".config/bilbo/config.toml"),
            root: home.join(".local/share/bilbo"),
            root_id: home.join(".local/share/bilbo"),
            default_notes: home.join(".local/share/bilbo/notes"),
            notes: Some(home.join(".local/share/bilbo/notes")),
            session: "session".to_owned(),
            markdown: "markdown".to_owned(),
            tools: vec![ToolNow {
                word: "claude",
                found: true,
                enabled: true,
                switch: Decided::Undecided,
                sessions: Some(std::path::PathBuf::from("/home/me/.claude/projects")),
            }],
            declares: false,
            tables: Vec::new(),
            model: ModelNow {
                undecided: true,
                variable: None,
                enabled: false,
                provider: None,
                all: Vec::new(),
                names: Vec::new(),
                not_in: Vec::new(),
                login_found: false,
                in_force: InForce::Nothing,
                providers: vec![provider("anthropic"), provider("openai")],
            },
            refresh: 10,
            derive: 30,
            scheduler: Scheduler::Found,
            most: 5,
            names: 2000,
            suggested: true,
        };
        let mut state = start(std::sync::Arc::new(now), &Bare);
        let mut typed = vec![Key::Enter, Key::Char('n'), Key::Char('y'), Key::Enter];
        typed.extend("sk-test-PLUM-7391".chars().map(Key::Char));
        typed.push(Key::Enter);
        for key in typed {
            state = step(state, &Bare, Input::Key(key)).0;
        }
        state
    }

    fn final_rendering(landed: &Landing) -> (Vec<String>, Option<i32>) {
        let state = typed_state();
        let said = bilbo_cli::setup::plan::after_yes(&state, landed);
        let view = bilbo_cli::console::view::View {
            terminal: true,
            human: true,
            paint: false,
            unicode: true,
            columns: 80,
            home: None,
        };
        let mut shown: Vec<String> = said
            .blocks
            .iter()
            .flat_map(|block| block.lines(&view))
            .collect();
        if let Landing::Stopped {
            why: Stopped::Refused(refusal),
            key,
            ..
        } = landed
        {
            let mut refusal = refusal.clone();
            refusal.details = bilbo_cli::setup::plan::by_hand(&state, &refusal.details, key);
            shown.extend(refusal.message().plain_lines());
        }
        (shown, said.exit)
    }

    use std::path::Path;

    use bilbo_cli::console::settings::{
        SETUP_AGY_ENABLED, SETUP_CLAUDE_ENABLED, SETUP_CODEX_ENABLED,
    };
    use bilbo_cli::setup::answers::{
        Ai, AiNow, Answers, CommandWay, Keeping, NotesNow, Now, Offer, Read, Replace, Request,
        Saving, SessionNow, ToolNow, Verify, save_with,
    };
    use bilbo_cli::setup::landing::{Landing, Saved, Stopped};
    use bilbo_entries::follows::Follow;
    use bilbo_llm::model::Way;
    use bilbo_settings::key::Origin;
    use std::collections::HashMap;
    use std::ffi::OsString;

    pub fn now(home: &Path) -> Now {
        let tool = |word, switch| ToolNow {
            word,
            switch,
            enabled: true,
            origin: Origin::Default,
        };
        let held = |path: &Path, kind: &str| Follow {
            path: path.to_path_buf(),
            kind: Some(kind.to_owned()),
        };
        Now {
            ask: false,
            session: "session".to_owned(),
            markdown: "markdown".to_owned(),
            tools: vec![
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
                held(&home.join(".gemini/antigravity-cli/brain"), "session"),
            ],
            notes: NotesNow {
                key: "setup.notes",
                destination: None,
                write: false,
            },
            ai: AiNow {
                enabled_key: "derive.enabled",
                enabled: false,
                provider_key: "llm.provider",
                provider: String::new(),
                offers: Vec::new(),
            },
        }
    }

    pub fn answers() -> Answers {
        Answers {
            ai: Some(Ai {
                enabled: false,
                offer: None,
                program: None,
                all: None,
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
            keep: None,
            now,
            answers,
            config,
            read,
            table: &|follow| format!("[[follow]]\npath = \"{}\"\n", follow.path.display()),
            ruled: &bilbo_cli::remember::save::ruled,
            verify,
            replace: &bilbo_settings::edit::replace,
            reread: &bilbo_settings::edit::read_regular,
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
            Saving::Kept => "kept",
            Saving::Writing => "writing",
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
        match save_with(
            &request(&now, answers, config, read, &wiring, &|_| Ok(())),
            hook,
        ) {
            Landing::Written { saved, .. } => Ok(saved),
            Landing::Stopped { why, .. } => Err(why),
        }
    }

    pub fn model_on() -> Answers {
        Answers {
            switches: vec![("setup.agy.enabled", false)],
            ai: Some(Ai {
                enabled: true,
                offer: None,
                program: None,
                all: None,
                command: None,
            }),
            ..Answers::default()
        }
    }

    pub fn model_off() -> Answers {
        Answers {
            ai: None,
            ..model_on()
        }
    }

    pub fn landing(
        config: &Path,
        read: &Read,
        keep: &dyn Fn() -> bilbo_setup::secret::Saved,
        verify: &Verify<'_>,
        hook: &mut dyn FnMut(Saving),
    ) -> Landing {
        landing_of(config, read, &model_on(), keep, verify, hook)
    }

    pub fn landing_of(
        config: &Path,
        read: &Read,
        with: &Answers,
        keep: &dyn Fn() -> bilbo_setup::secret::Saved,
        verify: &Verify<'_>,
        hook: &mut dyn FnMut(Saving),
    ) -> Landing {
        landing_through(
            config,
            read,
            with,
            keep,
            &bilbo_settings::edit::replace,
            verify,
            hook,
        )
    }

    pub fn landing_through(
        config: &Path,
        read: &Read,
        with: &Answers,
        keep: &dyn Fn() -> bilbo_setup::secret::Saved,
        replace: &Replace<'_>,
        verify: &Verify<'_>,
        hook: &mut dyn FnMut(Saving),
    ) -> Landing {
        let dir = dir_of(config);
        let (now, wiring) = (now_offering(&dir.join("home")), Wiring::new(dir));
        let mut asked = request(&now, with, config, read, &wiring, verify);
        asked.replace = replace;
        asked.keep = Some(Keeping {
            keep,
            place: "your keychain",
        });
        save_with(&asked, hook)
    }

    pub fn landing_reread(
        config: &Path,
        read: &Read,
        with: &Answers,
        keep: &dyn Fn() -> bilbo_setup::secret::Saved,
        reread: &bilbo_cli::setup::answers::Reread<'_>,
    ) -> Landing {
        let dir = dir_of(config);
        let (now, wiring) = (now_offering(&dir.join("home")), Wiring::new(dir));
        let mut asked = request(&now, with, config, read, &wiring, &|_| Ok(()));
        asked.reread = reread;
        asked.keep = Some(Keeping {
            keep,
            place: "your keychain",
        });
        save_with(&asked, &mut |_| {})
    }

    pub fn landing_with_no_provider_keys(
        config: &Path,
        read: &Read,
        with: &Answers,
        keep: Option<&dyn Fn() -> bilbo_setup::secret::Saved>,
    ) -> Landing {
        let dir = dir_of(config);
        let (now, mut wiring) = (now_offering(&dir.join("home")), Wiring::new(dir));
        wiring.groups = Vec::new();
        let mut asked = request(&now, with, config, read, &wiring, &|_| Ok(()));
        asked.keep = keep.map(|keep| Keeping {
            keep,
            place: "your keychain",
        });
        save_with(&asked, &mut |_| {})
    }

    pub fn landing_without_a_key(
        config: &Path,
        read: &Read,
        with: &Answers,
        verify: &Verify<'_>,
    ) -> Landing {
        let dir = dir_of(config);
        let (now, wiring) = (now_offering(&dir.join("home")), Wiring::new(dir));
        save_with(
            &request(&now, with, config, read, &wiring, verify),
            &mut |_| {},
        )
    }

    fn offer(
        provider: &'static str,
        via: (&'static str, String),
        model: (&'static str, String),
        command: (&'static str, fn(&Vec<String>) -> String),
    ) -> Offer {
        Offer {
            provider,
            way: Way::Api,
            via_key: via.0,
            via: via.1,
            via_now: false,
            via_set: false,
            model: model.1,
            command: Some(CommandWay {
                key: command.0,
                value: Vec::new(),
                set: false,
                show: command.1,
            }),
            tool: None,
        }
    }

    pub fn now_offering(home: &Path) -> Now {
        let quoted: fn(&Vec<String>) -> String = |items| {
            let quoted: Vec<String> = items.iter().map(|item| format!("\"{item}\"")).collect();
            format!("[{}]", quoted.join(", "))
        };
        let mut now = now(home);
        now.ai.offers = vec![
            offer(
                "anthropic",
                ("llm.anthropic.via", "\"api\"".to_owned()),
                ("llm.anthropic.model", String::new()),
                ("llm.anthropic.api.key_command", quoted),
            ),
            offer(
                "openai",
                ("llm.openai.via", "\"api\"".to_owned()),
                ("llm.openai.model", String::new()),
                ("llm.openai.api.key_command", quoted),
            ),
        ];
        now
    }

    pub fn with_a_key(offer: usize, command: &str) -> Answers {
        Answers {
            ai: Some(Ai {
                enabled: true,
                offer: Some(offer),
                program: None,
                all: None,
                command: Some(vec![command.to_owned()]),
            }),
            ..model_off()
        }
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

    use std::cell::{Cell, RefCell};
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use bilbo_cli::console::outcome::Failure;
    use bilbo_cli::setup::landing::{Keep, Made, Save};
    use bilbo_settings::edit;
    use bilbo_setup::secret::{Saved as Kept, Trouble};

    use super::Sandbox;

    const READ: &str = "# the read\n";
    const ROW5_KEPT: [&str; 5] = [
        "setup.agy.enabled = false",
        "derive.enabled = true",
        "llm.provider = \"anthropic\"",
        "llm.anthropic.via = \"api\"",
        "llm.anthropic.api.key_command = [\"one\"]",
    ];
    const ROW5_LOST: [&str; 1] = ["setup.agy.enabled = false"];
    const ROW6_KEPT: &str = "# the read\n\n[setup.agy]\nenabled = false\n\n[derive]\nenabled = true\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"api\"\n\n[llm.anthropic.api]\nkey_command = [\"one\"]\n";
    const ROW6_LOST: &str = "# the read\n\n[setup.agy]\nenabled = false\n";
    const COMMAND: &str = "llm.anthropic.api.key_command = [\"one\"]";
    const IN_BYTES: &str = "key_command = [\"one\"]";

    fn read_of(text: &str) -> Read {
        Read {
            present: true,
            bytes: text.as_bytes().to_vec(),
        }
    }

    fn ok() -> Result<(), Failure> {
        Ok(())
    }

    fn lost() -> Kept {
        Kept::Failed(Trouble::Words("the store said no".to_owned()))
    }

    fn lines_of(landed: &Landing) -> Vec<String> {
        let Err(Stopped::Refused(refusal)) = landed.result() else {
            panic!("{:?}", landed.result());
        };
        refusal.details.clone()
    }

    fn names_the_slot(lines: &[String]) -> bool {
        lines.iter().any(|line| line == COMMAND)
    }

    fn counted(replaces: &Cell<u32>) -> impl Fn(&Path, &[u8]) -> std::io::Result<Option<String>> {
        move |path, bytes| {
            replaces.set(replaces.get() + 1);
            edit::replace(path, bytes)
        }
    }

    #[test]
    fn the_key_is_kept_under_the_lock_after_the_compare_and_the_config_is_written_once() {
        let sandbox = Sandbox::new("keys-once");
        sandbox.put(READ);
        let config = sandbox.file();
        let seen = RefCell::new(Vec::new());
        let calls = Cell::new(0);
        let replaces = Cell::new(0);
        let points = RefCell::new(Vec::new());
        let at_the_replace = RefCell::new(Vec::new());
        let replacing = |path: &Path, bytes: &[u8]| {
            *at_the_replace.borrow_mut() = points.borrow().clone();
            counted(&replaces)(path, bytes)
        };
        let landed = landing_through(
            &config,
            &read_of(READ),
            &with_a_key(0, "one"),
            &|| {
                calls.set(calls.get() + 1);
                *seen.borrow_mut() = fs::read(&config).expect("the config");
                let other = edit::lock_file(&config).expect("a second handle");
                assert!(
                    matches!(other.try_lock(), Err(fs::TryLockError::WouldBlock)),
                    "the lock is held while the key is kept"
                );
                Kept::Kept
            },
            &replacing,
            &|_| ok(),
            &mut |saving| points.borrow_mut().push(hooked(saving)),
        );
        assert_eq!(
            *points.borrow(),
            ["locking", "held", "read", "kept", "writing"]
        );
        assert_eq!(*at_the_replace.borrow(), *points.borrow());
        assert_eq!(calls.get(), 1);
        assert_eq!(replaces.get(), 1);
        assert_eq!(*seen.borrow(), READ.as_bytes());
        assert_eq!(landed.row(), Save::Written);
        assert_eq!(landed.kept(), Some(Keep::Kept));
        let Ok(Saved::Written { bytes, .. }) = landed.result() else {
            panic!("a write");
        };
        assert_eq!(bytes, sandbox.text().as_bytes());
        assert!(sandbox.text().contains(IN_BYTES), "{}", sandbox.text());
        assert!(sandbox.text().contains("enabled = true"));
    }

    #[test]
    fn a_run_stopped_after_the_keep_leaves_the_config_whole() {
        let sandbox = Sandbox::new("keys-stopped");
        sandbox.put(READ);
        let config = sandbox.file();
        let calls = Cell::new(0);
        let stopped = catch_unwind(AssertUnwindSafe(|| {
            landing(
                &config,
                &read_of(READ),
                &|| {
                    calls.set(calls.get() + 1);
                    Kept::Kept
                },
                &|_| ok(),
                &mut |saving| {
                    assert!(saving != Saving::Kept, "stopped at kept");
                },
            )
        }));
        assert!(stopped.is_err());
        assert_eq!(calls.get(), 1);
        assert_eq!(sandbox.text(), READ);
    }

    #[test]
    fn each_row_of_the_boundary() {
        let kept = || Kept::Kept;
        let calls = Cell::new(0);
        let counting = |result: fn() -> Kept| {
            let calls = &calls;
            move || {
                calls.set(calls.get() + 1);
                result()
            }
        };
        let with = with_a_key(0, "one");
        let without_the_model = |sandbox: &Sandbox| {
            let text = sandbox.text();
            !text.contains("enabled = true") && !text.contains("key_command")
        };

        let sandbox = Sandbox::new("keys-row1");
        sandbox.put(READ);
        let a_fails = |settings: &bilbo_cli::console::settings::Settings| {
            if settings.derive.enabled.value {
                Err(Failure::Config("no".to_owned()))
            } else {
                Ok(())
            }
        };
        let b_fails = |settings: &bilbo_cli::console::settings::Settings| {
            if settings.derive.enabled.value {
                Ok(())
            } else {
                Err(Failure::Config("no".to_owned()))
            }
        };
        let both_fail =
            |_: &bilbo_cli::console::settings::Settings| Err(Failure::Config("no".to_owned()));
        let verifies: [(&str, &Verify<'_>); 2] = [("both", &both_fail), ("b alone", &b_fails)];
        for (name, verify) in verifies {
            calls.set(0);
            let landed = landing_of(
                &sandbox.file(),
                &read_of(READ),
                &with,
                &counting(kept),
                verify,
                &mut |_| {},
            );
            assert_eq!(
                (landed.row(), calls.get(), landed.kept()),
                (Save::BuildRefused, 0, None),
                "{name}"
            );
            assert!(matches!(landed.result(), Err(Stopped::Failed(_))), "{name}");
            assert_eq!(sandbox.text(), READ);
        }
        let sandbox_refusing = Sandbox::new("keys-row1-a");
        sandbox_refusing.put(READ);
        calls.set(0);
        let landed = landing_of(
            &sandbox_refusing.file(),
            &read_of(READ),
            &with,
            &counting(kept),
            &a_fails,
            &mut |_| {},
        );
        assert_eq!((landed.row(), calls.get()), (Save::BuildRefused, 0));
        assert!(without_the_model(&sandbox_refusing));
        let unlisted = Sandbox::new("keys-row1-load");
        unlisted.put(READ);
        calls.set(0);
        let typed = counting(kept);
        let landed =
            landing_with_no_provider_keys(&unlisted.file(), &read_of(READ), &with, Some(&typed));
        assert_eq!((landed.row(), calls.get()), (Save::BuildRefused, 0));
        let lines = lines_of(&landed);
        assert!(
            !names_the_slot(&lines),
            "B's lines: the key was never kept: {lines:?}"
        );
        assert!(lines.iter().any(|l| l.contains("setup.agy.enabled")));
        let landed = landing_with_no_provider_keys(&unlisted.file(), &read_of(READ), &with, None);
        assert_eq!(landed.row(), Save::BuildRefused);
        assert!(names_the_slot(&lines_of(&landed)), "A's lines with no key");
        let by_a = Sandbox::new("keys-row1-nokey");
        by_a.put(READ);
        let landed =
            landing_without_a_key(&by_a.file(), &read_of(READ), &with_a_key(0, "one"), &|_| {
                Err(Failure::Config("no".to_owned()))
            });
        assert_eq!(landed.row(), Save::BuildRefused);

        let sandbox = Sandbox::new("keys-row2");
        sandbox.put(READ);
        let taken = sandbox.dir.join("config/config.toml.lock");
        fs::create_dir(&taken).expect("a lock name that is taken");
        calls.set(0);
        let landed = landing_of(
            &sandbox.file(),
            &read_of(READ),
            &with,
            &counting(kept),
            &|_| ok(),
            &mut |_| {},
        );
        assert_eq!((landed.row(), calls.get()), (Save::NoLock, 0));
        let lines = lines_of(&landed);
        assert!(
            !names_the_slot(&lines),
            "B's lines: the key is not kept: {lines:?}"
        );
        assert!(lines.iter().any(|l| l.contains("setup.agy.enabled")));
        let landed = landing_without_a_key(&sandbox.file(), &read_of(READ), &with, &|_| ok());
        assert_eq!(landed.row(), Save::NoLock);
        assert!(names_the_slot(&lines_of(&landed)), "A's lines with no key");
        assert_eq!(sandbox.text(), READ);

        let sandbox = Sandbox::new("keys-row3");
        sandbox.put(READ);
        let config = sandbox.file();
        calls.set(0);
        let landed = landing_of(
            &config,
            &read_of(READ),
            &with,
            &counting(kept),
            &|_| ok(),
            &mut |saving| {
                if saving == Saving::Held {
                    fs::write(&config, "# another\n").expect("a change");
                }
            },
        );
        assert_eq!((landed.row(), calls.get()), (Save::Changed, 0));
        assert_eq!(landed.result(), Err(&Stopped::Changed));
        assert_eq!(sandbox.text(), "# another\n");

        let sandbox = Sandbox::new("keys-unreadable");
        sandbox.put(READ);
        let config = sandbox.file();
        calls.set(0);
        let landed = landing_of(
            &config,
            &read_of(READ),
            &with,
            &counting(kept),
            &|_| ok(),
            &mut |saving| {
                if saving == Saving::Held {
                    fs::remove_file(&config).expect("removed");
                    fs::create_dir(&config).expect("a folder where the config was");
                }
            },
        );
        assert_eq!(
            (landed.row(), calls.get(), landed.kept()),
            (Save::Refused, 0, None)
        );
        let Err(Stopped::Refused(refusal)) = landed.result() else {
            panic!("{:?}", landed.result());
        };
        assert_eq!(
            refusal.reason,
            edit::read_regular(&config)
                .expect_err("a folder")
                .to_string()
        );

        let sandbox = Sandbox::new("keys-reread");
        sandbox.put(READ);
        calls.set(0);
        let unreadable = |_: &Path| Err(std::io::Error::from_raw_os_error(5));
        let landed = landing_reread(
            &sandbox.file(),
            &read_of(READ),
            &with,
            &counting(kept),
            &unreadable,
        );
        assert_eq!(
            (landed.row(), calls.get(), landed.kept()),
            (Save::Refused, 0, None)
        );
        let Err(Stopped::Refused(refusal)) = landed.result() else {
            panic!("{:?}", landed.result());
        };
        assert_eq!(
            *refusal,
            bilbo_cli::setup::landing::Refusal {
                config: sandbox.file(),
                reason: "input/output error".to_owned(),
                details: ROW5_LOST.iter().map(|line| (*line).to_owned()).collect(),
                toml: vec![true],
            }
        );
        assert_eq!(sandbox.text(), READ);

        for (name, result) in [
            ("kept", kept as fn() -> Kept),
            ("lost", lost as fn() -> Kept),
        ] {
            let sandbox = Sandbox::new(&format!("keys-row4-{name}"));
            sandbox.put(READ);
            let config = sandbox.file();
            let target = sandbox.dir.join("managed.toml");
            fs::write(&target, READ).expect("a target");
            fs::remove_file(&config).expect("removed");
            symlink(&target, &config).expect("a link");
            calls.set(0);
            let landed = landing_of(
                &config,
                &read_of(READ),
                &with,
                &counting(result),
                &|_| ok(),
                &mut |_| {},
            );
            assert_eq!((landed.row(), calls.get()), (Save::Refused, 1), "{name}");
            assert_eq!(
                landed.kept(),
                Some(if name == "kept" {
                    Keep::Kept
                } else {
                    Keep::NotSaved("the store said no".to_owned())
                }),
                "{name}"
            );
            let Err(Stopped::Refused(refusal)) = landed.result() else {
                panic!("{:?}", landed.result());
            };
            assert_eq!(refusal.reason, "it is a symbolic link");
            let mut whole = vec![format!(
                "bilbo: cannot save the answers in {}: it is a symbolic link; set them by hand:",
                config.display()
            )];
            let shown: &[&str] = if name == "kept" {
                &ROW5_KEPT
            } else {
                &ROW5_LOST
            };
            whole.extend(shown.iter().map(|line| format!("bilbo: {line}")));
            assert_eq!(refusal.message().plain_lines(), whole, "{name}");
            assert_eq!(
                names_the_slot(&refusal.details),
                name == "kept",
                "{name}: {:?}",
                refusal.details
            );
            assert!(
                fs::symlink_metadata(&config)
                    .expect("there")
                    .file_type()
                    .is_symlink()
            );
            assert_eq!(fs::read_to_string(&target).expect("target"), READ);
        }

        let linked_alone = Sandbox::new("keys-row4-key-alone");
        linked_alone.put(READ);
        let config = linked_alone.file();
        let target = linked_alone.dir.join("managed.toml");
        fs::write(&target, READ).expect("a target");
        fs::remove_file(&config).expect("removed");
        symlink(&target, &config).expect("a link");
        let nothing = Answers {
            ..Answers::default()
        };
        calls.set(0);
        let landed = landing_of(
            &config,
            &read_of(READ),
            &nothing,
            &counting(kept),
            &|_| ok(),
            &mut |_| {},
        );
        assert_eq!((landed.row(), calls.get()), (Save::Written, 1));
        assert_eq!(landed.result(), Ok(&Saved::Nothing));

        let inline = "follow = [{ path = \"/x\", kind = \"markdown\" }]\n";
        let sandbox = Sandbox::new("keys-inline");
        sandbox.put(inline);
        calls.set(0);
        let claude = Follow {
            path: sandbox.dir.join("home/.claude/projects"),
            kind: Some("session".to_owned()),
        };
        let with_session = Answers {
            follow: bilbo_cli::setup::answers::Planned {
                owed: true,
                list: vec![claude.clone()],
                removals: Vec::new(),
                additions: vec![claude],
                notes: None,
            },
            ..with_a_key(0, "one")
        };
        let landed = landing_of(
            &sandbox.file(),
            &read_of(inline),
            &with_session,
            &counting(kept),
            &|_| ok(),
            &mut |_| {},
        );
        assert_eq!(calls.get(), 1);
        assert_eq!(landed.row(), Save::Refused);
        assert_eq!(sandbox.text(), inline);
        let quiet = Sandbox::new("keys-inline-nokey");
        quiet.put(inline);
        let landed =
            landing_without_a_key(&quiet.file(), &read_of(inline), &with_session, &|_| ok());
        assert_eq!(
            landed.row(),
            Save::Refused,
            "a build that cannot be made, no key"
        );
        assert_eq!(quiet.text(), inline);
        assert!(
            !quiet.dir.join("config/config.toml.lock").exists(),
            "no lock was taken"
        );

        let sandbox = Sandbox::new("keys-swapped");
        sandbox.put(READ);
        let config = sandbox.file();
        let copy = sandbox.dir.join("copy.toml");
        calls.set(0);
        let landed = landing_of(
            &config,
            &read_of(READ),
            &with,
            &counting(kept),
            &|_| ok(),
            &mut |saving| {
                if saving == Saving::Locking {
                    fs::write(&copy, READ).expect("a copy");
                    fs::remove_file(&config).expect("removed");
                    symlink(&copy, &config).expect("a link");
                }
            },
        );
        assert_eq!((landed.row(), calls.get()), (Save::Refused, 1));
        assert!(
            fs::symlink_metadata(&config)
                .expect("there")
                .file_type()
                .is_symlink()
        );

        for (name, result) in [
            ("kept", kept as fn() -> Kept),
            ("lost", lost as fn() -> Kept),
        ] {
            let sandbox = Sandbox::new(&format!("keys-row5-{name}"));
            sandbox.put(READ);
            let config = sandbox.file();
            calls.set(0);
            let failing = |_: &Path, _: &[u8]| Err(std::io::Error::from_raw_os_error(28));
            let landed = landing_through(
                &config,
                &read_of(READ),
                &with,
                &counting(result),
                &failing,
                &|_| ok(),
                &mut |_| {},
            );
            assert_eq!(
                (landed.row(), calls.get()),
                (Save::WriteFailed, 1),
                "{name}"
            );
            let lines = lines_of(&landed);
            let expected: Vec<String> = if name == "kept" {
                ROW5_KEPT.iter().map(|line| (*line).to_owned()).collect()
            } else {
                ROW5_LOST.iter().map(|line| (*line).to_owned()).collect()
            };
            assert_eq!(lines, expected, "{name}");
            let (frame, exit) = final_rendering(&landed);
            let mut final_text: Vec<String> = if name == "kept" {
                Vec::new()
            } else {
                [
                    "▲  bilbo couldn't save your API key.",
                    "│  the store said no",
                    "│  Your AI notes settings haven't changed.",
                    "│  To try again, run",
                    "│  bilbo setup --ask",
                    "│",
                ]
                .map(str::to_owned)
                .to_vec()
            };
            final_text.push("└  Setup stopped.".to_owned());
            final_text.push(format!(
                "bilbo: cannot save the answers in {}: the disk is full; set them by hand:",
                config.display()
            ));
            final_text.extend(expected.iter().map(|line| format!("bilbo: {line}")));
            final_text.push(format!(
                "bilbo: {}",
                if name == "kept" {
                    "your API key is saved in your macOS keychain"
                } else {
                    "your API key was not saved: run bilbo setup --ask once these are set"
                }
            ));
            assert_eq!(frame, final_text, "{name}");
            assert_eq!(exit, Some(2), "{name}");
            let mut whole = vec![format!(
                "bilbo: cannot save the answers in {}: the disk is full; set them by hand:",
                config.display()
            )];
            whole.extend(expected.iter().map(|line| format!("bilbo: {line}")));
            let Err(Stopped::Refused(refusal)) = landed.result() else {
                panic!("{name}: a refusal");
            };
            assert_eq!(refusal.message().plain_lines(), whole, "{name}");
            assert_eq!(
                landed.kept(),
                Some(if name == "kept" {
                    Keep::Kept
                } else {
                    Keep::NotSaved("the store said no".to_owned())
                }),
                "{name}"
            );
            assert_eq!(sandbox.text(), READ);
        }

        for (name, result) in [
            ("kept", kept as fn() -> Kept),
            ("lost", lost as fn() -> Kept),
        ] {
            let sandbox = Sandbox::new(&format!("keys-row6-{name}"));
            sandbox.put(READ);
            let landed = landing_of(
                &sandbox.file(),
                &read_of(READ),
                &with,
                &counting(result),
                &|_| ok(),
                &mut |_| {},
            );
            assert_eq!(landed.row(), Save::Written, "{name}");
            assert!(matches!(landed.result(), Ok(Saved::Written { .. })));
            let expected = if name == "kept" { ROW6_KEPT } else { ROW6_LOST };
            assert_eq!(sandbox.text(), expected, "{name}");
        }

        let sandbox = Sandbox::new("keys-nokey");
        sandbox.put(READ);
        let landed = landing_without_a_key(&sandbox.file(), &read_of(READ), &with, &|_| ok());
        assert_eq!(landed.row(), Save::Written);
        assert!(sandbox.text().contains(IN_BYTES), "A's bytes with no key");
    }

    #[test]
    fn a_typed_key_that_wrote_the_config_lands_typed_with_the_keeps_result() {
        let with = with_a_key(1, "two");
        for (name, result, want) in [
            ("kept", (|| Kept::Kept) as fn() -> Kept, Keep::Kept),
            (
                "lost",
                lost as fn() -> Kept,
                Keep::NotSaved("the store said no".to_owned()),
            ),
        ] {
            let sandbox = Sandbox::new(&format!("keys-typed-{name}"));
            sandbox.put(READ);
            let landed = landing_of(
                &sandbox.file(),
                &read_of(READ),
                &with,
                &result,
                &|_| ok(),
                &mut |_| {},
            );
            let Landing::Written {
                made: Made::Typed(keep),
                saved: Saved::Written { .. },
            } = &landed
            else {
                panic!("{name}: {landed:?}");
            };
            assert_eq!(*keep, want, "{name}");
        }
    }

    #[test]
    fn a_key_alone_takes_the_lock() {
        let sandbox = Sandbox::new("keys-alone");
        sandbox.put(READ);
        let config = sandbox.file();
        let calls = Cell::new(0);
        let points = RefCell::new(Vec::new());
        let nothing = Answers {
            ..Answers::default()
        };
        let landed = landing_of(
            &config,
            &read_of(READ),
            &nothing,
            &|| {
                calls.set(calls.get() + 1);
                Kept::Kept
            },
            &|_| ok(),
            &mut |saving| points.borrow_mut().push(hooked(saving)),
        );
        assert_eq!(*points.borrow(), ["locking", "held", "read", "kept"]);
        assert_eq!(calls.get(), 1);
        assert_eq!(landed.result(), Ok(&Saved::Nothing));
        assert_eq!(landed.row(), Save::Written);
        assert_eq!(sandbox.text(), READ);
    }

    #[test]
    fn two_runs_with_two_keys_leave_the_winners_key() {
        let sandbox = Sandbox::new("keys-two");
        sandbox.put(READ);
        let config = sandbox.file();
        let store = RefCell::new(String::new());
        let seconds = Cell::new(0);
        let first = landing_of(
            &config,
            &read_of(READ),
            &with_a_key(0, "one"),
            &|| {
                *store.borrow_mut() = "one".to_owned();
                Kept::Kept
            },
            &|_| ok(),
            &mut |_| {},
        );
        assert_eq!(first.row(), Save::Written);
        let second = landing_of(
            &config,
            &read_of(READ),
            &with_a_key(0, "two"),
            &|| {
                seconds.set(seconds.get() + 1);
                *store.borrow_mut() = "two".to_owned();
                Kept::Kept
            },
            &|_| ok(),
            &mut |_| {},
        );
        assert_eq!((second.row(), seconds.get()), (Save::Changed, 0));
        assert_eq!(*store.borrow(), "one");
        let text = sandbox.text();
        assert!(
            text.contains(IN_BYTES),
            "the command names the winner's slot: {text}"
        );
        assert!(!text.contains("\"two\""), "{text}");
    }

    #[test]
    fn a_key_not_kept_leaves_the_model_as_it_was() {
        let login = "# the read\n[derive]\nenabled = true\n[llm]\nprovider = \"anthropic\"\n[llm.anthropic]\nvia = \"tool\"\n";
        let account = "# the read\n[derive]\nenabled = true\n[llm]\nprovider = \"anthropic\"\n[llm.anthropic]\nmodel = \"claude-sonnet-5-5\"\nvia = \"api\"\n";
        for (name, start, via_now) in [("login", login, false), ("account", account, true)] {
            let sandbox = Sandbox::new(&format!("keys-model-{name}"));
            sandbox.put(start);
            let config = sandbox.file();
            let dir = dir_of(&config).to_path_buf();
            let mut now = now_offering(&dir.join("home"));
            now.ai.enabled = true;
            now.ai.provider = "anthropic".to_owned();
            now.ai.offers[0].via_now = via_now;
            let wiring = Wiring::new(&dir);
            let with = with_a_key(1, "two");
            let read = read_of(start);
            let mut asked = request(&now, &with, &config, &read, &wiring, &|_| ok());
            let nothing = || lost();
            asked.keep = Some(bilbo_cli::setup::answers::Keeping {
                keep: &nothing,
                place: "your keychain",
            });
            let landed = bilbo_cli::setup::answers::save_with(&asked, &mut |_| {});
            assert_eq!(landed.row(), Save::Written, "{name}");
            let expected = format!("{start}\n[setup.agy]\nenabled = false\n");
            assert_eq!(sandbox.text(), expected, "{name}");
        }
    }
}

#[test]
fn a_file_that_is_no_longer_the_read_is_left_as_it_is() {
    use bilbo_cli::setup::answers::{Read, Saving};
    use bilbo_cli::setup::landing::Stopped;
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
    use bilbo_cli::setup::answers::{Read, Saving};
    use bilbo_cli::setup::landing::{Saved, Stopped};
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
        let other = bilbo_cli::setup::answers::Answers {
            switches: vec![("setup.agy.enabled", false)],
            ..bilbo_cli::setup::answers::Answers::default()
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
    use bilbo_cli::setup::answers::Read;
    use bilbo_cli::setup::landing::Stopped;
    let sandbox = Sandbox::new("setup-save-nothing");
    let config = sandbox.file();
    sandbox.put("# the read\n");
    let read = Read {
        present: true,
        bytes: b"# the read\n".to_vec(),
    };
    let home = sandbox.dir.join("home");
    let (now, answers) = (saving::now(&home), saving::answers());
    let folder_holds = |config: &std::path::Path, expected: &[&str]| {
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
        assert_eq!(names, expected);
    };
    let unmade = |config: &std::path::Path| folder_holds(config, &["config.toml"]);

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
    folder_holds(&config, &["config.toml", "config.toml.lock"]);
    assert!(
        fs::symlink_metadata(&config)
            .expect("still there")
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read_to_string(&target).expect("the target"),
        "# managed\n"
    );
}

const TITLES: [&str; 6] = [
    "Which tools should bilbo work with?",
    "Search your own notes too?",
    "Which folders should bilbo search?",
    "Should a model write notes about your sessions?",
    "Which account should bilbo use for the model?",
    "Apply these changes?",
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
fn a_run_with_nobody_asks_nothing_and_reads_no_input() {
    let sandbox = Sandbox::new("setup-nobody-no-input");
    sandbox.put("");
    let (run, terminal) = bilbo_as(sandbox.vars(), &["setup"], Who::Nobody, Box::new(Forbidden));
    assert_eq!(terminal.opens(), 0);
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
    let (run, terminal) = bilbo_as(sandbox.vars(), &["setup"], Who::Person, Box::new(Forbidden));
    assert_eq!(terminal.opens(), 0);
    assert_eq!(terminal.everything(), Vec::<String>::new());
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
            let given: Option<std::rc::Rc<dyn Terminal>> = matches!(who, Who::Person)
                .then(|| std::rc::Rc::new(Unopened) as std::rc::Rc<dyn Terminal>);
            let run = exec(sandbox.vars(), words, who, Box::new(Forbidden), given);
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
    let (with, terminal) = bilbo_as(
        sandbox.vars(),
        &["setup", "--remove"],
        Who::Person,
        Box::new(Forbidden),
    );
    assert_eq!(terminal.opens(), 0);
    assert_eq!(terminal.everything(), Vec::<String>::new());
    assert!(asked_in(&with).is_empty());
    assert_eq!(
        (with.code, with.stdout, with.stderr),
        (alone.code, alone.stdout, alone.stderr)
    );
    assert_eq!(fs::read(sandbox.file()).expect("the config"), held);
}

fn layout_of(sandbox: &Sandbox) -> Layout {
    let loaded = settings::load(
        &|name| sandbox.vars().get(name).cloned(),
        &|path| fs::read(path),
        &bilbo_cli::kind_keys(),
        &bilbo_cli::provider_keys(),
    )
    .expect("settings");
    loaded.layout()
}

fn key_file(sandbox: &Sandbox) -> PathBuf {
    bilbo_cli::setup::keyfile::KeyFile::new(layout_of(sandbox), sandbox.file(), "/bin/sh")
        .path("anthropic")
}

fn setups_own_command(sandbox: &Sandbox) -> String {
    use bilbo_setup::secret::{Holder, Slot};
    let command =
        bilbo_cli::setup::keyfile::KeyFile::new(layout_of(sandbox), sandbox.file(), "/bin/sh")
            .command(&Slot {
                service: "bilbo".to_owned(),
                account: "anthropic".to_owned(),
            })
            .expect("a command");
    toml_list(&command)
}

fn toml_list(items: &[String]) -> String {
    let quoted: Vec<String> = items
        .iter()
        .map(|item| format!("\"{}\"", item.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    format!("[{}]", quoted.join(", "))
}

fn declared(sandbox: &Sandbox) -> String {
    format!(
        "[[follow]]\npath = \"{}/.claude/projects\"\nkind = \"session\"\n",
        sandbox.dir.join("home").display()
    )
}

const FIRST_KEY: [&str; 6] = ["n", "y", "enter", "sk-test-PLUM-7391", "enter", "y"];

fn leaked(run: &Run, terminal: &Scripted) -> bool {
    let all: Vec<String> = run
        .stderr
        .iter()
        .chain(run.every_list.iter())
        .chain(terminal.screen().iter())
        .chain(terminal.everything().iter())
        .cloned()
        .chain([run.stdout.clone(), run.human.clone()])
        .collect();
    all.iter().any(|text| text.contains("PLUM"))
}

fn unpainted(text: &str) -> String {
    let mut plain = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for skipped in chars.by_ref() {
                if skipped.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            plain.push(c);
        }
    }
    plain
}

fn timers_end() -> (i32, &'static str) {
    if cfg!(target_os = "macos") {
        (1, "Setup couldn't finish.")
    } else {
        (0, "Done.")
    }
}

fn has_line(screen: &[String], line: &str) -> bool {
    screen.iter().any(|shown| shown == line)
}

fn find_keys(base: &std::path::Path) -> Option<PathBuf> {
    for entry in fs::read_dir(base).ok()?.flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|name| name == "keys") {
            return Some(path);
        }
        if path.is_dir()
            && let Some(found) = find_keys(&path)
        {
            return Some(found);
        }
    }
    None
}

#[test]
fn a_first_walk_saves_and_runs_the_steps() {
    let sandbox = Sandbox::new("setup-walk-first");
    sandbox.put("");
    let home = sandbox.dir.join("home");
    fs::create_dir_all(home.join("vault")).expect("a folder");
    fs::create_dir_all(home.join("Notes")).expect("a folder");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (at_the_first_step, file, notes) = (Arc::clone(&seen), sandbox.file(), sandbox.notes());
    let probed =
        Scripted::new(keys(&["y", "down", "~/vault", "enter", "enter", "y"])).on_spin(move |_| {
            at_the_first_step.lock().expect("held").push((
                fs::read_to_string(&file).unwrap_or_default(),
                notes.exists(),
            ));
        });
    let (run, terminal) = walk_on(sandbox.vars(), &["setup"], probed);
    let (code, end) = timers_end();
    assert_eq!(i32::from(run.code), code, "{:?}", run.stderr);
    let screen = terminal.screen();
    assert!(has_line(&screen, &format!("└  {end}")), "{screen:#?}");
    assert!(
        screen
            .iter()
            .any(|line| line.starts_with("◆  Saved your settings in ")),
        "{screen:#?}"
    );
    let config = sandbox.text();
    assert_eq!(
        seen.lock().expect("held").first(),
        Some(&(config.clone(), false)),
        "the settings are saved and the agents' folder is not there yet"
    );
    assert!(sandbox.notes().is_dir());
    let table = |path: &std::path::Path| {
        format!(
            "[[follow]]\npath = \"{}\"\nkind = \"markdown\"\n",
            path.display()
        )
    };
    assert_eq!(
        config,
        format!(
            "[setup]\nnotes = \"{}\"\n\n{}\n{}\n{}",
            sandbox.notes().display(),
            table(&home.join("Notes")),
            table(&home.join("vault")),
            table(&sandbox.notes())
        )
    );
    for line in [
        "│  ~/Notes, ~/vault",
        "│  Search your notes in ~/Notes and ~/vault, and never change them          │",
    ] {
        assert!(has_line(&screen, line), "{line}: {screen:#?}");
    }
    assert_eq!(
        run.stdout,
        nothing_on_path_rows(&format!(
            "notes\tinstalled\tmade {}",
            sandbox.notes().display()
        ))
    );
    assert_eq!(
        terminal.spins().first().map(String::as_str),
        Some("Preparing the folder for your agents' notes")
    );
}

#[test]
fn a_walk_with_a_key_keeps_it_in_the_file() {
    let sandbox = Sandbox::new("setup-walk-key");
    sandbox.put(&declared(&sandbox));
    let (run, terminal) = walk(sandbox.vars(), &["setup", "--ask"], keys(&FIRST_KEY));
    let file = key_file(&sandbox);
    assert_eq!(fs::read(&file).expect("the key"), b"sk-test-PLUM-7391\n");
    assert_eq!(
        fs::metadata(&file).expect("a file").permissions().mode() & 0o777,
        0o600
    );
    let config = sandbox.text();
    assert!(config.contains("key_command"), "{config}");
    assert!(config.contains(&file.display().to_string()), "{config}");
    assert!(!leaked(&run, &terminal), "{:?}", run.stderr);
    assert!(!config.contains("PLUM"));
    let screen = terminal.screen();
    assert!(
        screen.iter().any(
            |line| line.contains("Saving your API key") || line.contains("Saved your settings")
        ),
        "{screen:#?}"
    );
    assert_eq!(terminal.spins()[0], "Saving your API key");
}

#[test]
fn a_cancel_at_any_screen_writes_nothing() {
    let sandbox = Sandbox::new("setup-walk-cancel");
    sandbox.put(&declared(&sandbox));
    let held = sandbox.text();
    let parts = ["n", "y", "enter", "sk-test-PLUM-7391", "enter"];
    for cut in 0..=parts.len() {
        for ender in 0..3 {
            let mut items = keys(&parts[..cut]);
            items.extend(match ender {
                0 => keys(&["esc"]),
                1 => keys(&["ctrl-c"]),
                _ => vec![Item::Input(bilbo_cli::console::terminal::Input::End)],
            });
            let (run, terminal) = walk(sandbox.vars(), &["setup", "--ask"], items);
            let at = format!("cut {cut} ender {ender}: {:?}", run.stderr);
            assert_eq!(run.code, 1, "{at}");
            assert_eq!(run.stdout, "", "{at}");
            assert_eq!(sandbox.text(), held, "{at}");
            assert!(!lock_file(&sandbox).exists(), "{at}");
            assert!(!sandbox.notes().exists(), "{at}");
            assert!(find_keys(&sandbox.dir.join("state")).is_none(), "{at}");
            assert!(!leaked(&run, &terminal), "{at}");
        }
    }
    let mut no = keys(&parts);
    no.extend(keys(&["n"]));
    let (run, _) = walk(sandbox.vars(), &["setup", "--ask"], no);
    assert_eq!(run.code, 1);
    assert_eq!(sandbox.text(), held);
    assert!(find_keys(&sandbox.dir.join("state")).is_none());
    let (_, terminal) = walk(sandbox.vars(), &["setup", "--ask"], keys(&["n", "esc"]));
    assert!(
        has_line(
            &terminal.screen(),
            "■  Should a model write notes about your sessions?"
        ),
        "{:#?}",
        terminal.screen()
    );
    let (_, terminal) = walk(
        sandbox.vars(),
        &["setup", "--ask"],
        keys(&["n", "n", "esc"]),
    );
    assert!(
        has_line(&terminal.screen(), "■  Apply these changes?"),
        "{:#?}",
        terminal.screen()
    );
}

#[test]
fn a_config_that_changed_while_setup_asked_is_not_written_and_no_key_is_kept() {
    let sandbox = Sandbox::new("setup-walk-changed");
    sandbox.put(&declared(&sandbox));
    let mut items = keys(&FIRST_KEY[..5]);
    let file = sandbox.file();
    items.push(Item::Do(Box::new(move || {
        fs::write(&file, "# changed\n").expect("a write");
    })));
    items.extend(keys(&["y"]));
    let (run, terminal) = walk(sandbox.vars(), &["setup", "--ask"], items);
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(sandbox.text(), "# changed\n");
    assert!(has_line(&terminal.screen(), "└  Setup stopped."));
    assert!(
        run.stderr.contains(
            &"bilbo: the config changed while setup asked; run bilbo setup again".to_owned()
        ),
        "{:?}",
        run.stderr
    );
    assert!(find_keys(&sandbox.dir.join("state")).is_none());

    sandbox.put(&declared(&sandbox));
    let mut items = keys(&FIRST_KEY[..5]);
    let file = sandbox.file();
    items.push(Item::Do(Box::new(move || {
        fs::write(&file, "# changed\n").expect("a write");
    })));
    items.extend(keys(&["y"]));
    let (run, _) = walk_on(
        sandbox.vars(),
        &["setup", "--ask"],
        Scripted::new(items).failing_stop().failing_print(),
    );
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(sandbox.text(), "# changed\n");
    assert!(
        run.stderr.contains(
            &"bilbo: the config changed while setup asked; run bilbo setup again".to_owned()
        ),
        "{:?}",
        run.stderr
    );
    assert!(find_keys(&sandbox.dir.join("state")).is_none());
}

#[test]
fn a_config_bilbo_may_not_write_gets_the_lines_and_the_key() {
    let sandbox = Sandbox::new("setup-walk-linked");
    let target = sandbox.dir.join("managed.toml");
    fs::write(&target, declared(&sandbox)).expect("a target");
    symlink(&target, sandbox.file()).expect("a link");
    let (run, terminal) = walk(sandbox.vars(), &["setup", "--ask"], keys(&FIRST_KEY));
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    let lines = run.stderr.join("\n");
    assert!(lines.contains("key_command"), "{lines}");
    assert!(
        lines.contains(&format!(
            "your API key is saved in {}",
            key_file(&sandbox).display()
        )),
        "{lines}"
    );
    assert!(key_file(&sandbox).exists());
    assert!(
        fs::symlink_metadata(sandbox.file())
            .expect("a link")
            .file_type()
            .is_symlink()
    );
    assert!(has_line(&terminal.screen(), "└  Setup stopped."));
    assert_eq!(terminal.spins(), ["Saving your API key"]);
    assert!(!leaked(&run, &terminal));
}

#[test]
fn a_key_alone_over_a_config_bilbo_may_not_write_is_kept_and_nothing_is_set_by_hand() {
    let sandbox = Sandbox::new("setup-walk-linked-key-alone");
    sandbox.put(&declared(&sandbox));
    let (first, _) = walk(sandbox.vars(), &["setup", "--ask"], keys(&FIRST_KEY));
    assert_ne!(first.code, 2, "{:?}", first.stderr);
    let _ = fs::remove_file(lock_file(&sandbox));
    let target = sandbox.dir.join("managed.toml");
    fs::rename(sandbox.file(), &target).expect("the config moves");
    symlink(&target, sandbox.file()).expect("a link");
    let held = fs::read(&target).expect("the config");
    let (run, terminal) = walk(
        sandbox.vars(),
        &["setup", "--ask"],
        keys(&[
            "enter",
            "enter",
            "enter",
            "sk-test-PLUM-9999",
            "enter",
            "enter",
        ]),
    );
    let screen = terminal.screen();
    let (code, end) = timers_end();
    assert_eq!(i32::from(run.code), code, "{:?} {screen:?}", run.stderr);
    assert!(has_line(&screen, &format!("└  {end}")), "{screen:?}");
    assert!(run.stdout.starts_with("notes\t"), "{}", run.stdout);
    assert!(run.stdout.contains("\nrefresh-timer\t"), "{}", run.stdout);
    assert!(
        screen
            .iter()
            .any(|line| line.starts_with("◆  No setting changed in ")),
        "{screen:?}"
    );
    assert!(!has_line(&screen, "└  Setup stopped."), "{screen:?}");
    assert!(
        !run.stderr
            .iter()
            .any(|line| line.contains("set them by hand")),
        "{:?}",
        run.stderr
    );
    assert_eq!(
        fs::read_to_string(key_file(&sandbox)).expect("the key file"),
        "sk-test-PLUM-9999\n"
    );
    assert_eq!(fs::read(&target).expect("the config"), held);
    let spins = terminal.spins();
    assert_eq!(
        spins.first().map(String::as_str),
        Some("Saving your API key")
    );
    assert!(spins.len() > 1, "{spins:?}");
    assert!(!leaked(&run, &terminal));
}

#[test]
fn enter_at_every_screen_changes_nothing() {
    let first = Sandbox::new("setup-walk-enter-key");
    first.put(&declared(&first));
    walk(first.vars(), &["setup", "--ask"], keys(&FIRST_KEY));
    let home = |sandbox: &Sandbox| sandbox.dir.join("home");
    let tail = |sandbox: &Sandbox| {
        format!(
            "[setup]\nnotes = \"{n}\"\n\n[[follow]]\npath = \"{h}/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"{n}\"\nkind = \"markdown\"\n",
            n = sandbox.notes().display(),
            h = home(sandbox).display()
        )
    };
    let hand_written = Sandbox::new("setup-walk-enter-codex");
    hand_written.put(&format!(
        "[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"openai\"\n\n[llm.openai]\nvia = \"tool\"\n\n{}",
        tail(&hand_written)
    ));
    let from_variable = Sandbox::new("setup-walk-enter-sends");
    from_variable.put(&format!(
        "[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"api\"\n\n{}",
        tail(&from_variable)
    ));
    let _ = fs::remove_file(lock_file(&first));
    for (sandbox, enters) in [(&first, 5), (&hand_written, 4), (&from_variable, 5)] {
        fs::create_dir_all(sandbox.notes()).expect("notes");
        let held = sandbox.text();
        let (run, terminal) = walk(
            sandbox.vars(),
            &["setup", "--ask"],
            keys(&vec!["enter"; enters]),
        );
        let screen = terminal.screen();
        assert!(
            screen
                .iter()
                .any(|line| line.starts_with("◆  No setting changed in ")),
            "{screen:#?}"
        );
        assert_eq!(sandbox.text(), held);
        assert!(!lock_file(sandbox).exists());
        assert_eq!(i32::from(run.code), timers_end().0, "{:?}", run.stderr);
    }
}

#[test]
fn a_second_plain_run_shows_the_box_alone() {
    let sandbox = Sandbox::new("setup-walk-second");
    sandbox.put("");
    let home = sandbox.dir.join("home");
    fs::create_dir_all(home.join("vault")).expect("a folder");
    fs::create_dir_all(home.join("Notes")).expect("a folder");
    walk(
        sandbox.vars(),
        &["setup"],
        keys(&["y", "down", "~/vault", "enter", "enter", "y"]),
    );
    let held = sandbox.text();
    let (run, terminal) = walk(sandbox.vars(), &["setup"], keys(&["y"]));
    assert_eq!(sandbox.text(), held);
    let screen = terminal.screen();
    let upto = screen
        .iter()
        .position(|line| line.starts_with("◆  No setting changed in "))
        .expect("the no-change line");
    let program = if cfg!(target_os = "macos") {
        "launchctl"
    } else {
        "systemctl"
    };
    let scheduler = format!(
        "│  {:<73}│",
        format!("Skip scheduling background checks because bilbo couldn't find {program}")
    );
    assert_eq!(
        screen[..upto],
        [
            "┌  bilbo setup",
            "│",
            "●  bilbo couldn't find Claude Code, Codex or Antigravity.",
            "│  Once one is available, run",
            "│  bilbo setup",
            "│",
            "●  No tool is checked, so setup skips the AI notes part.",
            "│",
            "◇  Setup will ──────────────────────────────────────────────────────────────╮",
            "│                                                                           │",
            "│  Skip plugin installation                                                 │",
            "│  Collect no new sessions                                                  │",
            "│  Search your notes in ~/Notes and ~/vault, and never change them          │",
            "│  Save the notes your agents write in ~/.local/share/bilbo/notes           │",
            "│  Send nothing to a model                                                  │",
            scheduler.as_str(),
            "│                                                                           │",
            "├───────────────────────────────────────────────────────────────────────────╯",
            "│",
            "◇  Apply these changes?",
            "│  Yes",
            "│",
        ]
    );
    assert_eq!(i32::from(run.code), timers_end().0);
}

#[test]
fn a_line_the_file_sets_with_a_dotted_key_stops_the_whole_save() {
    let sandbox = Sandbox::new("setup-walk-dotted");
    let start = format!("derive.enabled = true\n\n{}", declared(&sandbox));
    sandbox.put(&start);
    fs::create_dir_all(sandbox.dir.join("home/vault")).expect("a folder");
    let (run, _) = walk(
        sandbox.vars(),
        &["setup", "--ask"],
        keys(&["y", "~/vault", "enter", "enter", "n", "y"]),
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
    assert_eq!(sandbox.text(), start);
}

#[test]
fn an_agents_folder_that_cannot_be_one_stops_the_run_before_it_asks() {
    let sandbox = Sandbox::new("setup-walk-agents");
    sandbox.put("# mine\n");
    let file = sandbox.dir.join("home/a-file");
    fs::create_dir_all(sandbox.dir.join("home")).expect("home");
    fs::write(&file, "x").expect("a file");
    let last = |run: &Run| run.stderr.last().cloned().unwrap_or_default();
    let (run, terminal) = walk(
        sandbox.vars(),
        &["setup", "--notes", &file.display().to_string()],
        Vec::new(),
    );
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    assert_eq!(
        last(&run),
        format!("bilbo: {} is not a folder", file.display())
    );
    assert_eq!(sandbox.text(), "# mine\n");
    assert_eq!(terminal.opens(), 0);
    let bell = sandbox.dir.join("home/bell\u{7}");
    let (run, terminal) = walk(
        sandbox.vars(),
        &["setup", "--notes", &bell.display().to_string()],
        Vec::new(),
    );
    assert_eq!(run.code, 1);
    assert!(
        last(&run).contains("holds a control character, U+0007"),
        "{}",
        last(&run)
    );
    assert_eq!(terminal.opens(), 0);
    let inside = sandbox.dir.join("store/notes");
    let (run, terminal) = walk(
        sandbox.vars(),
        &["setup", "--notes", &inside.display().to_string()],
        Vec::new(),
    );
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert!(
        last(&run).contains(&format!("{} is inside the store root", inside.display())),
        "{}",
        last(&run)
    );
    assert_eq!(terminal.opens(), 0);
    let vault = sandbox.dir.join("home/vault");
    fs::create_dir_all(&vault).expect("a vault");
    sandbox.put(&format!(
        "[[follow]]\npath = \"{}\"\nkind = \"markdown\"\n",
        vault.display()
    ));
    let held = sandbox.text();
    let home = sandbox.dir.join("home");
    let (run, terminal) = walk(
        sandbox.vars(),
        &["setup", "--notes", &home.display().to_string()],
        Vec::new(),
    );
    assert_eq!(run.code, 1);
    assert_eq!(
        last(&run),
        format!(
            "bilbo: {} holds {}, a folder bilbo only reads",
            home.display(),
            vault.display()
        )
    );
    assert_eq!(sandbox.text(), held);
    assert_eq!(terminal.opens(), 0);
    let below = vault.join("below");
    fs::create_dir_all(&below).expect("a folder in the vault");
    let (run, terminal) = walk(
        sandbox.vars(),
        &["setup", "--notes", &below.display().to_string()],
        Vec::new(),
    );
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        last(&run),
        format!(
            "bilbo: {} is inside {}, a folder bilbo only reads",
            below.display(),
            vault.display()
        )
    );
    assert_eq!(run.stdout, "");
    assert_eq!(sandbox.text(), held);
    assert_eq!(terminal.opens(), 0);
    let mut vars = sandbox.vars();
    vars.insert(
        "BILBO_SETUP_NOTES".to_owned(),
        sandbox.dir.join("home/one").into_os_string(),
    );
    let (run, terminal) = walk(
        vars,
        &[
            "setup",
            "--notes",
            &sandbox.dir.join("home/two").display().to_string(),
        ],
        Vec::new(),
    );
    assert_eq!(run.code, 2);
    assert!(
        run.stderr.contains(
            &"bilbo: --notes does not stand with BILBO_SETUP_NOTES set to another folder: the note skill reads the variable"
                .to_owned()
        ),
        "{:?}",
        run.stderr
    );
    assert_eq!(terminal.opens(), 0);
    let mut vars = sandbox.vars();
    vars.insert(
        "BILBO_SETUP_NOTES".to_owned(),
        sandbox.dir.join("home/one").into_os_string(),
    );
    {
        use std::os::unix::ffi::OsStringExt;
        let mut bytes = sandbox.dir.join("home").into_os_string().into_vec();
        bytes.extend_from_slice(b"/caf\xff");
        let mut odd = sandbox.vars();
        odd.insert("BILBO_SETUP_NOTES".to_owned(), OsString::from_vec(bytes));
        let (run, terminal) = walk(odd, &["setup"], Vec::new());
        assert_eq!(run.code, 1, "{:?}", run.stderr);
        assert_eq!(
            last(&run),
            "bilbo: That path holds a character bilbo can't keep in its settings. Rename the part that contains it, or choose another folder.".to_owned()
        );
        assert_eq!(terminal.opens(), 0);
    }
    let (run, terminal) = walk(
        vars.clone(),
        &["setup", "--notes", "~/one"],
        vec![Item::Input(bilbo_cli::console::terminal::Input::End)],
    );
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(terminal.opens(), 1);
    let (run, terminal) = walk(vars.clone(), &["setup", "--notes", "relative"], Vec::new());
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert!(
        run.stderr
            .iter()
            .any(|line| line.starts_with("bilbo: --notes ")),
        "{:?}",
        run.stderr
    );
    assert!(
        !run.stderr
            .iter()
            .any(|line| line.contains("does not stand with"))
    );
    assert_eq!(terminal.opens(), 0);
    {
        use std::os::unix::ffi::OsStringExt;
        let mut bytes = sandbox.dir.join("home").into_os_string().into_vec();
        bytes.extend_from_slice(b"/caf\xff");
        let mut odd = vars.clone();
        odd.insert("BILBO_SETUP_NOTES".to_owned(), OsString::from_vec(bytes));
        let elsewhere = sandbox.dir.join("home/else").display().to_string();
        let (run, terminal) = walk(odd, &["setup", "--notes", &elsewhere], Vec::new());
        assert_eq!(run.code, 2, "{:?}", run.stderr);
        assert!(
            run.stderr
                .iter()
                .any(|line| line.contains("does not stand with BILBO_SETUP_NOTES")),
            "{:?}",
            run.stderr
        );
        assert_eq!(terminal.opens(), 0);
    }
    sandbox.put("this is not toml [");
    let (run, terminal) = walk(vars, &["setup", "--notes", "~/two"], Vec::new());
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert!(
        run.stderr.contains(
            &"bilbo: --notes does not stand with BILBO_SETUP_NOTES set to another folder: the note skill reads the variable"
                .to_owned()
        ),
        "{:?}",
        run.stderr
    );
    assert_eq!(terminal.opens(), 0);
    let (run, terminal) = walk(
        sandbox.vars(),
        &["setup", "--notes", "relative"],
        Vec::new(),
    );
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert!(
        !run.stderr
            .iter()
            .any(|line| line.starts_with("bilbo: --notes")),
        "{:?}",
        run.stderr
    );
    assert!(
        run.stderr[0].starts_with("bilbo: ") && run.stderr[0].contains("config.toml"),
        "{:?}",
        run.stderr
    );
    assert_eq!(terminal.opens(), 0);
}

#[test]
fn a_refused_path_is_made_terminal_safe_before_it_is_said() {
    let sandbox = Sandbox::new("setup-walk-line-feed");
    sandbox.put("# mine\n");
    let home = sandbox.dir.join("home");
    fs::create_dir_all(&home).expect("home");
    let given = format!("{}/two\nlines", home.display());
    let (run, terminal) = walk(sandbox.vars(), &["setup", "--notes", &given], Vec::new());
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(
        run.stderr,
        [format!(
            "bilbo: {}/two\\nlines holds a control character, U+000A",
            home.display()
        )]
    );
    assert_eq!(terminal.opens(), 0);
    assert_eq!(sandbox.text(), "# mine\n");
    fs::write(&given, "x").expect("a file with that name");
    let (run, terminal) = walk(sandbox.vars(), &["setup", "--notes", &given], Vec::new());
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert_eq!(run.stderr.len(), 1, "{:?}", run.stderr);
    assert!(
        run.stderr[0].starts_with(&format!("bilbo: {}/two\\nlines ", home.display())),
        "{:?}",
        run.stderr
    );
    assert_eq!(terminal.opens(), 0);
}

#[test]
fn a_run_with_nobody_is_not_stopped_by_two_notes_folders() {
    let sandbox = Sandbox::new("setup-nobody-two-notes");
    sandbox.put("");
    let home = sandbox.dir.join("home");
    let mut vars = sandbox.vars();
    vars.insert(
        "BILBO_SETUP_NOTES".to_owned(),
        home.join("one").into_os_string(),
    );
    let two = home.join("two").display().to_string();
    let run = bilbo(vars, &["setup", "--notes", &two]);
    if cfg!(target_os = "macos") {
        assert_eq!(run.code, 1);
        assert_eq!(
            run.stderr,
            ["bilbo: 2 steps failed: refresh-timer, derive-timer; bilbo setup tries them again"]
        );
    } else {
        assert_eq!(run.code, 0);
        assert_eq!(run.stderr, Vec::<String>::new());
    }
    assert_eq!(
        run.stdout,
        nothing_on_path_rows(&format!(
            "notes\tinstalled\tmade {two} and followed it in {}, after the default follows it would replace",
            sandbox.file().display()
        ))
    );
}

#[test]
fn bilbos_own_folder_is_not_offered_when_a_variable_names_the_agents_folder() {
    let sandbox = Sandbox::new("setup-walk-own");
    let home = sandbox.dir.join("home");
    fs::create_dir_all(home.join(".local/share/bilbo/notes")).expect("own");
    fs::create_dir_all(home.join("second")).expect("second");
    fs::create_dir_all(home.join("agents")).expect("agents");
    sandbox.put(&format!(
        "setup.suggest = [\"{}\", \"{}\"]\n",
        home.join(".local/share/bilbo/notes").display(),
        home.join("second").display()
    ));
    let mut vars = sandbox.vars();
    vars.insert(
        "BILBO_SETUP_NOTES".to_owned(),
        home.join("agents").into_os_string(),
    );
    let (_, terminal) = walk(vars, &["setup"], keys(&["y", "enter", "y"]));
    let screen = terminal.screen();
    assert!(
        screen
            .iter()
            .any(|line| line.contains("Search your notes in ~/second, and never change them")),
        "{screen:#?}"
    );
    assert!(
        !screen
            .iter()
            .any(|line| line.contains("Search your notes in")
                && line.contains(".local/share/bilbo/notes")),
        "{screen:#?}"
    );
}

#[test]
fn a_yes_left_under_ask_adds_the_kind_and_the_box_says_so() {
    let sandbox = Sandbox::new("setup-walk-kind");
    fs::create_dir_all(sandbox.notes()).expect("notes");
    let start = format!(
        "[setup]\nnotes = \"{n}\"\n\n[derive]\nenabled = true\nin = [\"garden\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"api\"\n\n{s}\n[[follow]]\npath = \"{n}\"\nkind = \"markdown\"\n",
        n = sandbox.notes().display(),
        s = declared(&sandbox)
    );
    sandbox.put(&start);
    let (run, terminal) = walk(
        sandbox.vars(),
        &["setup", "--ask"],
        keys(&["enter", "enter", "enter", "enter", "enter"]),
    );
    let screen = terminal.screen();
    assert!(
        screen
            .iter()
            .any(|line| line.contains("Kept your key settings")),
        "{screen:#?}"
    );
    assert!(
        screen.iter().any(|line| line
            .contains("Send text from your finished Claude Code sessions to Anthropic for AI")),
        "{screen:#?}"
    );
    assert!(
        screen.iter().any(
            |line| line.contains("Also send Anthropic text selected in your settings (garden)")
        ),
        "{screen:#?}"
    );
    assert_eq!(
        sandbox.text(),
        start.replace(
            "[derive]\nenabled = true\nin = [\"garden\"]\n",
            "[derive]\nenabled = true\nin = [\"garden\"]\nall = [\"session\"]\n"
        )
    );
    assert_eq!(i32::from(run.code), timers_end().0, "{:?}", run.stderr);
}

#[test]
fn a_config_at_a_key_files_path_stops_a_persons_run_before_it_asks() {
    use bilbo_setup::secret::{Holder, Slot};
    let sandbox = Sandbox::new("setup-walk-at-key");
    sandbox.put("");
    let file = key_file(&sandbox);
    let slot = Slot {
        service: "bilbo".to_owned(),
        account: "anthropic".to_owned(),
    };
    let mut vars = sandbox.vars();
    vars.insert("BILBO_CONFIG".to_owned(), file.clone().into_os_string());
    let command =
        bilbo_cli::setup::keyfile::KeyFile::new(layout_of(&sandbox), file.clone(), "/bin/sh")
            .command(&slot)
            .expect("a command");
    let folder = file.parent().expect("keys");
    fs::create_dir_all(folder).expect("keys");
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).expect("a mode");
    let text = format!(
        "# the first line\n[derive]\nenabled = true\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"api\"\n\n[llm.anthropic.api]\nkey_command = {}\n",
        toml_list(&command)
    );
    fs::write(&file, &text).expect("a config");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("a mode");
    for mode in [0o700, 0o755] {
        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).expect("a mode");
        let (run, terminal) = walk(vars.clone(), &["setup"], Vec::new());
        assert_eq!(run.code, 2, "{mode:o}: {:?}", run.stderr);
        assert_eq!(run.stdout, "");
        assert_eq!(
            run.stderr.last().cloned().unwrap_or_default(),
            format!(
                "bilbo: {} is the config file: bilbo keeps no key there",
                file.display()
            ),
            "{mode:o}"
        );
        assert_eq!(terminal.opens(), 0, "{mode:o}");
        assert_eq!(fs::read_to_string(&file).expect("the config"), text);
        assert_eq!(fs::read_dir(folder).expect("keys").count(), 1);
    }
}

#[test]
fn a_kind_derive_refuses_stops_a_persons_run_before_it_asks() {
    let sandbox = Sandbox::new("setup-walk-kinds");
    for (all, said) in [
        (
            "[\"note\", \"session\"]",
            "derive.all: 'note' is the kind of the notes derive writes; the kinds are conversation, markdown, session",
        ),
        (
            "[\"frob\"]",
            "derive.all: no reader reads the kind 'frob'; the kinds are conversation, markdown, session",
        ),
    ] {
        let start = format!("derive.all = {all}\n");
        sandbox.put(&start);
        let (run, terminal) = walk(sandbox.vars(), &["setup"], Vec::new());
        assert_eq!(run.code, 2, "{:?}", run.stderr);
        assert_eq!(
            run.stderr.last().cloned().unwrap_or_default(),
            format!("bilbo: {said}")
        );
        assert_eq!(terminal.opens(), 0);
        assert_eq!(sandbox.text(), start);
    }
}

#[test]
fn a_keep_that_fails_is_said_and_leaks_nothing() {
    let sandbox = Sandbox::new("setup-walk-failed-keep");
    sandbox.put(&declared(&sandbox));
    let state = Store::state_folder(&layout_of(&sandbox), true)
        .expect("a state folder")
        .expect("made");
    fs::write(state.path().join("keys"), "in the way").expect("a file");
    let held = sandbox.text();
    let (run, terminal) = walk(sandbox.vars(), &["setup", "--ask"], keys(&FIRST_KEY));
    let screen = terminal.screen();
    assert!(
        has_line(&screen, "▲  bilbo couldn't save your API key."),
        "{screen:#?}"
    );
    let store = if cfg!(target_os = "macos") {
        "keychain"
    } else {
        "keyring"
    };
    assert!(
        has_line(
            &screen,
            &format!("●  bilbo can't use a {store} here. When you finish setup,")
        ),
        "{screen:#?}"
    );
    let rows = unpainted(&run.human);
    let row = |name: &str| {
        rows.lines()
            .find(|line| line.contains(name))
            .map(str::to_owned)
            .unwrap_or_default()
    };
    assert!(row("API key").ends_with("Failed: cannot write"), "{rows}");
    let timer = if cfg!(target_os = "macos") {
        "Failed: launchctl is not on PATH"
    } else {
        "Not scheduled. bilbo couldn't find systemctl."
    };
    assert!(row("AI notes").ends_with(timer), "{rows}");
    assert!(!screen.iter().any(|line| line.contains("may have changed")));
    assert!(run.human.contains("API key"), "{}", run.human);
    assert!(run.human.contains("Failed:"), "{}", run.human);
    assert!(
        !sandbox.text().contains("key_command"),
        "{}",
        sandbox.text()
    );
    assert_ne!(sandbox.text(), held);
    assert_eq!(run.code, 1, "{:?}", run.stderr);
    assert!(!leaked(&run, &terminal));
}

#[test]
fn a_providers_via_variable_skips_the_model_questions() {
    let sandbox = Sandbox::new("setup-walk-via-variable");
    let start = declared(&sandbox);
    sandbox.put(&start);
    let mut vars = sandbox.vars();
    vars.insert("BILBO_LLM_ANTHROPIC_VIA".to_owned(), "tool".into());
    let (run, terminal) = walk(vars, &["setup"], keys(&["y"]));
    let screen = terminal.screen();
    assert_eq!(i32::from(run.code), timers_end().0, "{:?}", run.stderr);
    assert!(
        has_line(
            &screen,
            "●  Setup skips the AI notes questions while BILBO_LLM_ANTHROPIC_VIA is set."
        ),
        "{screen:#?}"
    );
    assert!(
        !screen
            .iter()
            .any(|line| line.contains("Should a model write notes")),
        "{screen:#?}"
    );
    let text = sandbox.text();
    assert!(!text.contains("derive"), "{text}");
    assert!(!text.contains("llm"), "{text}");
}

#[test]
fn later_keeps_ai_notes_off_with_a_key_in_the_environment() {
    let sandbox = Sandbox::new("setup-walk-later");
    sandbox.put(&declared(&sandbox));
    let mut vars = sandbox.vars();
    vars.insert("ANTHROPIC_API_KEY".to_owned(), "sk-test-PLUM-7391".into());
    let (run, terminal) = walk(vars, &["setup"], keys(&["y", "enter", "enter", "y"]));
    let text = sandbox.text();
    assert!(text.contains("enabled = false"), "{text}");
    assert!(!text.contains("enabled = true"), "{text}");
    assert!(!leaked(&run, &terminal));
}

#[test]
fn nothing_is_kept_before_the_yes() {
    let sandbox = Sandbox::new("setup-walk-before-yes");
    sandbox.put(&declared(&sandbox));
    let mut items = keys(&FIRST_KEY[..5]);
    items.extend(keys(&["n"]));
    let (run, _) = walk(sandbox.vars(), &["setup", "--ask"], items);
    assert_eq!(run.code, 1);
    assert!(find_keys(&sandbox.dir.join("state")).is_none());
    let own = Sandbox::new("setup-walk-before-yes-own");
    own.put("");
    let start = format!(
        "[derive]\nenabled = true\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"api\"\n\n[llm.anthropic.api]\nkey_command = {}\n\n{}",
        setups_own_command(&own),
        declared(&own)
    );
    own.put(&start);
    let mut items = keys(&["n", "y", "enter", "sk-test-PLUM-7391", "enter"]);
    items.extend(keys(&["n"]));
    let (run, _) = walk(own.vars(), &["setup", "--ask"], items);
    assert_eq!(run.code, 1);
    assert!(find_keys(&own.dir.join("state")).is_none());
    assert_eq!(own.text(), start);
}

#[test]
fn a_run_that_is_handed_no_terminal_asks_nothing_and_keeps_no_key() {
    let sandbox = Sandbox::new("setup-no-terminal");
    sandbox.put("");
    let run = bilbo(sandbox.vars(), &["setup"]);
    assert!(run.notices.is_empty(), "{:?}", run.notices);
    assert_eq!(
        run.stdout,
        nothing_on_path_rows(&format!(
            "notes\tinstalled\tmade {} and followed it in {}, after the default follows it would replace",
            sandbox.notes().display(),
            sandbox.file().display()
        ))
    );
    assert_eq!(run.human, run.stdout);
    let home = sandbox.dir.join("home");
    assert_eq!(
        sandbox.text(),
        format!(
            "[[follow]]\npath = \"{0}/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"{0}/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"{0}/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n[[follow]]\npath = \"{1}\"\nkind = \"markdown\"\n",
            home.display(),
            sandbox.notes().display()
        )
    );
    assert!(find_keys(&sandbox.dir).is_none());
}

#[test]
fn the_sentences_need_a_terminal_and_a_human_view() {
    let sandbox = Sandbox::new("setup-sentences");
    sandbox.put("");
    let (run, _) = walk(sandbox.vars(), &["setup"], keys(&["n", "y"]));
    let tally = if cfg!(target_os = "macos") {
        "2 of 7 steps failed"
    } else {
        "Setup done"
    };
    assert!(run.human.contains(tally), "{}", run.human);
    assert!(run.stdout.starts_with("notes\t"), "{}", run.stdout);
    assert!(!run.stdout.contains("api-key"));
    assert!(!run.stdout.contains(tally));
    let keyed = Sandbox::new("setup-sentences-key");
    keyed.put(&declared(&keyed));
    let (run, _) = walk(keyed.vars(), &["setup", "--ask"], keys(&FIRST_KEY));
    let human = unpainted(&run.human);
    assert!(
        human.contains("◆  API key             Saved in\n"),
        "{human}"
    );
    assert!(
        human.contains(&key_file(&keyed).display().to_string()),
        "{human}"
    );
    assert!(human.contains("readable only by you"), "{human}");
    assert_eq!(run.stdout.lines().count(), 7, "{}", run.stdout);
    assert!(
        run.stdout.lines().all(|row| {
            let step = row.split('\t').next().unwrap_or_default();
            [
                "notes",
                "claude",
                "codex",
                "codex-hooks",
                "agy",
                "refresh-timer",
                "derive-timer",
            ]
            .contains(&step)
        }),
        "{}",
        run.stdout
    );
    assert!(!run.stdout.contains("keys/"), "{}", run.stdout);
    let other = Sandbox::new("setup-sentences-nobody");
    other.put("");
    let nobody = bilbo(other.vars(), &["setup"]);
    assert_eq!(nobody.human, nobody.stdout);
}

#[test]
fn after_a_removal_an_empty_line_is_later() {
    let sandbox = Sandbox::new("setup-walk-removed-key");
    sandbox.put(&declared(&sandbox));
    walk(sandbox.vars(), &["setup", "--ask"], keys(&FIRST_KEY));
    assert!(key_file(&sandbox).exists());
    let first = sandbox.text();
    bilbo(sandbox.vars(), &["setup", "--remove"]);
    assert!(!key_file(&sandbox).exists());
    assert_eq!(sandbox.text(), first);
    let (_, terminal) = walk(sandbox.vars(), &["setup", "--ask"], keys(&["enter"; 5]));
    let screen = terminal.screen();
    let asked = bilbo_cli::setup::texts::KEYS_KEY[1].1;
    assert!(
        terminal
            .last_lines()
            .iter()
            .any(|line| line.contains(asked)),
        "{:#?}",
        terminal.last_lines()
    );
    let at = screen
        .iter()
        .position(|line| line == "│  No key entered")
        .expect("the fold");
    assert_eq!(
        screen[at + 2],
        "●  bilbo can't send anything to Anthropic without the key. To add it later, run"
    );
    assert!(
        has_line(
            &screen,
            "│  Send nothing to Anthropic until you add your API key                     │"
        ),
        "{screen:#?}"
    );
    let slot = key_file(&sandbox).display().to_string();
    let own = first
        .replace("enabled = true", "enabled = false")
        .replace(
            &format!(
                "key_command = [\"/bin/sh\", \"-c\", \"IFS= read -r key < \\\"$1\\\" && printf '%s\\\\n' \\\"$key\\\"\", \"sh\", \"{slot}\"]"
            ),
            "key_command = []",
        );
    assert_eq!(sandbox.text(), own);
    let typed = Sandbox::new("setup-walk-removed-key-typed");
    typed.put(&declared(&typed));
    walk(typed.vars(), &["setup", "--ask"], keys(&FIRST_KEY));
    bilbo(typed.vars(), &["setup", "--remove"]);
    assert!(!key_file(&typed).exists());
    assert_eq!(
        typed.text(),
        first.replace(
            &sandbox.dir.display().to_string(),
            &typed.dir.display().to_string()
        )
    );
    let (run, terminal) = walk(
        typed.vars(),
        &["setup", "--ask"],
        keys(&[
            "enter",
            "enter",
            "enter",
            "sk-test-PLUM-7391",
            "enter",
            "enter",
        ]),
    );
    assert_eq!(
        fs::read(key_file(&typed)).expect("the key"),
        b"sk-test-PLUM-7391\n"
    );
    let screen = terminal.screen();
    assert!(!screen.iter().any(|line| line.contains("may have changed")));
    let text = typed.text();
    assert!(text.contains("enabled = true"), "{text}");
    assert!(
        text.contains(&key_file(&typed).display().to_string()),
        "{text}"
    );
    assert!(!leaked(&run, &terminal));
}

#[test]
fn a_store_that_could_not_be_asked_keeps_the_key_settings() {
    let sandbox = Sandbox::new("setup-walk-unasked");
    sandbox.put(&declared(&sandbox));
    walk(sandbox.vars(), &["setup", "--ask"], keys(&FIRST_KEY));
    let file = key_file(&sandbox);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).expect("a mode");
    let held = sandbox.text();
    let (_, terminal) = walk(sandbox.vars(), &["setup", "--ask"], keys(&["enter"; 5]));
    let screen = terminal.screen();
    assert!(
        screen
            .iter()
            .any(|line| line.contains("Kept your key settings")),
        "{screen:#?}"
    );
    assert!(
        screen
            .iter()
            .any(|line| line.starts_with("◆  No setting changed in ")),
        "{screen:#?}"
    );
    assert_eq!(sandbox.text(), held);
    assert_eq!(fs::read(&file).expect("the key"), b"sk-test-PLUM-7391\n");
    assert_eq!(
        fs::metadata(&file).expect("a file").permissions().mode() & 0o777,
        0o644
    );
}

#[test]
fn the_notes_step_writes_no_config_in_a_persons_run() {
    let sandbox = Sandbox::new("setup-walk-notes-step");
    fs::create_dir_all(sandbox.notes()).expect("the notes folder");
    sandbox.put(&declared(&sandbox));
    let (run, terminal) = walk(sandbox.vars(), &["setup"], keys(&["n", "y"]));
    let screen = terminal.screen();
    assert!(
        screen
            .iter()
            .any(|line| line.starts_with("◆  Saved your settings in ")),
        "{screen:#?}"
    );
    let text = sandbox.text();
    assert!(
        text.ends_with(&format!(
            "[[follow]]\npath = \"{}\"\nkind = \"markdown\"\n",
            sandbox.notes().display()
        )),
        "{text}"
    );
    assert!(
        run.stdout.starts_with(&format!(
            "notes\tkept\t{} is followed as markdown\n",
            sandbox.notes().display()
        )),
        "{}",
        run.stdout
    );
}

#[test]
fn a_default_config_that_links_to_a_key_slot_stops_a_persons_run_with_no_keys_folder() {
    let sandbox = Sandbox::new("setup-walk-link-slot");
    let (vars, config) = sandbox.bare();
    let slot = sandbox.dir.join("state/bilbo/keys/anthropic");
    fs::create_dir_all(config.parent().expect("a folder")).expect("a config folder");
    symlink(&slot, &config).expect("a link");
    let (run, terminal) = walk(vars, &["setup"], Vec::new());
    assert_eq!(run.code, 2, "{:?}", run.stderr);
    assert_eq!(
        run.stderr.last().cloned().unwrap_or_default(),
        format!(
            "bilbo: {} is the config file: bilbo keeps no key there",
            slot.display()
        )
    );
    assert_eq!(terminal.opens(), 0);
    assert!(!slot.parent().expect("keys").exists());
}

#[test]
fn setup_does_not_write_a_follow_a_rule_names() {
    use bilbo_cli::setup::answers::{Planned, Read};
    use bilbo_cli::setup::landing::Stopped;
    let sandbox = Sandbox::new("setup-save-ruled");
    let config = sandbox.file();
    let home = sandbox.dir.join("home");
    let private = home.join("private");
    let text = format!("exclude = [{{ path = \"{}\" }}]\n", private.display());
    sandbox.put(&text);
    let read = Read {
        present: true,
        bytes: text.clone().into_bytes(),
    };
    let now = saving::now(&home);
    let mut answers = saving::answers();
    answers.follow = Planned {
        owed: true,
        list: vec![bilbo_entries::follows::Follow {
            path: private.clone(),
            kind: None,
        }],
        ..Planned::default()
    };

    let wiring = saving::Wiring::new(&sandbox.dir);
    let refused = bilbo_cli::setup::answers::save(&saving::request(
        &now,
        &answers,
        &config,
        &read,
        &wiring,
        &|_| Ok(()),
    ));

    let Err(Stopped::Refused(refusal)) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(
        refusal.reason,
        format!(
            "exclude names the path {}, which is or holds {}: take one of the two out of the config",
            private.display(),
            private.display()
        )
    );
    assert_eq!(
        refusal.message().plain_lines(),
        [format!(
            "bilbo: cannot save the answers in {}: {}",
            config.display(),
            refusal.reason
        )]
    );
    assert_eq!(sandbox.text(), text);
}

#[test]
fn setup_does_not_write_a_default_follow_a_rule_names() {
    use bilbo_cli::setup::answers::{Planned, Read};
    let sandbox = Sandbox::new("setup-save-ruled-default");
    let config = sandbox.file();
    let home = sandbox.dir.join("home");
    let text = format!(
        "exclude = [{{ path = \"{}\" }}]\n",
        home.join(".codex").display()
    );
    sandbox.put(&text);
    let read = Read {
        present: true,
        bytes: text.clone().into_bytes(),
    };
    let mut now = saving::now(&home);
    for held in &mut now.list {
        held.kind = None;
    }
    let mut answers = saving::answers();
    answers.follow = Planned {
        owed: true,
        list: now.list.clone(),
        ..Planned::default()
    };

    let wiring = saving::Wiring::new(&sandbox.dir);
    let saved = bilbo_cli::setup::answers::save(&saving::request(
        &now,
        &answers,
        &config,
        &read,
        &wiring,
        &|_| Ok(()),
    ));

    assert!(saving::written(&saved), "{saved:?}");
    let written = sandbox.text();
    assert!(written.contains(".claude/projects"), "{written}");
    assert!(written.contains("antigravity-cli/brain"), "{written}");
    assert!(!written.contains(".codex/sessions"), "{written}");
}

#[test]
fn a_notes_folder_a_rule_names_is_not_followed_and_says_why() {
    let sandbox = Sandbox::new("setup-notes-ruled");
    let notes = sandbox.notes();
    let text = format!("exclude = [{{ path = \"{}\" }}]\n", notes.display());
    sandbox.put(&text);

    let run = bilbo(sandbox.vars(), &["setup"]);

    let said = format!(
        "bilbo: cannot save the follow in {}: exclude names the path {}, which is or holds {}",
        sandbox.file().display(),
        notes.display(),
        notes.display()
    );
    assert!(run.stderr.contains(&said), "{:?}", run.stderr);
    assert_eq!(sandbox.text(), text);
}

#[test]
fn a_walk_does_not_save_a_follow_a_rule_names() {
    let sandbox = Sandbox::new("setup-walk-ruled");
    let home = sandbox.dir.join("home");
    let vault = home.join("vault");
    fs::create_dir_all(&vault).expect("a folder");
    fs::create_dir_all(home.join("Notes")).expect("a folder");
    let text = format!("exclude = [{{ path = \"{}\" }}]\n", vault.display());
    sandbox.put(&text);

    let (run, terminal) = walk(
        sandbox.vars(),
        &["setup"],
        keys(&["y", "down", "~/vault", "enter", "enter", "y"]),
    );

    let screen = terminal.screen();
    let why = format!(
        "exclude names the path {}, which is or holds {}",
        vault.display(),
        vault.display()
    );
    assert_ne!(run.code, 0, "{screen:#?}");
    assert!(
        run.stderr.iter().any(|line| line.contains(&why))
            || screen.iter().any(|line| line.contains("exclude names")),
        "{:?} {screen:#?}",
        run.stderr
    );
    assert_eq!(sandbox.text(), text);
}
