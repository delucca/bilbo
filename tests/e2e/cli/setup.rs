use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use bilbo_programs::{Fail, KEEPERS, Programs, plugin_folder};

use super::scratch::{Scratch, closed};
use rustix::termios::{InputModes, LocalModes, Termios};

use super::tty::{self, Look, Options, Step, Talk, Window};
use super::{Run, binary};

const NAMES: [&str; 5] = ["claude", "codex", "agy", "launchctl", "systemctl"];
const MARKETPLACE_ID: &str = "bilbo@bilbo";

struct World {
    scratch: Scratch,
    programs: Programs,
    tools: PathBuf,
    standins: PathBuf,
    bin: PathBuf,
    fixture: PathBuf,
}

type Row = (String, String, String);

fn rows(run: &Run) -> Vec<Row> {
    rows_of(&run.stdout)
}

fn rows_of(stdout: &str) -> Vec<Row> {
    stdout
        .lines()
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(fields.len(), 3, "{line}");
            (
                fields[0].to_owned(),
                fields[1].to_owned(),
                fields[2].to_owned(),
            )
        })
        .collect()
}

fn statuses(run: &Run) -> Vec<(String, String)> {
    rows(run)
        .into_iter()
        .map(|(step, status, _)| (step, status))
        .collect()
}

const STEPS: [&str; 7] = [
    "notes",
    "claude",
    "codex",
    "codex-hooks",
    "agy",
    "refresh-timer",
    "derive-timer",
];

fn snapshot(dir: &Path, found: &mut Vec<(String, Vec<u8>)>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .expect("a folder")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() && !path.is_symlink() {
            found.push((path.display().to_string(), Vec::new()));
            snapshot(&path, found);
        } else {
            let bytes = fs::read(&path).unwrap_or_default();
            found.push((path.display().to_string(), bytes));
        }
    }
}

// `cp` writes the copy: a child another test forks would hold a file this process has open for writing, and a program open for writing cannot start.
fn copy_binary(to: &Path) {
    let real = fs::canonicalize(binary()).expect("the binary");
    let copied = Command::new("cp")
        .arg(real)
        .arg(to)
        .status()
        .expect("cp runs");
    assert!(copied.success(), "{copied}");
}

fn run_raw(program: &Path, args: &[&str], env: Vec<(OsString, OsString)>) -> Run {
    let output = Command::new(program)
        .env_clear()
        .envs(env)
        .args(args)
        .output()
        .expect("bilbo runs");
    Run {
        code: output.status.code().expect("an exit code"),
        stdout: String::from_utf8(output.stdout).expect("UTF-8 stdout"),
        stderr: String::from_utf8(output.stderr).expect("UTF-8 stderr"),
    }
}

impl World {
    fn new(test: &str) -> World {
        let scratch = Scratch::new(test);
        let tools = scratch.dir.join("tools");
        let standins = scratch.dir.join("standins");
        let programs = Programs::write(&tools, &standins).expect("stand-ins");
        programs
            .set("codex", "version", env!("CARGO_PKG_VERSION"))
            .expect("a version");
        let fixture = scratch.dir.join("fixture");
        plugin_folder(&fixture).expect("a plugin folder");
        let world = World {
            bin: fs::canonicalize(binary()).expect("the binary"),
            scratch,
            programs,
            tools,
            standins,
            fixture,
        };
        world
            .programs
            .units(&world.units())
            .expect("the units' folder");
        world
    }

    fn home(&self) -> PathBuf {
        self.scratch.dir.join("home")
    }

    fn units(&self) -> PathBuf {
        if cfg!(target_os = "macos") {
            self.home().join("Library/LaunchAgents")
        } else {
            self.home().join(".config/systemd/user")
        }
    }

    fn logs(&self) -> PathBuf {
        self.scratch.dir.join("state/bilbo/timer")
    }

    fn unit_files(&self, verb: &str) -> Vec<PathBuf> {
        if cfg!(target_os = "macos") {
            vec![
                self.units()
                    .join(format!("io.github.delucca.bilbo.{verb}.plist")),
            ]
        } else {
            vec![
                self.units().join(format!("bilbo-{verb}.service")),
                self.units().join(format!("bilbo-{verb}.timer")),
            ]
        }
    }

    fn unit_text(&self, verb: &str) -> String {
        self.unit_files(verb)
            .iter()
            .map(|path| fs::read_to_string(path).expect("a unit file"))
            .collect()
    }

    fn package(&self, label: &str) -> PathBuf {
        let folder = self.scratch.dir.join(label);
        fs::create_dir_all(folder.join("bin")).expect("a bin folder");
        let program = folder.join("bin/bilbo");
        let real = fs::canonicalize(binary()).expect("the binary");
        if fs::hard_link(&real, &program).is_err() {
            copy_binary(&program);
        }
        program
    }

    fn plugin(&self, label: &str) -> PathBuf {
        let folder = self.scratch.dir.join(label);
        plugin_folder(&folder).expect("a plugin folder");
        folder
    }

    fn copies(&self) -> PathBuf {
        self.scratch.dir.join("state/bilbo/plugin")
    }

    fn setup_plugin(&self, program: &Path, folder: &Path) -> Run {
        let folder = folder.display().to_string();
        self.run_with(program, &["setup", "--plugin", &folder], &[])
    }

    fn run_with(&self, program: &Path, args: &[&str], extra: &[(&str, &str)]) -> Run {
        let mut env: Vec<(OsString, OsString)> = self
            .scratch
            .env()
            .into_iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect();
        env.push((OsString::from("PATH"), self.tools.clone().into_os_string()));
        for (name, value) in extra {
            env.retain(|(held, _)| held.as_os_str() != *name);
            env.push((OsString::from(name), OsString::from(value)));
        }
        run_raw(program, args, env)
    }

    fn setup(&self, program: &Path) -> Run {
        self.setup_with(program, &[])
    }

    fn setup_with(&self, program: &Path, extra: &[(&str, &str)]) -> Run {
        if program == self.bin {
            let fixture = self.fixture.display().to_string();
            self.run_with(program, &["setup", "--plugin", &fixture], extra)
        } else {
            self.run_with(program, &["setup"], extra)
        }
    }

    fn expected(&self, share: &Path, status: [&str; 7], extra: [&str; 7]) -> Vec<Row> {
        let share = share.display().to_string();
        let notes = self.home().join(".local/share/bilbo/notes");
        let config = self.scratch.dir.join("config/config.toml");
        let made = format!(
            "made {} and followed it in {}, after the default follows it would replace",
            notes.display(),
            config.display()
        );
        let details = [
            if status[0] == "installed" {
                made
            } else {
                format!("{} is followed as markdown", notes.display())
            },
            format!("{MARKETPLACE_ID} from {share}{}", extra[1]),
            format!("{MARKETPLACE_ID} from {share}{}", extra[2]),
            format!("Codex trusts 2 hooks of bilbo@bilbo{}", extra[3]),
            format!("bilbo from {share}{}", extra[4]),
            format!("{}{}", self.timer_line("refresh", "10m"), extra[5]),
            format!("{}{}{CLAUSE}", self.timer_line("derive", "30m"), extra[6]),
        ];
        STEPS
            .iter()
            .zip(status)
            .zip(details)
            .map(|((step, status), detail)| ((*step).to_owned(), status.to_owned(), detail))
            .collect()
    }

    fn log_len(&self) -> Vec<usize> {
        NAMES
            .iter()
            .map(|name| self.programs.log(name).len())
            .collect()
    }

    fn since(&self, before: &[usize]) -> Vec<String> {
        NAMES
            .iter()
            .zip(before)
            .flat_map(|(name, held)| {
                self.programs.log(name)[*held..]
                    .iter()
                    .map(|line| format!("{name} {line}"))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn loaded(&self, verb: &str) -> bool {
        if cfg!(target_os = "macos") {
            let held = format!(
                "gui/{}/io.github.delucca.bilbo.{verb}",
                rustix::process::getuid().as_raw()
            );
            self.programs.loaded_labels().contains(&held)
        } else {
            let unit = format!("bilbo-{verb}.timer");
            self.programs
                .get("systemctl", &format!("active.{unit}"))
                .as_deref()
                == Some("active")
                && self
                    .units()
                    .join("timers.target.wants")
                    .join(&unit)
                    .is_symlink()
        }
    }

    fn fail_load(&self, verb: &str) -> String {
        if cfg!(target_os = "macos") {
            let label = format!("io.github.delucca.bilbo.{verb}");
            self.programs
                .fail_for(
                    "launchctl",
                    "bootstrap",
                    Some(&label),
                    false,
                    Fail::Exit("no"),
                    false,
                )
                .expect("marked");
            format!("launchctl.fail.bootstrap.for.{label}")
        } else {
            let unit = format!("bilbo-{verb}.timer");
            self.programs
                .fail_for(
                    "systemctl",
                    "restart",
                    Some(&unit),
                    false,
                    Fail::Exit("no"),
                    false,
                )
                .expect("marked");
            format!("systemctl.fail.restart.for.{unit}")
        }
    }

    fn fail_unload(&self, verb: &str) -> String {
        if cfg!(target_os = "macos") {
            let label = format!("io.github.delucca.bilbo.{verb}");
            self.programs
                .fail_for(
                    "launchctl",
                    "bootout",
                    Some(&label),
                    false,
                    Fail::Exit("no"),
                    false,
                )
                .expect("marked");
            format!("launchctl.fail.bootout.for.{label}")
        } else {
            let unit = format!("bilbo-{verb}.timer");
            self.programs
                .fail_for(
                    "systemctl",
                    "disable",
                    Some(&unit),
                    false,
                    Fail::Exit("no"),
                    false,
                )
                .expect("marked");
            format!("systemctl.fail.disable.for.{unit}")
        }
    }

    fn lift(&self, state_file: &str) {
        fs::remove_file(self.standins.join(state_file)).expect("the fault is lifted");
    }

    fn timer_line(&self, verb: &str, every: &str) -> String {
        format!(
            "every {every}, log {}",
            self.logs().join(format!("{verb}.log")).display()
        )
    }
}

fn found_status(run: &Run, step: &str) -> String {
    rows(run)
        .into_iter()
        .find(|(name, _, _)| name == step)
        .expect("a row")
        .1
}

fn scratch_folder(world: &World, name: &str) -> PathBuf {
    let folder = world.scratch.dir.join(name);
    fs::create_dir_all(&folder).expect("a folder");
    folder
}

const CLAUSE: &str = "; derive.enabled is false in the config and the unit";

#[test]
fn a_root_of_bilbo_0_20_stops_setup_before_anything_is_written() {
    let world = World::new("setup-root-0-20");
    let program = world.bin.clone();
    fs::create_dir_all(world.scratch.dir.join("store/notes")).expect("a 0.20 root");
    let mut before = Vec::new();
    snapshot(&world.scratch.dir, &mut before);
    let run = world.setup(&program);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        format!(
            "bilbo: {}/store/notes belongs to bilbo 0.20; set BILBO_HOME or paths.root to another folder\n",
            world.scratch.dir.display()
        )
    );
    for name in NAMES {
        assert!(world.programs.log(name).is_empty(), "{name}");
    }
    for verb in ["refresh", "derive"] {
        for file in world.unit_files(verb) {
            assert!(!file.exists(), "{}", file.display());
        }
    }
    assert!(!world.logs().exists());
    let mut after = Vec::new();
    snapshot(&world.scratch.dir, &mut after);
    assert_eq!(
        before, after,
        "every file is as it was, the config's bytes among them"
    );
}

#[test]
fn the_derive_clause_is_read_as_a_unit_will_read_it() {
    let derive_row = |run: &Run| rows(run).pop().expect("the last row").2;
    let world = World::new("setup-clause-file");
    let program = world.bin.clone();
    world.scratch.config(&closed(
        "derive.enabled = true\nderive.in = [\"x\"]\nllm.provider = \"anthropic\"\n",
    ));
    let run = world.setup_with(&program, &[("BILBO_DERIVE_ENABLED", "false")]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(derive_row(&run), world.timer_line("derive", "30m"));

    let world = World::new("setup-clause-variable");
    let program = world.bin.clone();
    let run = world.setup_with(&program, &[("BILBO_DERIVE_ENABLED", "true")]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        derive_row(&run),
        format!("{}{CLAUSE}", world.timer_line("derive", "30m"))
    );

    let world = World::new("setup-clause-order");
    let program = world.bin.clone();
    world
        .scratch
        .config(&closed("derive.enabled = false\nllm.provider = \"\"\n"));
    let run = world.setup(&program);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        derive_row(&run),
        format!("{}{CLAUSE}", world.timer_line("derive", "30m"))
    );
    for (name, config, said) in [
        (
            "setup-clause-provider",
            "derive.enabled = true\n",
            "; llm.provider is empty in the config and the unit",
        ),
        (
            "setup-clause-in",
            "derive.enabled = true\nllm.provider = \"anthropic\"\n",
            "; derive.in is empty in the config and the unit",
        ),
    ] {
        let world = World::new(name);
        let program = world.bin.clone();
        world.scratch.config(&closed(config));
        let run = world.setup(&program);
        assert_eq!(run.code, 0, "{name}: {}", run.stderr);
        assert_eq!(
            rows(&run).pop().expect("the last row"),
            (
                "derive-timer".to_owned(),
                "installed".to_owned(),
                format!("{}{said}", world.timer_line("derive", "30m"))
            ),
            "{name}"
        );
    }
}

fn expected_reads(world: &World) -> Vec<(&'static str, Vec<String>)> {
    let uid = rustix::process::getuid().as_raw();
    let labels = ["refresh", "derive"].map(|verb| format!("io.github.delucca.bilbo.{verb}"));
    let units = ["refresh", "derive"].map(|verb| format!("bilbo-{verb}.timer"));
    let _ = world;
    let lists = || {
        vec![
            "plugin marketplace list --json".to_owned(),
            "plugin list --json".to_owned(),
        ]
    };
    let mut launchctl: Vec<String> = labels
        .iter()
        .map(|label| format!("print gui/{uid}/{label}"))
        .collect();
    launchctl.sort();
    let mut systemctl = vec!["--user is-system-running".to_owned()];
    for unit in &units {
        systemctl.push(format!("--user is-active {unit}"));
        systemctl.push(format!("--user is-enabled {unit}"));
    }
    vec![
        ("claude", lists()),
        ("codex", {
            let mut codex = lists();
            codex.extend(
                [
                    "app-server",
                    "rpc initialize",
                    "rpc initialized",
                    "rpc hooks/list",
                ]
                .map(str::to_owned),
            );
            codex
        }),
        ("agy", vec!["plugin list --json".to_owned()]),
        ("launchctl", launchctl),
        ("systemctl", systemctl),
    ]
}

#[test]
fn a_first_run_installs_every_step_and_a_second_keeps_every_one() {
    let world = World::new("setup-first-second");
    let program = world.bin.clone();
    let other = world.scratch.dir.join("fixture-two");
    plugin_folder(&other).expect("a second plugin folder");
    world.scratch.config(&closed(&format!(
        "setup.plugin = \"{}\"\n",
        other.display()
    )));
    let first = world.setup(&program);
    assert_eq!(first.code, 0, "{}", first.stderr);
    assert_eq!(first.stderr, "");
    assert_eq!(
        rows(&first),
        world.expected(&world.fixture, ["installed"; 7], [""; 7])
    );
    let mtimes = |world: &World| -> Vec<std::time::SystemTime> {
        ["refresh", "derive"]
            .iter()
            .flat_map(|verb| world.unit_files(verb))
            .map(|file| {
                fs::metadata(file)
                    .expect("a unit")
                    .modified()
                    .expect("a time")
            })
            .collect()
    };
    let (held, moved) = (world.log_len(), mtimes(&world));
    let second = world.setup(&program);
    assert_eq!(second.code, 0, "{}", second.stderr);
    assert_eq!(
        rows(&second),
        world.expected(&world.fixture, ["kept"; 7], [""; 7])
    );
    let wanted = expected_reads(&world);
    for (name, held) in NAMES.iter().zip(&held) {
        let log = world.programs.log(name);
        let allowed = &wanted
            .iter()
            .find(|(known, _)| known == name)
            .expect("a tool")
            .1;
        for line in &log[*held..] {
            assert!(allowed.contains(line), "{name}: {line}");
        }
        assert!(
            log.iter()
                .all(|line| !line.contains(&other.display().to_string())),
            "{name}: the flag wins over setup.plugin"
        );
    }
    assert_eq!(mtimes(&world), moved, "no unit file was written");
}

fn list_of(world: &World, tool: &str, args: &[&str]) -> String {
    let run = world.run_with(&world.tools.join(tool), args, &[]);
    assert_eq!(run.code, 0, "{tool}: {}", run.stderr);
    run.stdout
}

#[test]
fn another_plugin_folder_updates_the_plugins_and_leaves_the_timers() {
    let world = World::new("setup-another-plugin-folder");
    let program = world.bin.clone();
    let two = world.plugin("two");
    let skill = two.join("plugins/bilbo/skills/recall/SKILL.md");
    let text = fs::read_to_string(&skill).expect("a skill");
    fs::write(&skill, format!("{text}One more line.\n")).expect("a changed skill");
    assert_eq!(world.setup(&program).code, 0);
    let one = world.fixture.clone();
    let run = world.setup_plugin(&program, &two);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        statuses(&run),
        [
            ("notes".to_owned(), "kept".to_owned()),
            ("claude".to_owned(), "updated".to_owned()),
            ("codex".to_owned(), "updated".to_owned()),
            ("codex-hooks".to_owned(), "kept".to_owned()),
            ("agy".to_owned(), "updated".to_owned()),
            ("refresh-timer".to_owned(), "kept".to_owned()),
            ("derive-timer".to_owned(), "kept".to_owned()),
        ]
    );
    let details: Vec<String> = rows(&run)
        .into_iter()
        .map(|(_, _, detail)| detail)
        .collect();
    assert_eq!(
        details[1],
        format!(
            "bilbo@bilbo from {}; its marketplace came from {}",
            two.display(),
            one.display()
        )
    );
    assert!(
        details[4].ends_with("; its copy differed"),
        "{}",
        details[4]
    );
    let plugin = two.join("plugins/bilbo").display().to_string();
    let decoded = |tool: &str, args: &[&str]| -> serde_json::Value {
        serde_json::from_str(&list_of(&world, tool, args)).expect("a list that is JSON")
    };
    let claude = decoded("claude", &["plugin", "list", "--json"]);
    let ours: Vec<&serde_json::Value> = claude
        .as_array()
        .expect("a list")
        .iter()
        .filter(|item| item["id"].as_str().is_some_and(|id| id.ends_with("@bilbo")))
        .collect();
    assert_eq!(ours.len(), 1, "{claude}");
    assert_eq!(ours[0]["id"], "bilbo@bilbo");
    assert_eq!(ours[0]["readFromFolder"], plugin.as_str(), "{claude}");
    let market = decoded("claude", &["plugin", "marketplace", "list", "--json"]);
    assert_eq!(market.as_array().expect("a list").len(), 1, "{market}");
    assert_eq!(market[0]["name"], "bilbo");
    assert_eq!(market[0]["path"], two.display().to_string().as_str());
    let codex = decoded("codex", &["plugin", "list", "--json"]);
    let ours: Vec<&serde_json::Value> = codex["installed"]
        .as_array()
        .expect("a list")
        .iter()
        .filter(|item| {
            item["pluginId"]
                .as_str()
                .is_some_and(|id| id.ends_with("@bilbo"))
        })
        .collect();
    assert_eq!(ours.len(), 1, "{codex}");
    assert_eq!(ours[0]["pluginId"], "bilbo@bilbo");
    assert_eq!(ours[0]["source"]["path"], plugin.as_str(), "{codex}");
    let codex_market = decoded("codex", &["plugin", "marketplace", "list", "--json"]);
    assert_eq!(
        codex_market["marketplaces"]
            .as_array()
            .expect("a list")
            .len(),
        1
    );
    assert_eq!(
        codex_market["marketplaces"][0]["root"],
        two.display().to_string().as_str()
    );
    let agy = decoded("agy", &["plugin", "list", "--json"]);
    let ours: Vec<&serde_json::Value> = agy
        .as_array()
        .expect("a list")
        .iter()
        .filter(|item| item["name"] == "bilbo")
        .collect();
    assert_eq!(ours.len(), 1, "{agy}");
    assert_eq!(ours[0]["path"], plugin.as_str(), "{agy}");
    assert_eq!(agy.as_array().expect("a list").len(), 1, "{agy}");
}

#[test]
fn a_run_from_another_package_moves_the_timers_and_keeps_the_copies() {
    let world = World::new("setup-another-package");
    let first = world.package("one");
    let second = world.package("two");
    assert_eq!(world.setup(&first).code, 0);
    let before = ["claude", "codex", "agy"].map(|tool| world.copy_of(tool));
    let run = world.setup(&second);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        statuses(&run),
        [
            ("notes".to_owned(), "kept".to_owned()),
            ("claude".to_owned(), "kept".to_owned()),
            ("codex".to_owned(), "kept".to_owned()),
            ("codex-hooks".to_owned(), "kept".to_owned()),
            ("agy".to_owned(), "kept".to_owned()),
            ("refresh-timer".to_owned(), "updated".to_owned()),
            ("derive-timer".to_owned(), "updated".to_owned()),
        ]
    );
    let details: Vec<String> = rows(&run)
        .into_iter()
        .map(|(_, _, detail)| detail)
        .collect();
    assert!(details[5].contains("; its unit differed"), "{}", details[5]);
    for verb in ["refresh", "derive"] {
        let text = world.unit_text(verb);
        assert!(text.contains(&second.display().to_string()), "{verb}");
        assert!(!text.contains(&first.display().to_string()), "{verb}");
    }
    let after = ["claude", "codex", "agy"].map(|tool| world.copy_of(tool));
    assert_eq!(before, after);
}

#[expect(
    clippy::disallowed_methods,
    reason = "Bazel names the plugin's anchor file through PLUGIN_ANCHOR"
)]
fn repo_root() -> PathBuf {
    match std::env::var("PLUGIN_ANCHOR") {
        Ok(anchor) => {
            let runfiles = runfiles::Runfiles::create().expect("runfiles");
            runfiles
                .rlocation(anchor)
                .expect("the anchor is in the runfiles")
                .parent()
                .and_then(Path::parent)
                .expect("the repo's root")
                .to_path_buf()
        }
        Err(_) => Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
    }
}

fn files_under(base: &Path, at: &Path, found: &mut Vec<(String, Vec<u8>)>) {
    let mut entries: Vec<_> = fs::read_dir(base.join(at))
        .expect("a folder")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            files_under(
                base,
                path.strip_prefix(base).expect("under the base"),
                found,
            );
        } else {
            let name = path.strip_prefix(base).expect("under the base");
            found.push((
                name.to_string_lossy().into_owned(),
                fs::read(&path).expect("a file"),
            ));
        }
    }
}

fn plugin_files(base: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    for folder in [".agents/plugins", ".claude-plugin", "plugins"] {
        files_under(base, Path::new(folder), &mut found);
    }
    found.sort();
    found
}

impl World {
    fn alone(&self) -> PathBuf {
        let folder = scratch_folder(self, "alone");
        let program = folder.join("bilbo");
        copy_binary(&program);
        program
    }

    fn copy_of(&self, tool: &str) -> PathBuf {
        let held: Vec<PathBuf> = fs::read_dir(self.copies().join(tool))
            .expect("a tool's folder")
            .map(|entry| entry.expect("an entry").path())
            .collect();
        assert_eq!(held.len(), 1, "{held:?}");
        held.into_iter().next().expect("a copy")
    }
}

#[test]
fn a_binary_alone_installs_the_plugin_it_carries_and_a_second_run_keeps_it() {
    let world = World::new("setup-carried");
    let program = world.alone();
    let run = world.run_with(&program, &["setup"], &[]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        statuses(&run),
        STEPS
            .iter()
            .map(|step| ((*step).to_owned(), "installed".to_owned()))
            .collect::<Vec<_>>()
    );
    let details: Vec<String> = rows(&run)
        .into_iter()
        .map(|(_, _, detail)| detail)
        .collect();
    let (claude, codex, agy) = (
        world.copy_of("claude"),
        world.copy_of("codex"),
        world.copy_of("agy"),
    );
    for (tool, folder) in [("claude", &claude), ("codex", &codex), ("agy", &agy)] {
        let id = folder.file_name().expect("an id").to_string_lossy();
        assert_eq!(id.len(), 16, "{tool}");
        assert!(id.bytes().all(|byte| byte.is_ascii_hexdigit()), "{tool}");
        assert_eq!(folder.parent(), Some(world.copies().join(tool).as_path()));
        assert_eq!(plugin_files(folder), plugin_files(&repo_root()), "{tool}");
    }
    assert_eq!(
        details[1],
        format!("{MARKETPLACE_ID} from {}", claude.display())
    );
    assert_eq!(
        details[2],
        format!("{MARKETPLACE_ID} from {}", codex.display())
    );
    assert_eq!(details[4], format!("bilbo from {}", agy.display()));
    let listed = list_of(
        &world,
        "claude",
        &["plugin", "marketplace", "list", "--json"],
    );
    assert!(listed.contains(&claude.display().to_string()), "{listed}");
    let listed = list_of(
        &world,
        "codex",
        &["plugin", "marketplace", "list", "--json"],
    );
    assert!(listed.contains(&codex.display().to_string()), "{listed}");
    let listed = list_of(&world, "agy", &["plugin", "list", "--json"]);
    assert!(listed.contains(&agy.display().to_string()), "{listed}");

    let inodes = |folders: [&Path; 3]| -> Vec<u64> {
        folders
            .iter()
            .map(|folder| fs::metadata(folder).expect("a copy").ino())
            .collect()
    };
    let before = inodes([&claude, &codex, &agy]);
    let again = world.run_with(&program, &["setup"], &[]);
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(
        statuses(&again),
        STEPS
            .iter()
            .map(|step| ((*step).to_owned(), "kept".to_owned()))
            .collect::<Vec<_>>()
    );
    assert_eq!(inodes([&claude, &codex, &agy]), before);
}

#[test]
fn setup_deletes_no_copy_after_a_kept_an_updated_or_a_failed_row() {
    let world = World::new("setup-older-copies");
    let program = world.alone();
    assert_eq!(world.run_with(&program, &["setup"], &[]).code, 0);
    let current = ["claude", "codex", "agy"].map(|tool| world.copy_of(tool));
    let older = ["claude", "codex", "agy"].map(|tool| {
        let older = world.copies().join(tool).join("0123456789abcdef");
        fs::create_dir_all(older.join("inside")).expect("an older copy");
        older
    });
    let held = || {
        for folder in current.iter().chain(&older) {
            assert!(folder.is_dir(), "{} is gone", folder.display());
        }
    };
    let kept = world.run_with(&program, &["setup"], &[]);
    assert_eq!(found_status(&kept, "claude"), "kept");
    held();
    world
        .programs
        .set("claude", "plugin", "off")
        .expect("turned off");
    world
        .programs
        .fail("claude", "install", Fail::Exit("boom"), false)
        .expect("marked");
    let failed = world.run_with(&program, &["setup"], &[]);
    assert_eq!(failed.code, 1);
    assert_eq!(found_status(&failed, "claude"), "failed");
    held();
    world.programs.unfail("claude", "install").expect("lifted");
    let updated = world.run_with(&program, &["setup"], &[]);
    assert_eq!(updated.code, 0, "{}", updated.stderr);
    assert_eq!(found_status(&updated, "claude"), "installed");
    held();
}

#[test]
fn a_chosen_plugin_folder_after_a_carried_install_touches_no_copy() {
    let world = World::new("setup-chosen-after-carried");
    let program = world.alone();
    assert_eq!(world.run_with(&program, &["setup"], &[]).code, 0);
    let copies = ["claude", "codex", "agy"].map(|tool| world.copy_of(tool));
    let run = world.setup_plugin(&program, &world.fixture);
    assert_eq!(run.code, 0, "{}", run.stderr);
    for tool in ["claude", "codex", "agy"] {
        assert_eq!(found_status(&run, tool), "updated", "{tool}");
    }
    assert!(copies.iter().all(|copy| copy.is_dir()));
}

#[test]
fn a_chosen_folder_that_is_a_copy_setup_wrote_is_read_and_stays() {
    let world = World::new("setup-chosen-is-a-copy");
    let program = world.alone();
    assert_eq!(world.run_with(&program, &["setup"], &[]).code, 0);
    let claude = world.copy_of("claude");
    let run = world.setup_plugin(&program, &claude);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(claude.join(".claude-plugin/marketplace.json").is_file());
    let listed = list_of(
        &world,
        "claude",
        &["plugin", "marketplace", "list", "--json"],
    );
    assert!(listed.contains(&claude.display().to_string()), "{listed}");
    let again = world.setup_plugin(&program, &claude);
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert!(claude.is_dir());
}

#[test]
fn a_chosen_plugin_folder_writes_no_copy() {
    let world = World::new("setup-chosen-no-copy");
    let run = world.setup(&world.bin.clone());
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!world.copies().exists());
}

#[test]
fn a_removal_takes_the_copies_of_removed_tools_and_keeps_a_tool_kept_off() {
    let world = World::new("setup-remove-copies");
    let program = world.alone();
    assert_eq!(world.run_with(&program, &["setup"], &[]).code, 0);
    let agy = world.copy_of("agy");
    let run = world.run_with(
        &program,
        &["setup", "--remove"],
        &[("BILBO_SETUP_AGY_ENABLED", "false")],
    );
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!world.copies().join("claude").exists());
    assert!(!world.copies().join("codex").exists());
    assert!(agy.is_dir(), "a tool kept off keeps its copy");
    let run = world.run_with(&program, &["setup", "--remove"], &[]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!world.copies().exists());
}

#[test]
fn a_removal_that_fails_a_tool_keeps_its_copy() {
    let world = World::new("setup-remove-failed");
    let program = world.alone();
    assert_eq!(world.run_with(&program, &["setup"], &[]).code, 0);
    let codex = world.copy_of("codex");
    world
        .programs
        .fail("codex", "remove", Fail::Exit("boom"), false)
        .expect("marked");
    let run = world.run_with(&program, &["setup", "--remove"], &[]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(found_status(&run, "codex"), "failed");
    assert!(codex.is_dir(), "the copy Codex still lists stays");
    assert!(!world.copies().join("claude").exists());
    assert!(!world.copies().join("agy").exists());
}

#[test]
fn a_removal_that_finds_nothing_to_remove_still_deletes_a_copy_left_behind() {
    let world = World::new("setup-remove-absent");
    let program = world.alone();
    assert_eq!(world.run_with(&program, &["setup"], &[]).code, 0);
    assert_eq!(
        world.run_with(&program, &["setup", "--remove"], &[]).code,
        0
    );
    assert!(!world.copies().exists());
    let left = world.copies().join("claude/0123456789abcdef");
    fs::create_dir_all(&left).expect("a copy left behind");
    for private in [world.copies(), world.copies().join("claude")] {
        fs::set_permissions(&private, fs::Permissions::from_mode(0o700)).expect("a mode");
    }
    let run = world.run_with(&program, &["setup", "--remove"], &[]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(found_status(&run, "claude"), "absent");
    assert!(!world.copies().exists());
}

#[test]
fn a_link_where_a_copy_goes_fails_the_row_and_the_removal_warns_and_touches_nothing_behind_it() {
    let world = World::new("setup-link-at-copy");
    let program = world.alone();
    assert_eq!(world.run_with(&program, &["setup"], &[]).code, 0);
    let outside = world.scratch.dir.join("outside");
    fs::create_dir_all(outside.join("keep")).expect("outside");
    fs::write(outside.join("keep/file"), "x").expect("a file");
    let link = world.copies().join("claude");
    fs::remove_dir_all(&link).expect("the copy goes");
    std::os::unix::fs::symlink(&outside, &link).expect("a link");

    let run = world.run_with(&program, &["setup"], &[]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    let claude = rows(&run)
        .into_iter()
        .find(|(step, _, _)| step == "claude")
        .expect("a row");
    assert_eq!(claude.1, "failed");
    assert!(
        claude
            .2
            .starts_with(&format!("cannot write {}", link.display())),
        "{}",
        claude.2
    );
    assert_eq!(fs::read_dir(&outside).expect("outside").count(), 1);

    let run = world.run_with(&program, &["setup", "--remove"], &[]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(found_status(&run, "claude"), "removed");
    assert!(
        run.stderr
            .contains(&format!("cannot delete {}", link.display())),
        "{}",
        run.stderr
    );
    assert!(outside.join("keep/file").is_file());
}

#[test]
fn a_chosen_plugin_folder_whose_codex_manifest_names_another_version_is_installed_then_kept() {
    let world = World::new("setup-chosen-version");
    let program = world.bin.clone();
    let other = world.plugin("other");
    let manifest = other.join("plugins/bilbo/.codex-plugin/plugin.json");
    fs::write(
        &manifest,
        "{\n  \"name\": \"bilbo\",\n  \"version\": \"9.9.9\"\n}\n",
    )
    .expect("a manifest");
    let first = world.setup_plugin(&program, &other);
    assert_eq!(first.code, 0, "{}", first.stderr);
    assert_eq!(found_status(&first, "codex"), "installed");
    let again = world.setup_plugin(&program, &other);
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(found_status(&again, "codex"), "kept");
    fs::write(&manifest, "{\n  \"name\": \"bilbo\"\n}\n").expect("a manifest");
    let none = world.setup_plugin(&program, &other);
    assert_eq!(none.code, 1);
    let codex = rows(&none)
        .into_iter()
        .find(|(step, _, _)| step == "codex")
        .expect("a row");
    assert_eq!(codex.1, "failed");
    assert!(codex.2.ends_with("names no version"), "{}", codex.2);
}

#[test]
fn a_tool_that_is_absent_is_skipped() {
    let world = World::new("setup-absent-tool");
    let program = world.bin.clone();
    assert_eq!(world.setup(&program).code, 0);
    fs::remove_file(world.tools.join("codex")).expect("codex is taken off the machine");
    let run = world.setup(&program);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let mut wanted = world.expected(&world.fixture, ["kept"; 7], [""; 7]);
    wanted[2] = (
        "codex".to_owned(),
        "skipped".to_owned(),
        "codex is not on PATH".to_owned(),
    );
    wanted[3] = (
        "codex-hooks".to_owned(),
        "skipped".to_owned(),
        "the codex step was skipped".to_owned(),
    );
    assert_eq!(rows(&run), wanted);
}

#[test]
fn a_tool_kept_out_is_skipped_from_the_variable_and_from_the_file() {
    for (name, from_variable) in [("setup-off-variable", true), ("setup-off-file", false)] {
        let world = World::new(name);
        let program = world.bin.clone();
        let run = if from_variable {
            world.setup_with(&program, &[("BILBO_SETUP_CODEX_ENABLED", "false")])
        } else {
            world
                .scratch
                .config(&closed("setup.codex.enabled = false\n"));
            world.setup(&program)
        };
        assert_eq!(run.code, 0, "{name}: {}", run.stderr);
        let mut wanted = world.expected(&world.fixture, ["installed"; 7], [""; 7]);
        wanted[2] = (
            "codex".to_owned(),
            "skipped".to_owned(),
            "setup.codex.enabled is false".to_owned(),
        );
        wanted[3] = (
            "codex-hooks".to_owned(),
            "skipped".to_owned(),
            "the codex step was skipped".to_owned(),
        );
        assert_eq!(rows(&run), wanted, "{name}");
        assert!(world.programs.log("codex").is_empty(), "{name}");
    }
}

#[test]
fn a_failing_command_fails_its_step_and_the_rest_go_on() {
    let world = World::new("setup-failing-command");
    let program = world.bin.clone();
    world
        .programs
        .fail("claude", "install", Fail::Exit("boom"), false)
        .expect("marked");
    let run = world.setup(&program);
    assert_eq!(run.code, 1);
    let mut wanted = world.expected(&world.fixture, ["installed"; 7], [""; 7]);
    wanted[1] = (
        "claude".to_owned(),
        "failed".to_owned(),
        "claude plugin install bilbo@bilbo --json: boom".to_owned(),
    );
    assert_eq!(rows(&run), wanted);
    assert_eq!(
        run.stderr,
        "bilbo: 1 step failed: claude; bilbo setup tries it again\n"
    );
    world.programs.unfail("claude", "install").expect("lifted");
    let again = world.setup(&program);
    assert_eq!(again.code, 0, "{}", again.stderr);
    let mut wanted = world.expected(&world.fixture, ["kept"; 7], [""; 7]);
    wanted[1].1 = "installed".to_owned();
    assert_eq!(rows(&again), wanted);
}

#[test]
fn output_setup_cannot_read_fails_the_step_and_changes_nothing() {
    let world = World::new("setup-unreadable-output");
    let program = world.bin.clone();
    world
        .programs
        .print("claude", "market-list", "{}")
        .expect("a list that is no array");
    let run = world.setup(&program);
    assert_eq!(run.code, 1);
    let found = rows(&run);
    assert_eq!(found[1].1, "failed");
    assert_eq!(
        found[1].2,
        "cannot read claude plugin marketplace list --json: its output is not the JSON bilbo reads"
    );
    assert_eq!(
        world.programs.log("claude"),
        ["plugin marketplace list --json"]
    );
}

#[test]
fn another_plugin_of_the_marketplace_stops_the_step() {
    let world = World::new("setup-another-plugin");
    let program = world.bin.clone();
    world
        .programs
        .set("claude", "market", "/elsewhere")
        .expect("a marketplace");
    world
        .programs
        .set("claude", "plugin", "on")
        .expect("a plugin");
    world
        .programs
        .set("claude", "from", "/elsewhere/plugins/bilbo")
        .expect("a folder");
    world
        .programs
        .set("claude", "also", "other@bilbo")
        .expect("another plugin");
    let run = world.setup(&program);
    assert_eq!(run.code, 1);
    let found = rows(&run);
    assert_eq!(found[1].1, "failed");
    assert_eq!(
        found[1].2,
        "claude has other@bilbo (user scope) installed from the marketplace bilbo; bilbo setup changes no marketplace another installation uses"
    );
    assert_eq!(
        world.programs.log("claude"),
        ["plugin marketplace list --json", "plugin list --json"]
    );
    let lists = world.run_with(
        &world.tools.join("claude"),
        &["plugin", "list", "--json"],
        &[],
    );
    assert!(lists.stdout.contains("other@bilbo"), "{}", lists.stdout);
    assert!(lists.stdout.contains("bilbo@bilbo"), "{}", lists.stdout);
}

#[test]
fn an_app_server_that_does_not_answer_fails_the_hooks_step_alone() {
    let world = World::new("setup-silent-app-server");
    let program = world.bin.clone();
    world.programs.flag("codex", "silent").expect("silent");
    let run = world.setup_with(&program, &[("BILBO_SETUP_WAIT", "1s")]);
    assert_eq!(run.code, 1);
    let found = rows(&run);
    assert_eq!(found[3].0, "codex-hooks");
    assert_eq!(found[3].1, "failed");
    assert!(found[3].2.contains("did not answer"), "{}", found[3].2);
    assert!(found[3].2.contains("within 1s"), "{}", found[3].2);
    for at in [0, 1, 2, 4, 5, 6] {
        assert_eq!(found[at].1, "installed", "{:?}", found[at]);
    }
    assert_eq!(
        run.stderr,
        "bilbo: 1 step failed: codex-hooks; bilbo setup tries it again\n"
    );
}

#[test]
fn trust_is_written_only_for_bilbos_hooks() {
    let world = World::new("setup-trust-only-bilbos");
    let program = world.bin.clone();
    world
        .programs
        .items(
            "codex",
            "items.hooks",
            &[r#"{"key":"other@market:hooks/hooks.json:x:0:0","pluginId":"other@market"}"#],
        )
        .expect("a hook of another plugin");
    world
        .programs
        .seed_trust("other@market:hooks/hooks.json:x:0:0", "sha256:x")
        .expect("a trust entry of another plugin");
    let run = world.setup(&program);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let trust = world.programs.trust();
    assert_eq!(
        trust[0],
        (
            "other@market:hooks/hooks.json:x:0:0".to_owned(),
            "sha256:x".to_owned()
        )
    );
    assert_eq!(trust.len(), 3);
    for (key, _) in &trust[1..] {
        assert!(key.starts_with("bilbo@bilbo:"), "{key}");
    }
}

#[test]
fn a_plugin_turned_off_and_a_unit_changed_are_put_back() {
    let world = World::new("setup-put-back");
    let program = world.bin.clone();
    assert_eq!(world.setup(&program).code, 0);
    world
        .programs
        .set("claude", "plugin", "off")
        .expect("turned off");
    fs::write(&world.unit_files("refresh")[0], "changed\n").expect("a changed unit");
    let run = world.setup(&program);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let found = rows(&run);
    assert_eq!(found[1].1, "updated");
    assert!(
        found[1].2.ends_with("; it was turned off"),
        "{}",
        found[1].2
    );
    assert_eq!(found[5].1, "updated");
    assert_eq!(
        found[5].2,
        format!("{}; its unit differed", world.timer_line("refresh", "10m"))
    );
    assert_eq!(found[6].1, "kept");
}

#[test]
fn the_units_hold_the_program_the_log_the_folder_variables_and_the_path() {
    let world = World::new("setup-unit-texts");
    let program = world.bin.clone();
    let dir = world.scratch.dir.display().to_string();
    let home = world.home().display().to_string();
    let xdg_config = world.scratch.dir.join("xdg-config");
    let units = if cfg!(target_os = "macos") {
        world.units()
    } else {
        xdg_config.join("systemd/user")
    };
    world.programs.units(&units).expect("the units' folder");
    let tools = world.tools.display().to_string();
    let xdg = xdg_config.display().to_string();
    let data = format!("{dir}/data");
    let extra = [
        ("XDG_CONFIG_HOME", xdg.as_str()),
        ("XDG_DATA_HOME", data.as_str()),
        ("BILBO_SETUP_TIMER_PATH", "/opt/extra:/usr/bin"),
    ];
    let run = world.setup_with(&program, &extra);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let variables = [
        ("HOME", home.clone()),
        ("BILBO_CONFIG", format!("{dir}/config/config.toml")),
        ("XDG_CONFIG_HOME", xdg.clone()),
        ("BILBO_HOME", format!("{dir}/store")),
        ("XDG_DATA_HOME", data.clone()),
        ("XDG_STATE_HOME", format!("{dir}/state")),
        ("XDG_CACHE_HOME", format!("{dir}/cache")),
        ("PATH", format!("{tools}:/opt/extra:/usr/bin")),
    ];
    let bin = program.display().to_string();
    for (verb, every, description) in [
        (
            "refresh",
            10,
            "Keep what every bilbo follow gained or changed",
        ),
        ("derive", 30, "Write notes about the entries bilbo keeps"),
    ] {
        let log = world
            .logs()
            .join(format!("{verb}.log"))
            .display()
            .to_string();
        if cfg!(target_os = "macos") {
            let mut text = String::from(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>EnvironmentVariables</key>\n\t<dict>\n",
            );
            for (name, value) in &variables {
                text.push_str(&format!(
                    "\t\t<key>{name}</key>\n\t\t<string>{value}</string>\n"
                ));
            }
            text.push_str(&format!(
                "\t</dict>\n\t<key>Label</key>\n\t<string>io.github.delucca.bilbo.{verb}</string>\n\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{bin}</string>\n\t\t<string>{verb}</string>\n\t</array>\n\t<key>RunAtLoad</key>\n\t<false/>\n\t<key>StandardErrorPath</key>\n\t<string>{log}</string>\n\t<key>StandardOutPath</key>\n\t<string>{log}</string>\n\t<key>StartInterval</key>\n\t<integer>{}</integer>\n</dict>\n</plist>\n",
                every * 60
            ));
            let found = fs::read_to_string(&world.unit_files(verb)[0]).expect("the plist");
            assert_eq!(found, text, "{verb}");
        } else {
            let mut service =
                format!("[Unit]\nDescription={description}\n\n[Service]\nType=oneshot\n");
            for (name, value) in &variables {
                service.push_str(&format!("Environment=\"{name}={value}\"\n"));
            }
            service.push_str(&format!(
                "ExecStart=\"{bin}\" {verb}\nStandardOutput=append:{log}\nStandardError=append:{log}\n"
            ));
            let timer = format!(
                "[Unit]\nDescription=Run bilbo {verb} every {every} min\n\n[Timer]\nOnActiveSec={every}min\nOnUnitActiveSec={every}min\n\n[Install]\nWantedBy=timers.target\n"
            );
            assert_eq!(
                fs::read_to_string(units.join(format!("bilbo-{verb}.service"))).expect("a service"),
                service,
                "{verb}"
            );
            assert_eq!(
                fs::read_to_string(units.join(format!("bilbo-{verb}.timer"))).expect("a timer"),
                timer,
                "{verb}"
            );
        }
    }
    let in_front = scratch_folder(&world, "in-front");
    let front = format!("{}:{tools}", in_front.display());
    let mut again = extra.to_vec();
    again.push(("PATH", front.as_str()));
    let kept = world.setup_with(&program, &again);
    assert_eq!(kept.code, 0, "{}", kept.stderr);
    let mut wanted = world.expected(&world.fixture, ["kept"; 7], [""; 7]);
    wanted[0].2 = format!("{data}/bilbo/notes is followed as markdown");
    assert_eq!(rows(&kept), wanted);
}

#[test]
fn a_scheduler_that_refuses_a_unit_fails_that_timer_alone() {
    let world = World::new("setup-refused-load");
    let program = world.bin.clone();
    let fault = world.fail_load("refresh");
    let first = world.setup(&program);
    assert_eq!(first.code, 1);
    let found = rows(&first);
    assert_eq!(found[5].1, "failed", "{:?}", found[5]);
    assert_eq!(found[6].1, "installed", "{:?}", found[6]);
    assert!(!world.loaded("refresh"));
    assert!(world.loaded("derive"));
    world.lift(&fault);
    let second = world.setup(&program);
    assert_eq!(second.code, 0, "{}", second.stderr);
    let found = rows(&second);
    assert_eq!(found[5].1, "updated");
    assert_eq!(
        found[5].2,
        format!("{}; it was not loaded", world.timer_line("refresh", "10m"))
    );
    assert_eq!(found[6].1, "kept");
}

#[test]
fn a_run_from_another_package_whose_unload_fails_switches_at_the_next_run() {
    let world = World::new("setup-unload-fails");
    let first = world.package("one");
    let second = world.package("two");
    assert_eq!(world.setup(&first).code, 0);
    let bytes = |world: &World| -> Vec<Vec<u8>> {
        world
            .unit_files("refresh")
            .iter()
            .map(|file| fs::read(file).expect("a unit file"))
            .collect()
    };
    let before = bytes(&world);
    let fault = world.fail_unload("refresh");
    let run = world.setup(&second);
    assert_eq!(run.code, 1);
    assert_eq!(found_status(&run, "refresh-timer"), "failed");
    assert_eq!(bytes(&world), before, "the files are the first's still");
    let one = first.display().to_string();
    let two = second.display().to_string();
    let text = world.unit_text("refresh");
    assert!(text.contains(&one) && !text.contains(&two), "{text}");
    world.lift(&fault);
    let held = world.log_len();
    let third = world.setup(&second);
    assert_eq!(third.code, 0, "{}", third.stderr);
    assert_eq!(found_status(&third, "refresh-timer"), "updated");
    let text = world.unit_text("refresh");
    assert!(text.contains(&two) && !text.contains(&one), "{text}");
    let changed: Vec<String> = world
        .since(&held)
        .into_iter()
        .filter(|line| {
            [
                "bootout",
                "bootstrap",
                "--user stop",
                "--user disable",
                "--user enable",
                "--user restart",
            ]
            .iter()
            .any(|word| line.contains(word))
        })
        .collect();
    let unloads = changed
        .iter()
        .filter(|line| line.contains("bootout") || line.contains("--user disable"))
        .count();
    let loads = changed
        .iter()
        .filter(|line| line.contains("bootstrap") || line.contains("--user restart"))
        .count();
    assert!(unloads >= 1 && loads >= 1, "{changed:?}");
    for line in &changed {
        assert!(
            line.contains("io.github.delucca.bilbo.refresh")
                || line.contains("bilbo-refresh.timer"),
            "{line}"
        );
    }
}

fn audit_names(world: &World, shares: &[String], replaced: bool) {
    let uid = rustix::process::getuid().as_raw();
    let labels = ["refresh", "derive"].map(|verb| format!("io.github.delucca.bilbo.{verb}"));
    let lists = ["plugin marketplace list --json", "plugin list --json"];
    for name in ["claude", "codex", "agy"] {
        let mut allowed: Vec<String> = lists.iter().map(|line| (*line).to_owned()).collect();
        match name {
            "claude" => {
                allowed.extend(
                    [
                        "plugin marketplace remove bilbo --json",
                        "plugin install bilbo@bilbo --json",
                        "plugin uninstall bilbo@bilbo --json",
                    ]
                    .map(str::to_owned),
                );
            }
            "codex" => {
                allowed.extend(
                    [
                        "plugin marketplace remove bilbo --json",
                        "plugin add bilbo@bilbo --json",
                        "plugin remove bilbo@bilbo --json",
                        "app-server",
                        "rpc initialize",
                        "rpc initialized",
                        "rpc hooks/list",
                        "rpc config/batchWrite",
                    ]
                    .map(str::to_owned),
                );
            }
            _ => {
                allowed = vec![
                    "plugin list --json".to_owned(),
                    "plugin uninstall bilbo".to_owned(),
                ];
            }
        }
        for share in shares {
            if name == "agy" {
                allowed.push(format!("plugin install {share}/plugins/bilbo"));
            } else {
                allowed.push(format!("plugin marketplace add {share} --json"));
            }
        }
        let log = world.programs.log(name);
        for line in &log {
            assert!(allowed.contains(line), "{name}: {line}");
        }
        if name == "agy" && replaced {
            assert!(
                log.contains(&"plugin uninstall bilbo".to_owned()),
                "AGY's replacement ran"
            );
        }
    }
    let mut launchctl = Vec::new();
    for label in &labels {
        launchctl.push(format!("print gui/{uid}/{label}"));
        launchctl.push(format!("bootout --wait gui/{uid}/{label}"));
        launchctl.push(format!(
            "bootstrap gui/{uid} {}/{label}.plist",
            world.units().display()
        ));
    }
    for line in world.programs.log("launchctl") {
        assert!(launchctl.contains(&line), "{line}");
    }
    let mut systemctl = vec![
        "--user is-system-running".to_owned(),
        "--user daemon-reload".to_owned(),
    ];
    for unit in ["bilbo-refresh.timer", "bilbo-derive.timer"] {
        for verb in [
            "is-active",
            "is-enabled",
            "stop",
            "disable",
            "enable",
            "restart",
        ] {
            systemctl.push(format!("--user {verb} {unit}"));
        }
    }
    for line in world.programs.log("systemctl") {
        assert!(systemctl.contains(&line), "{line}");
    }
}

#[test]
fn setup_names_nothing_that_is_not_bilbos() {
    let plain = World::new("setup-names-plain");
    let program = plain.bin.clone();
    assert_eq!(plain.setup(&program).code, 0);
    assert_eq!(plain.setup(&program).code, 0);
    audit_names(&plain, &[plain.fixture.display().to_string()], false);

    let pair = World::new("setup-names-pair");
    let program = pair.bin.clone();
    let second = pair.plugin("two");
    let skill = second.join("plugins/bilbo/skills/recall/SKILL.md");
    let text = fs::read_to_string(&skill).expect("a skill");
    fs::write(&skill, format!("{text}One more line.\n")).expect("a changed skill");
    let moved = pair.package("two-bin");
    assert_eq!(pair.setup(&program).code, 0);
    assert_eq!(pair.setup_plugin(&moved, &second).code, 0);
    audit_names(
        &pair,
        &[
            pair.fixture.display().to_string(),
            second.display().to_string(),
        ],
        true,
    );
}

#[test]
fn a_tool_in_a_folder_whose_name_is_no_utf8_is_found_and_its_timer_says_why_not() {
    let world = World::new("setup-no-utf8-path");
    let raw = world
        .scratch
        .dir
        .join(std::ffi::OsStr::from_bytes(b"tools-\xff"));
    if fs::create_dir(&raw).is_err() {
        return;
    }
    let lossy = world.scratch.dir.join("tools-\u{fffd}");
    fs::create_dir(&lossy).expect("a folder named as the text reads");
    fs::write(lossy.join("claude"), "#!/bin/sh\nexit 1\n").expect("a decoy");
    fs::set_permissions(
        lossy.join("claude"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .expect("a mode");
    let standins =
        Programs::write(&raw, &world.scratch.dir.join("standins-two")).expect("stand-ins");
    standins
        .set("codex", "version", env!("CARGO_PKG_VERSION"))
        .expect("a version");
    standins.units(&world.units()).expect("the units' folder");
    let mut env: Vec<(OsString, OsString)> = world
        .scratch
        .env()
        .into_iter()
        .map(|(name, value)| (OsString::from(name), OsString::from(value)))
        .collect();
    env.push((
        OsString::from("PATH"),
        OsString::from_vec(raw.as_os_str().as_bytes().to_vec()),
    ));
    let fixture = world.fixture.display().to_string();
    let run = run_raw(&world.bin, &["setup", "--plugin", &fixture], env);
    assert_eq!(run.code, 1, "{}", run.stderr);
    let found = rows(&run);
    assert_eq!(found[1].0, "claude");
    assert_eq!(found[1].1, "installed", "{:?}", found[1]);
    let why = "a folder of PATH is not UTF-8, which a unit cannot carry".to_owned();
    assert_eq!(
        found[5..],
        [
            ("refresh-timer".to_owned(), "failed".to_owned(), why.clone()),
            ("derive-timer".to_owned(), "failed".to_owned(), why),
        ]
    );
}

const REMOVAL: [&str; 7] = [
    "claude",
    "codex-hooks",
    "codex",
    "agy",
    "refresh-timer",
    "derive-timer",
    "api-key",
];

impl World {
    fn remove(&self, extra: &[(&str, &str)]) -> Run {
        self.run_with(&self.bin, &["setup", "--remove"], extra)
    }

    fn timer_name(verb: &str) -> String {
        if cfg!(target_os = "macos") {
            format!("io.github.delucca.bilbo.{verb}")
        } else {
            format!("bilbo-{verb}.timer")
        }
    }

    fn removed() -> Vec<Row> {
        let row =
            |step: &str, status: &str, detail: String| (step.to_owned(), status.to_owned(), detail);
        vec![
            row(
                "claude",
                "removed",
                format!("{MARKETPLACE_ID} and the marketplace bilbo"),
            ),
            row(
                "codex-hooks",
                "removed",
                "2 trust entries of bilbo@bilbo".to_owned(),
            ),
            row(
                "codex",
                "removed",
                format!("{MARKETPLACE_ID} and the marketplace bilbo"),
            ),
            row("agy", "removed", "bilbo".to_owned()),
            row("refresh-timer", "removed", World::timer_name("refresh")),
            row("derive-timer", "removed", World::timer_name("derive")),
            row("api-key", "absent", "no key under bilbo".to_owned()),
        ]
    }

    fn absent() -> Vec<Row> {
        let row = |step: &str, detail: String| (step.to_owned(), "absent".to_owned(), detail);
        vec![
            row("claude", "no plugin bilbo@bilbo".to_owned()),
            row(
                "codex-hooks",
                "Codex keeps no trust of bilbo@bilbo".to_owned(),
            ),
            row("codex", "no plugin bilbo@bilbo".to_owned()),
            row("agy", "no plugin bilbo".to_owned()),
            row(
                "refresh-timer",
                format!("no timer {}", World::timer_name("refresh")),
            ),
            row(
                "derive-timer",
                format!("no timer {}", World::timer_name("derive")),
            ),
            row("api-key", "no key under bilbo".to_owned()),
        ]
    }

    fn nothing_listed(&self) {
        for tool in ["claude", "codex"] {
            for args in [
                &["plugin", "list", "--json"][..],
                &["plugin", "marketplace", "list", "--json"],
            ] {
                let listed = list_of(self, tool, args);
                assert!(!listed.contains("bilbo"), "{tool} {args:?}: {listed}");
            }
        }
        let listed = list_of(self, "agy", &["plugin", "list", "--json"]);
        assert!(!listed.contains("bilbo"), "agy: {listed}");
    }

    fn nothing_loaded(&self) {
        for verb in ["refresh", "derive"] {
            assert!(!self.loaded(verb), "{verb} is loaded");
            for file in self.unit_files(verb) {
                assert!(!file.exists(), "{}", file.display());
            }
        }
        if cfg!(target_os = "macos") {
            assert!(self.programs.loaded_labels().is_empty());
        }
    }
}

#[test]
fn a_removal_leaves_no_plugin_and_no_timer_and_keeps_the_rest() {
    let world = World::new("setup-remove-all");
    world
        .programs
        .seed_trust("other@market:hooks/hooks.json:x:0:0", "sha256:x")
        .expect("another plugin's trust");
    let first = world.setup(&world.bin.clone());
    assert_eq!(first.code, 0, "{}", first.stderr);
    fs::create_dir_all(world.logs()).expect("the logs' folder");
    for verb in ["refresh", "derive"] {
        fs::write(
            world.logs().join(format!("{verb}.log")),
            format!("a line of {verb}\n"),
        )
        .expect("a log line");
    }
    let notes = world.home().join(".local/share/bilbo/notes");
    fs::write(notes.join("a.md"), "a note\n").expect("a note");
    let (mut before_notes, mut before_logs) = (Vec::new(), Vec::new());
    snapshot(&notes, &mut before_notes);
    snapshot(&world.logs(), &mut before_logs);
    let config = fs::read(world.scratch.dir.join("config/config.toml")).expect("config");
    let store = world.scratch.dir.join("store");
    let mut before_store = Vec::new();
    if store.exists() {
        snapshot(&store, &mut before_store);
    }

    let run = world.remove(&[]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(rows(&run), World::removed());
    assert_eq!(
        statuses(&run)
            .iter()
            .map(|(step, _)| step.as_str())
            .collect::<Vec<_>>(),
        REMOVAL
    );
    world.nothing_listed();
    world.nothing_loaded();
    assert_eq!(
        world.programs.trust(),
        [(
            "other@market:hooks/hooks.json:x:0:0".to_owned(),
            "sha256:x".to_owned()
        )]
    );
    let (mut after_notes, mut after_logs, mut after_store) = (Vec::new(), Vec::new(), Vec::new());
    snapshot(&notes, &mut after_notes);
    snapshot(&world.logs(), &mut after_logs);
    if store.exists() {
        snapshot(&store, &mut after_store);
    }
    assert_eq!(before_notes, after_notes, "the notes folder");
    assert_eq!(before_logs, after_logs, "the two logs");
    assert_eq!(before_store, after_store, "the store");
    assert_eq!(
        config,
        fs::read(world.scratch.dir.join("config/config.toml")).expect("config"),
        "the config file, its follow among it"
    );
}

fn keeper() -> &'static str {
    if cfg!(target_os = "macos") {
        "security"
    } else {
        "secret-tool"
    }
}

#[test]
fn a_removal_leaves_no_plugin_no_timer_and_no_key() {
    let world = World::new("setup-remove-key");
    assert_eq!(world.setup(&world.bin.clone()).code, 0);
    world
        .programs
        .seed_item(keeper(), "bilbo", "anthropic", b"PLUM")
        .expect("seeded");
    assert_eq!(
        world.programs.item(keeper(), "bilbo", "anthropic"),
        Some(b"PLUM".to_vec()),
        "the item is there first"
    );
    let config = fs::read(world.scratch.dir.join("config/config.toml")).expect("config");
    let run = world.remove(&[]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let found = rows(&run);
    assert_eq!(found.len(), 7);
    assert_eq!(
        found[6],
        (
            "api-key".to_owned(),
            "removed".to_owned(),
            "anthropic".to_owned()
        )
    );
    assert_eq!(world.programs.item(keeper(), "bilbo", "anthropic"), None);
    assert_eq!(
        config,
        fs::read(world.scratch.dir.join("config/config.toml")).expect("config")
    );
    assert!(!run.stdout.contains("PLUM") && !run.stderr.contains("PLUM"));
    let again = world.remove(&[]);
    assert_eq!(rows(&again)[6].1, "absent");
    assert_eq!(rows(&again)[6].2, "no key under bilbo");
}

#[test]
fn a_removal_follows_no_command() {
    let world = World::new("setup-remove-no-command");
    assert_eq!(world.setup(&world.bin.clone()).code, 0);
    world
        .programs
        .seed_item(keeper(), "elsewhere", "anthropic", b"PLUM")
        .expect("seeded");
    let program = world.programs.path(keeper());
    let command = if cfg!(target_os = "macos") {
        format!(
            "[\"{}\", \"find-generic-password\", \"-s\", \"elsewhere\", \"-a\", \"anthropic\", \"-w\"]",
            program.display()
        )
    } else {
        format!(
            "[\"{}\", \"lookup\", \"service\", \"elsewhere\", \"account\", \"anthropic\"]",
            program.display()
        )
    };
    let path = world.scratch.dir.join("config/config.toml");
    let held_text = fs::read_to_string(&path).expect("config");
    let text = format!(
        "setup.key.service = \"custom\"\nllm.anthropic.api.key_command = {command}\n{held_text}"
    );
    world
        .programs
        .seed_item(keeper(), "bilbo", "anthropic", b"PLUM")
        .expect("seeded");
    fs::write(&path, &text).expect("config");
    let held = world.programs.log(keeper()).len();
    let run = world.remove(&[]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        rows(&run)[6],
        (
            "api-key".to_owned(),
            "absent".to_owned(),
            "no key under custom".to_owned()
        )
    );
    assert_eq!(
        world.programs.item(keeper(), "elsewhere", "anthropic"),
        Some(b"PLUM".to_vec())
    );
    assert_eq!(fs::read_to_string(&path).expect("config"), text);
    let log = world.programs.log(keeper());
    let asked = &log[held..];
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked.iter().any(|line| line.contains("anthropic")));
    assert!(asked.iter().any(|line| line.contains("openai")));
    assert_eq!(
        world.programs.item(keeper(), "bilbo", "anthropic"),
        Some(b"PLUM".to_vec())
    );
    let lookup = |account: &str| {
        if cfg!(target_os = "macos") {
            format!("find-generic-password -s custom -a {account} -w")
        } else {
            format!("lookup service custom account {account}")
        }
    };
    let mut wanted = vec![lookup("anthropic"), lookup("openai")];
    wanted.sort();
    let mut got: Vec<String> = asked.to_vec();
    got.sort();
    assert_eq!(got, wanted, "{asked:?}");
}

#[test]
fn a_second_removal_changes_nothing() {
    let world = World::new("setup-remove-twice");
    assert_eq!(world.setup(&world.bin.clone()).code, 0);
    assert_eq!(world.remove(&[]).code, 0);
    let held = world.log_len();
    let run = world.remove(&[]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(rows(&run), World::absent());
    let changing = [
        "install",
        "uninstall",
        "add ",
        "remove",
        "bootout",
        "bootstrap",
        "stop",
        "disable",
        "enable",
        "restart",
        "daemon-reload",
        "batchWrite",
    ];
    let log = world.since(&held);
    assert!(!log.is_empty());
    for line in &log {
        assert!(
            changing.iter().all(|word| !line.contains(word)),
            "a second removal ran {line}"
        );
    }

    let world = World::new("setup-remove-twice-codex-off");
    let off = [("BILBO_SETUP_CODEX_ENABLED", "false")];
    assert_eq!(world.setup_with(&world.bin.clone(), &off).code, 0);
    for (pass, status) in [("first", "removed"), ("second", "absent")] {
        let run = world.remove(&off);
        assert_eq!(run.code, 0, "{pass}: {}", run.stderr);
        let found = rows(&run);
        let (hooks, codex) = (&found[1], &found[2]);
        assert_eq!(
            (hooks.1.as_str(), hooks.2.as_str()),
            ("skipped", "the codex step was skipped"),
            "{pass}"
        );
        assert_eq!(
            (codex.1.as_str(), codex.2.as_str()),
            ("skipped", "setup.codex.enabled is false"),
            "{pass}"
        );
        for index in [0, 3, 4, 5] {
            assert_eq!(found[index].1, status, "{pass} {}", found[index].0);
        }
    }
    assert!(world.programs.log("codex").is_empty());
}

#[test]
fn a_removal_takes_out_a_plugin_from_another_folder_and_one_turned_off() {
    let world = World::new("setup-remove-elsewhere");
    let other = world.plugin("other");
    let run = world.setup_plugin(&world.bin, &other);
    assert_eq!(run.code, 0, "{}", run.stderr);
    fs::remove_dir_all(&other).expect("the plugin's folder is gone");
    world
        .programs
        .set("claude", "plugin", "off")
        .expect("turned off");
    let run = world.run_with(&world.bin, &["setup", "--remove"], &[]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(rows(&run), World::removed());
    world.nothing_listed();
}

#[test]
fn a_setup_after_a_removal_installs_again_and_finds_the_notes_followed() {
    let world = World::new("setup-remove-then-setup");
    let program = world.bin.clone();
    assert_eq!(world.setup(&program).code, 0);
    assert_eq!(world.remove(&[]).code, 0);
    let run = world.setup(&program);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        rows(&run),
        world.expected(
            &world.fixture,
            [
                "kept",
                "installed",
                "installed",
                "installed",
                "installed",
                "installed",
                "installed"
            ],
            [""; 7]
        )
    );
}

#[test]
fn a_tool_named_by_its_flag_or_its_key_is_installed_and_removed_with_no_tool_on_path() {
    let world = World::new("setup-named-tools");
    let scheduler = world.scratch.dir.join("scheduler-only");
    fs::create_dir_all(&scheduler).expect("a folder");
    for name in ["launchctl", "systemctl"] {
        std::os::unix::fs::symlink(world.tools.join(name), scheduler.join(name))
            .expect("a link to the scheduler's stand-in");
    }
    let path = scheduler.display().to_string();
    let tools = world.tools.display().to_string();
    let fixture = world.fixture.display().to_string();
    let (claude, codex, agy) = (
        format!("{tools}/claude"),
        format!("{tools}/codex"),
        format!("{tools}/agy"),
    );
    let flags = [
        format!("--claude={claude}"),
        format!("--codex={codex}"),
        format!("--agy={agy}"),
    ];
    let with = |args: &[&str]| world.run_with(&world.bin, args, &[("PATH", path.as_str())]);

    let mut setup = vec!["setup"];
    setup.extend(flags.iter().map(String::as_str));
    setup.extend(["--plugin", fixture.as_str()]);
    let run = with(&setup);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        rows(&run),
        world.expected(&world.fixture, ["installed"; 7], [""; 7])
    );
    for name in ["claude", "codex", "agy"] {
        assert!(!world.programs.log(name).is_empty(), "{name} was asked");
    }
    for verb in ["refresh", "derive"] {
        assert_eq!(
            unit_path(&world.unit_text(verb)).split(':').next(),
            Some(tools.as_str()),
            "the {verb} unit's PATH opens with the tools' folder"
        );
    }
    let mut remove = vec!["setup", "--remove"];
    remove.extend(flags.iter().map(String::as_str));
    let run = with(&remove);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(rows(&run), World::removed());

    let world = World::new("setup-named-tools-by-key");
    let scheduler = world.scratch.dir.join("scheduler-only");
    fs::create_dir_all(&scheduler).expect("a folder");
    for name in ["launchctl", "systemctl"] {
        std::os::unix::fs::symlink(world.tools.join(name), scheduler.join(name))
            .expect("a link to the scheduler's stand-in");
    }
    let path = scheduler.display().to_string();
    let tools = world.tools.display().to_string();
    let fixture = world.fixture.display().to_string();
    world.scratch.config(&closed(&format!(
        "setup.claude.program = \"{tools}/claude\"\nsetup.codex.program = \"{tools}/codex\"\nsetup.agy.program = \"{tools}/agy\"\n"
    )));
    let with = |args: &[&str]| world.run_with(&world.bin, args, &[("PATH", path.as_str())]);
    let run = with(&["setup", "--plugin", fixture.as_str()]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        rows(&run),
        world.expected(&world.fixture, ["installed"; 7], [""; 7])
    );
    let run = with(&["setup", "--remove"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(rows(&run), World::removed());
}

fn unit_path(text: &str) -> String {
    if cfg!(target_os = "macos") {
        let after = text
            .split("<key>PATH</key>")
            .nth(1)
            .expect("a PATH in the plist");
        let value = after.split("<string>").nth(1).expect("a string");
        value.split("</string>").next().expect("its end").to_owned()
    } else {
        let line = text
            .lines()
            .find_map(|line| line.strip_prefix("Environment=\"PATH="))
            .expect("a PATH in the service");
        line.strip_suffix('"').expect("a closing quote").to_owned()
    }
}

impl World {
    fn talk(&self, words: &[&str], extra: &[(&str, &str)], steps: Vec<Step<'_>>) -> Talk {
        self.talk_in(words, extra, steps, Options::default())
    }

    fn config_file(&self) -> PathBuf {
        self.scratch.dir.join("config/config.toml")
    }

    fn furnish(&self) {
        fs::write(self.config_file(), "").expect("an empty config");
        let home = self.home();
        for dir in ["vault", "Notes", "Field Notes", "Field Trips", "work"] {
            fs::create_dir_all(home.join(dir)).expect("a folder");
        }
        fs::write(home.join("Notes/todo.md"), "- a task\n").expect("a file");
        let settings = if cfg!(target_os = "macos") {
            home.join("Library/Application Support/obsidian")
        } else {
            home.join(".config/obsidian")
        };
        fs::create_dir_all(&settings).expect("obsidian's folder");
        fs::write(
            settings.join("obsidian.json"),
            format!(
                "{{\"vaults\":{{\"f2c1\":{{\"path\":\"{}\"}}}}}}",
                home.join("vault").display()
            ),
        )
        .expect("obsidian's settings");
    }

    fn talk_in(
        &self,
        words: &[&str],
        extra: &[(&str, &str)],
        steps: Vec<Step<'_>>,
        options: Options,
    ) -> Talk {
        self.talk_under(None, words, extra, steps, options)
    }

    fn talk_under(
        &self,
        umask: Option<&str>,
        words: &[&str],
        extra: &[(&str, &str)],
        steps: Vec<Step<'_>>,
        options: Options,
    ) -> Talk {
        let mut command = match umask {
            None => Command::new(&self.bin),
            Some(mask) => {
                let mut wrapped = Command::new("/bin/sh");
                wrapped
                    .args(["-c", "umask \"$1\"; shift; exec \"$@\"", "sh", mask])
                    .arg(&self.bin);
                wrapped
            }
        };
        command.env_clear();
        for (name, value) in self.scratch.env() {
            command.env(name, value);
        }
        command.env("PATH", &self.tools).envs(tty::ENV);
        for (name, value) in extra {
            command.env(name, value);
        }
        command.args(words);
        tty::converse_in(command, steps, Duration::from_secs(60), options)
    }

    fn flag(&self) -> String {
        self.fixture.display().to_string()
    }
}

#[test]
fn a_run_with_nobody_starts_no_store_program() {
    let world = World::new("setup-nobody-no-store");
    assert_eq!(world.setup(&world.bin.clone()).code, 0);
    for name in KEEPERS {
        assert_eq!(world.programs.log(name), Vec::<String>::new(), "{name}");
    }
}

#[test]
fn an_agent_at_a_terminal_is_asked_nothing() {
    let world = World::new("setup-pty-agent");
    let fixture = world.flag();
    let talk = world.talk(
        &["setup", "--plugin", &fixture],
        &[("AI_AGENT", "1")],
        vec![],
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    assert_eq!(talk.terminal, "");
    let rows = rows_of(&talk.piped);
    assert_eq!(rows.len(), 7);
    assert!(
        rows.iter().all(|(_, status, _)| status == "installed"),
        "{rows:?}"
    );
}

const WINDOW: Window = Window {
    rows: 60,
    cols: 100,
};

const DOWN: &[u8] = b"\x1b[B";
const UP: &[u8] = b"\x1b[A";
const ENTER: &[u8] = b"\r";
const TAB: &[u8] = b"\t";
const ESC: &[u8] = b"\x1b";

const TOOLS: &str = "Which tools should bilbo work with?";
const NOTES: &str = "Search your own notes too?";
const FOLDERS: &str = "Which folders should bilbo search?";
const MODEL: &str = "Should a model write notes about your sessions?";
const ACCOUNT: &str = "Which account should bilbo use for the model?";
const APPLY: &str = "Apply these changes?";

fn keys(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn at(texts: &'static [&'static str]) -> Look<'static> {
    Look::from(texts)
}

fn keyed<'a, L: Copy + Into<Look<'a>>>(plan: &'a [(L, Vec<u8>)]) -> Vec<Step<'a>> {
    let mut steps = Vec::new();
    for (screen, bytes) in plan {
        steps.push(Step::Look((*screen).into()));
        steps.push(Step::Bytes(bytes));
    }
    steps
}

fn shown(talk: &Talk) -> Vec<String> {
    let mut rows = talk.screen().rows;
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

fn fit(line: &str) -> String {
    if line.chars().count() > 80 {
        let mut cut: String = line.chars().take(79).collect();
        cut.push('…');
        cut
    } else {
        line.to_owned()
    }
}

const PERSON: Options = Options {
    window: Some(WINDOW),
    all_on_the_pty: false,
    stderr_to_a_pipe: false,
    mode: None,
};

const WALK_SCREEN: [&str; 48] = [
    "┌  bilbo setup",
    "│",
    "◇  Which tools should bilbo work with?",
    "│  Claude Code, Antigravity",
    "│",
    "●  Your agents can search Markdown notes you already keep, such as an Obsidian",
    "│  vault. bilbo reads the folders you choose and never writes there.",
    "│",
    "◇  Search your own notes too?",
    "│  Yes",
    "│",
    "◇  Which folders should bilbo search?",
    "│  ~/vault, ~/Field Notes",
    "│",
    "●  An AI model can read your finished sessions and write notes about them for",
    "│  later sessions. If you say yes, bilbo sends the text of all your finished",
    "│  Claude Code and Antigravity sessions to Anthropic or OpenAI, with the account",
    "│  you pick next.",
    "│",
    "◇  Should a model write notes about your sessions?",
    "│  Yes",
    "│",
    "◇  Which account should bilbo use for the model?",
    "│  Your Claude Code login (uses your Claude plan)",
    "│",
    "●  bilbo will use claude-sonnet-5-5.",
    "│",
    "◇  Setup will ────────────────────────────────────────────────────────────────╮",
    "│                                                                             │",
    "│  Add bilbo to Claude Code and Antigravity                                   │",
    "│  Keep a copy of your Claude Code and Antigravity sessions on this machine   │",
    "│  Search your notes in ~/vault and ~/Field Notes, and never change them      │",
    "│  Save the notes your agents write in ~/.local/share/bilbo/notes             │",
    "│  Send text from your finished Claude Code and Antigravity sessions to       │",
    "│    Anthropic for AI notes                                                   │",
    "│  Use claude-sonnet-5-5 with your Claude Code login                          │",
    "│  Check every 10 minutes for new sessions and changes in your notes folders  │",
    "│  Check every 30 minutes for finished Claude Code and Antigravity sessions   │",
    "│    that still need notes                                                    │",
    "│                                                                             │",
    "├─────────────────────────────────────────────────────────────────────────────╯",
    "│",
    "◇  Apply these changes?",
    "│  Yes",
    "│",
    "◆  Saved SAVED",
    "│",
    "└  Done. Start a new session in Claude Code and Antigravity to use bilbo.",
];

fn walk_plan() -> Vec<(Look<'static>, Vec<u8>)> {
    vec![
        (at(&[TOOLS]), keys(&[DOWN, b" ", ENTER])),
        (at(&[NOTES]), keys(&[b"y"])),
        (at(&[FOLDERS]), keys(&[DOWN, b" ", DOWN, b"~/Fi"])),
        (
            Look {
                shows: &["+ ~/Field Notes/", "Field Trips"],
                picked: Some("    Field Notes/"),
                cursor: Some(("+ ~/Fi", 9)),
                ..Look::default()
            },
            keys(&[TAB]),
        ),
        (
            Look {
                shows: &["+ ~/Field Notes/"],
                cursor: Some(("+ ~/Field Notes/", 19)),
                ..Look::default()
            },
            keys(&[ENTER, ENTER]),
        ),
        (at(&[MODEL]), keys(&[b"y"])),
        (at(&[ACCOUNT]), keys(&[ENTER])),
        (at(&[APPLY]), keys(&[ENTER])),
    ]
}

#[test]
fn a_person_walks_the_screens_and_setup_does_as_answered() {
    let world = World::new("setup-pty-walk");
    world.furnish();
    let fixture = world.flag();
    let plan = walk_plan();
    let talk = world.talk_in(&["setup", "--plugin", &fixture], &[], keyed(&plan), PERSON);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let saved = fit(&format!(
        "◆  Saved your settings in {}",
        world.config_file().display()
    ));
    let mut want: Vec<String> = WALK_SCREEN.iter().map(|row| (*row).to_owned()).collect();
    let at = want
        .iter()
        .position(|row| row == "◆  Saved SAVED")
        .expect("a place");
    want[at] = saved;
    assert_eq!(shown(&talk), want);
    assert!(talk.screen().scrolled.is_empty());
    let home = world.home().display().to_string();
    let share = world.fixture.display().to_string();
    let shared = format!("{MARKETPLACE_ID} from {share}");
    assert_eq!(
        rows_of(&talk.piped),
        [
            (
                "notes",
                "installed",
                format!("made {home}/.local/share/bilbo/notes")
            ),
            ("claude", "installed", shared),
            (
                "codex",
                "skipped",
                "setup.codex.enabled is false".to_owned()
            ),
            (
                "codex-hooks",
                "skipped",
                "the codex step was skipped".to_owned()
            ),
            ("agy", "installed", format!("bilbo from {share}")),
            (
                "refresh-timer",
                "installed",
                world.timer_line("refresh", "10m")
            ),
            (
                "derive-timer",
                "installed",
                world.timer_line("derive", "30m")
            ),
        ]
        .map(|(step, status, detail)| (step.to_owned(), status.to_owned(), detail))
    );
    let tools = world.tools.display();
    assert_eq!(
        fs::read_to_string(world.config_file()).expect("the config"),
        format!(
            "[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = false\n\n[setup.agy]\nenabled = true\n\n[setup]\nnotes = \"{home}/.local/share/bilbo/notes\"\n\n[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"tool\"\n\n[llm.anthropic.tool]\nprogram = \"{tools}/claude\"\n\n[[follow]]\npath = \"{home}/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"{home}/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n[[follow]]\npath = \"{home}/vault\"\nkind = \"markdown\"\n\n[[follow]]\npath = \"{home}/Field Notes\"\nkind = \"markdown\"\n\n[[follow]]\npath = \"{home}/.local/share/bilbo/notes\"\nkind = \"markdown\"\n"
        )
    );
    assert_eq!(world.programs.log("codex"), Vec::<String>::new());
    assert_eq!(
        world.programs.log("agy"),
        [
            "plugin list --json".to_owned(),
            format!("plugin install {share}/plugins/bilbo"),
            "plugin list --json".to_owned()
        ]
    );
}

#[test]
fn a_person_who_names_no_plugin_folder_gets_the_carried_copies() {
    let world = World::new("setup-pty-carried");
    world.furnish();
    let plan = walk_plan();
    let talk = world.talk_in(&["setup"], &[], keyed(&plan), PERSON);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let (claude, agy) = (world.copy_of("claude"), world.copy_of("agy"));
    let found = rows_of(&talk.piped);
    let detail = |step: &str| {
        found
            .iter()
            .find(|(name, _, _)| name == step)
            .expect("a row")
            .clone()
    };
    assert_eq!(
        detail("claude"),
        (
            "claude".to_owned(),
            "installed".to_owned(),
            format!("{MARKETPLACE_ID} from {}", claude.display())
        )
    );
    assert_eq!(
        detail("agy"),
        (
            "agy".to_owned(),
            "installed".to_owned(),
            format!("bilbo from {}", agy.display())
        )
    );
    assert_eq!(detail("codex").1, "skipped");
    assert!(!world.copies().join("codex").exists());
    assert_eq!(plugin_files(&claude), plugin_files(&repo_root()));
}

const KEY: &str = "sk-test-PLUM-7391";
const ASK_KEY: &str = "What is your Anthropic API key?";
const TALL: Window = Window {
    rows: 90,
    cols: 100,
};

fn key_plan(key: &str) -> Vec<(&'static [&'static str], Vec<u8>)> {
    vec![
        (&[TOOLS][..], keys(&[ENTER])),
        (&[NOTES][..], keys(&[b"n"])),
        (&[MODEL][..], keys(&[b"y"])),
        (&[ACCOUNT][..], keys(&[DOWN, ENTER])),
        (&[ASK_KEY][..], keys(&[key.as_bytes(), ENTER])),
        (&[APPLY][..], keys(&[ENTER])),
    ]
}

fn on_the_pty(window: Window) -> Options {
    Options {
        window: Some(window),
        all_on_the_pty: true,
        stderr_to_a_pipe: false,
        mode: None,
    }
}

fn keeper_log(world: &World) -> Vec<String> {
    world.programs.log(keeper())
}

fn nothing_happened(world: &World, talk: &Talk, held: &str) {
    assert_eq!(
        fs::read_to_string(world.config_file()).expect("config"),
        held
    );
    assert!(!world.scratch.dir.join("config/config.toml.lock").exists());
    assert!(!world.home().join(".local/share/bilbo/notes").exists());
    for name in NAMES.into_iter().chain(KEEPERS) {
        assert_eq!(world.programs.log(name), Vec::<String>::new(), "{name}");
    }
    assert_eq!(talk.piped, "");
}

fn report_of(rows: &[String]) -> Vec<String> {
    let at = rows
        .iter()
        .position(|row| row.starts_with("└  "))
        .expect("the end line");
    rows[at + 1..].to_vec()
}

#[test]
fn the_report_follows_the_frame_when_standard_output_is_the_terminal() {
    let world = World::new("setup-pty-report");
    world.furnish();
    let fixture = world.flag();
    let plan = walk_plan();
    let talk = world.talk_in(
        &["setup", "--plugin", &fixture],
        &[],
        keyed(&plan),
        on_the_pty(TALL),
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    assert_eq!(talk.piped, "");
    let rows = shown(&talk);
    assert!(talk.screen().scrolled.is_empty());
    assert_eq!(
        report_of(&rows),
        [
            "",
            "◆  Agents' notes       Created ~/.local/share/bilbo/notes",
            "◆  Claude Code         Added bilbo",
            "○  Codex               Left out, as you chose",
            "○  Codex permissions   Left out with Codex",
            "◆  Antigravity         Added bilbo",
            "◆  Sessions and notes  Scheduled a check every 10 minutes",
            "◆  AI notes            Runs every 30 minutes",
            "",
            "◆  Setup done: 5 set up, 2 left out",
            "   To change an answer later, run bilbo setup --ask",
        ]
    );
}

#[test]
fn a_cancel_at_a_question_leaves_the_machine_as_it_was() {
    let world = World::new("setup-pty-cancel-notes");
    world.furnish();
    let fixture = world.flag();
    let plan = [(&[TOOLS][..], keys(&[ENTER])), (&[NOTES][..], keys(&[ESC]))];
    let talk = world.talk_in(&["setup", "--plugin", &fixture], &[], keyed(&plan), PERSON);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(1), None),
        "{}",
        talk.terminal
    );
    let rows = shown(&talk);
    assert_eq!(
        rows.last().map(String::as_str),
        Some("└  Cancelled. Nothing changed.")
    );
    nothing_happened(&world, &talk, "");
}

#[test]
fn an_api_key_is_kept_through_standard_input_and_its_command_prints_it() {
    let world = World::new("setup-pty-key");
    world.furnish();
    let fixture = world.flag();
    let plan = key_plan(KEY);
    let talk = world.talk_in(
        &["setup", "--plugin", &fixture],
        &[],
        keyed(&plan),
        on_the_pty(TALL),
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    assert!(!String::from_utf8_lossy(&talk.raw).contains("PLUM"));
    let log = keeper_log(&world);
    if cfg!(target_os = "macos") {
        assert_eq!(
            log,
            ["-i", "find-generic-password -s bilbo -a anthropic -w"]
        );
    } else {
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(log[0].starts_with("store --label="), "{log:?}");
        assert_eq!(log[1], "lookup service bilbo account anthropic");
    }
    assert!(!log.concat().contains("PLUM"));
    let config = fs::read_to_string(world.config_file()).expect("the config");
    assert!(!config.contains("PLUM"));
    let tools = world.tools.display();
    let want: Vec<String> = if cfg!(target_os = "macos") {
        [
            "security",
            "find-generic-password",
            "-s",
            "bilbo",
            "-a",
            "anthropic",
            "-w",
        ]
        .iter()
        .enumerate()
        .map(|(at, text)| {
            if at == 0 {
                format!("{tools}/security")
            } else {
                (*text).to_owned()
            }
        })
        .collect()
    } else {
        [
            "secret-tool",
            "lookup",
            "service",
            "bilbo",
            "account",
            "anthropic",
        ]
        .iter()
        .enumerate()
        .map(|(at, text)| {
            if at == 0 {
                format!("{tools}/secret-tool")
            } else {
                (*text).to_owned()
            }
        })
        .collect()
    };
    let command = key_command(&config);
    assert_eq!(command, want);
    let printed = Command::new(&command[0])
        .args(&command[1..])
        .env_clear()
        .env("PATH", &world.tools)
        .output()
        .expect("the key command runs");
    assert!(printed.status.success());
    assert_eq!(printed.stderr, b"");
    let key = if cfg!(target_os = "macos") {
        format!("{KEY}\n")
    } else {
        KEY.to_owned()
    };
    assert_eq!(String::from_utf8_lossy(&printed.stdout), key);
    let rows = shown(&talk);
    assert!(
        rows.iter()
            .any(|row| row.starts_with("◆  API key") && row.contains("Saved in")),
        "{rows:#?}"
    );
}

fn key_command(config: &str) -> Vec<String> {
    let line = config
        .lines()
        .find_map(|line| line.strip_prefix("key_command = "))
        .expect("a key command");
    let mut items = Vec::new();
    let mut chars = line.trim_start_matches('[').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => items.push(chars.by_ref().take_while(|c| *c != '\'').collect()),
            '"' => {
                let mut item = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => item.push(chars.next().expect("an escape")),
                        other => item.push(other),
                    }
                }
                items.push(item);
            }
            _ => {}
        }
    }
    items
}

#[test]
fn a_key_left_empty_keeps_ai_notes_off() {
    let world = World::new("setup-pty-later");
    world.furnish();
    let fixture = world.flag();
    let plan = key_plan("");
    let talk = world.talk_in(&["setup", "--plugin", &fixture], &[], keyed(&plan), PERSON);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let config = fs::read_to_string(world.config_file()).expect("the config");
    assert!(config.contains("[derive]\nenabled = false\n"), "{config}");
    let rows = rows_of(&talk.piped);
    assert!(
        rows[6]
            .2
            .ends_with("; derive.enabled is false in the config and the unit"),
        "{rows:?}"
    );
    let again = World::new("setup-pty-later-report");
    again.furnish();
    let fixture = again.flag();
    let talk = again.talk_in(
        &["setup", "--plugin", &fixture],
        &[],
        keyed(&plan),
        on_the_pty(TALL),
    );
    let rows = shown(&talk);
    assert_eq!(
        report_of(&rows),
        [
            "",
            "◆  Agents' notes       Created ~/.local/share/bilbo/notes",
            "◆  Claude Code         Added bilbo",
            "◆  Codex               Added bilbo",
            "◆  Codex permissions   Can now run the plugin's two commands automatically",
            "◆  Antigravity         Added bilbo",
            "◆  Sessions and notes  Scheduled a check every 10 minutes",
            "○  API key             Not added yet",
            "◆  AI notes            Set up. Nothing is sent until you add your API key.",
            "",
            "◆  Setup done: 7 set up, 1 left out",
            "   To change an answer later, run bilbo setup --ask",
        ]
    );
}

fn stopped_after(world: &World, plan: &[(&[&str], Vec<u8>)], last: Vec<Step<'_>>) -> Talk {
    let fixture = world.flag();
    let mut steps = keyed(plan);
    steps.extend(last);
    world.talk_in(&["setup", "--plugin", &fixture], &[], steps, PERSON)
}

#[test]
fn every_way_of_stopping_leaves_the_machine_as_it_was() {
    let world = World::new("setup-pty-stops");
    world.furnish();
    let key_screen = [
        (&[TOOLS][..], keys(&[ENTER])),
        (&[NOTES][..], keys(&[b"n"])),
        (&[MODEL][..], keys(&[b"y"])),
        (&[ACCOUNT][..], keys(&[DOWN, ENTER])),
        (&[ASK_KEY][..], keys(&[b"sk"])),
    ];
    let talk = stopped_after(&world, &key_screen, vec![Step::Bytes(ESC)]);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(1), None),
        "{}",
        talk.terminal
    );
    nothing_happened(&world, &talk, "");
    let list = [
        (&[TOOLS][..], keys(&[ENTER])),
        (&[NOTES][..], keys(&[b"y"])),
        (&[FOLDERS][..], keys(&[&[3]])),
    ];
    let talk = stopped_after(&world, &list, vec![]);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(1), None),
        "{}",
        talk.terminal
    );
    nothing_happened(&world, &talk, "");
    let box_no = [
        (&[TOOLS][..], keys(&[ENTER])),
        (&[NOTES][..], keys(&[b"n"])),
        (&[MODEL][..], keys(&[b"n"])),
        (&[APPLY][..], keys(&[b"n"])),
    ];
    let talk = stopped_after(&world, &box_no, vec![]);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(1), None),
        "{}",
        talk.terminal
    );
    nothing_happened(&world, &talk, "");
    let first = [(&[TOOLS][..], keys(&[]))];
    let talk = stopped_after(&world, &first, vec![Step::HangUp]);
    assert_eq!((talk.code, talk.signal), (Some(1), None), "{talk:?}");
    nothing_happened(&world, &talk, "");
    let talk = stopped_after(&world, &first, vec![Step::Interrupt]);
    assert_eq!(
        (talk.code, talk.signal),
        (None, Some(2)),
        "{}",
        talk.terminal
    );
    nothing_happened(&world, &talk, "");
}

fn odd(modes: &mut Termios) {
    modes.local_modes.remove(LocalModes::ECHO);
    modes
        .input_modes
        .insert(InputModes::ISTRIP | InputModes::IGNCR | InputModes::IXON);
}

#[test]
fn the_terminal_is_as_it_was_at_every_end() {
    let done = World::new("setup-pty-attrs-done");
    done.furnish();
    let fixture = done.flag();
    let plan = walk_plan();
    let talk = done.talk_in(&["setup", "--plugin", &fixture], &[], keyed(&plan), PERSON);
    assert_eq!(talk.code, Some(0));
    assert_eq!(talk.before, talk.after);

    let cancelled = World::new("setup-pty-attrs-cancel");
    cancelled.furnish();
    let early = [(&[TOOLS][..], keys(&[ESC]))];
    let talk = stopped_after(&cancelled, &early, vec![]);
    assert_eq!(talk.code, Some(1));
    assert_eq!(talk.before, talk.after);

    let failing = World::new("setup-pty-attrs-failed");
    failing.furnish();
    failing
        .programs
        .fail("claude", "install", Fail::Exit("boom"), false)
        .expect("marked");
    let quick = [
        (&[TOOLS][..], keys(&[ENTER])),
        (&[NOTES][..], keys(&[b"n"])),
        (&[MODEL][..], keys(&[b"n"])),
        (&[APPLY][..], keys(&[ENTER])),
    ];
    let talk = stopped_after(&failing, &quick, vec![]);
    assert_eq!(talk.code, Some(1), "{}", talk.terminal);
    assert_eq!(talk.before, talk.after);

    let refused = World::new("setup-pty-attrs-refused");
    refused.furnish();
    fs::write(
        refused.config_file(),
        "follow = [{ path = \"/x\", kind = \"markdown\" }]\n",
    )
    .expect("an inline follow");
    let declared = [
        (&[TOOLS][..], keys(&[ENTER])),
        (&[MODEL][..], keys(&[b"n"])),
        (&[APPLY][..], keys(&[ENTER])),
    ];
    let talk = stopped_after(&refused, &declared, vec![]);
    assert_eq!(talk.code, Some(2), "{}", talk.terminal);
    assert_eq!(talk.before, talk.after);

    let strange = World::new("setup-pty-attrs-odd");
    strange.furnish();
    fs::create_dir_all(strange.home().join("café")).expect("a folder");
    let fixture = strange.flag();
    let cafe = [
        (&[TOOLS][..], keys(&[ENTER])),
        (&[NOTES][..], keys(&[b"y"])),
        (
            &[FOLDERS][..],
            keys(&[DOWN, DOWN, DOWN, "~/café".as_bytes()]),
        ),
        (&["+ ~/café"][..], keys(&[ENTER, ENTER])),
        (&[MODEL][..], keys(&[b"n"])),
        (&[APPLY][..], keys(&[ENTER])),
    ];
    let talk = strange.talk_in(
        &["setup", "--plugin", &fixture],
        &[],
        keyed(&cafe),
        Options {
            window: Some(WINDOW),
            all_on_the_pty: false,
            stderr_to_a_pipe: false,
            mode: Some(odd),
        },
    );
    assert_eq!(talk.code, Some(0), "{}", talk.terminal);
    assert_eq!(talk.before, talk.after);
    let config = fs::read_to_string(strange.config_file()).expect("config");
    assert!(
        config.contains(&format!("path = \"{}/café\"", strange.home().display())),
        "{config}"
    );
}

#[test]
fn a_config_made_while_setup_asks_is_left_to_its_writer() {
    let world = World::new("setup-pty-changed");
    world.furnish();
    let fixture = world.flag();
    let plan = key_plan(KEY);
    let file = world.config_file();
    let write = move || fs::write(&file, "# its writer's\n").expect("a write");
    let mut steps = keyed(&plan[..5]);
    steps.push(Step::Do(&write));
    steps.extend(keyed(&plan[5..]));
    let talk = world.talk_in(&["setup", "--plugin", &fixture], &[], steps, PERSON);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(2), None),
        "{}",
        talk.terminal
    );
    assert_eq!(
        fs::read_to_string(world.config_file()).expect("config"),
        "# its writer's\n"
    );
    assert_eq!(keeper_log(&world), Vec::<String>::new());
    assert!(!String::from_utf8_lossy(&talk.raw).contains("PLUM"));
}

#[test]
fn a_terminal_that_cannot_draw_is_asked_nothing() {
    let world = World::new("setup-pty-dumb");
    world.furnish();
    let fixture = world.flag();
    let talk = world.talk_in(
        &["setup", "--plugin", &fixture],
        &[("TERM", "dumb")],
        vec![],
        on_the_pty(TALL),
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    assert_eq!(talk.piped, "");
    assert!(!talk.raw.contains(&0x1b), "{:?}", talk.raw);
    let want: String = world
        .expected(&world.fixture, ["installed"; 7], [""; 7])
        .iter()
        .map(|(step, status, detail)| format!("{step}\t{status}\t{detail}\n"))
        .collect();
    assert_eq!(talk.terminal, want);
}

#[test]
fn a_failed_step_is_said_at_the_end_and_in_the_tally() {
    let world = World::new("setup-pty-failed");
    world.furnish();
    world
        .programs
        .fail("claude", "install", Fail::Exit("boom"), false)
        .expect("marked");
    let fixture = world.flag();
    let plan = [
        (&[TOOLS][..], keys(&[ENTER])),
        (&[NOTES][..], keys(&[b"n"])),
        (&[MODEL][..], keys(&[b"n"])),
        (&[APPLY][..], keys(&[ENTER])),
    ];
    let talk = world.talk_in(
        &["setup", "--plugin", &fixture],
        &[],
        keyed(&plan),
        on_the_pty(TALL),
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(1), None),
        "{}",
        talk.terminal
    );
    let rows = shown(&talk);
    assert!(
        rows.iter().any(|row| row == "└  Setup couldn't finish."),
        "{rows:#?}"
    );
    assert!(
        rows.iter()
            .any(|row| row.starts_with("■  Claude Code") && row.contains("Failed: ")),
        "{rows:#?}"
    );
    assert!(
        rows.iter().any(|row| row == "■  1 of 7 steps failed"),
        "{rows:#?}"
    );
}

#[test]
fn a_removal_at_a_persons_terminal_prints_rows() {
    let world = World::new("setup-pty-removal");
    assert_eq!(world.setup(&world.bin.clone()).code, 0);
    world
        .programs
        .fail("claude", "uninstall", Fail::Exit("boom"), false)
        .expect("marked");
    let talk = world.talk_in(&["setup", "--remove"], &[], vec![], on_the_pty(TALL));
    assert_eq!(talk.code, Some(1), "{}", talk.terminal);
    assert_eq!(talk.piped, "");
    let mut rows = World::removed();
    rows[0] = (
        "claude".to_owned(),
        "failed".to_owned(),
        "claude plugin uninstall bilbo@bilbo --json: boom".to_owned(),
    );
    let mut want: String = rows
        .iter()
        .map(|(step, status, detail)| format!("{step}\t{status}\t{detail}\n"))
        .collect();
    want.push_str("■  1 step failed: claude; bilbo setup --remove tries it again\n");
    assert_eq!(talk.terminal, want);
}

fn walked_first(name: &str) -> World {
    let world = World::new(name);
    world.furnish();
    let fixture = world.flag();
    let plan = walk_plan();
    let talk = world.talk_in(&["setup", "--plugin", &fixture], &[], keyed(&plan), PERSON);
    assert_eq!(talk.code, Some(0), "{}", talk.terminal);
    world
}

#[test]
fn a_walk_with_the_three_tools_keeps_antigravitys_sessions_too() {
    let world = World::new("setup-pty-three-tools");
    world.furnish();
    let fixture = world.flag();
    let plan = [
        (&[TOOLS][..], keys(&[ENTER])),
        (&[NOTES][..], keys(&[b"n"])),
        (&[MODEL][..], keys(&[b"n"])),
        (&[APPLY][..], keys(&[ENTER])),
    ];
    let talk = world.talk_in(&["setup", "--plugin", &fixture], &[], keyed(&plan), PERSON);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let rows = shown(&talk);
    for wanted in [
        "│  Keep a copy of your Claude Code, Codex and Antigravity sessions on this  │",
        "│    machine                                                                │",
    ] {
        assert!(rows.iter().any(|row| row == wanted), "{rows:#?}");
    }
    assert!(rows.iter().all(|row| !row.contains("Leave Antigravity")));
    let home = world.home().display().to_string();
    let config = fs::read_to_string(world.config_file()).expect("the config");
    let followed: Vec<&str> = config
        .lines()
        .filter_map(|line| line.strip_prefix("path = "))
        .collect();
    assert_eq!(
        followed[..3],
        [
            format!("\"{home}/.claude/projects\""),
            format!("\"{home}/.codex/sessions\""),
            format!("\"{home}/.gemini/antigravity-cli/brain\""),
        ]
    );
    assert_eq!(config.matches("kind = \"session\"").count(), 3, "{config}");
}

#[test]
fn a_second_run_shows_the_box_and_keeps_every_step() {
    let world = walked_first("setup-pty-second");
    let held = fs::read_to_string(world.config_file()).expect("config");
    let fixture = world.flag();
    let plan = [(&[APPLY][..], keys(&[ENTER]))];
    let talk = world.talk_in(&["setup", "--plugin", &fixture], &[], keyed(&plan), PERSON);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let unchanged = fit(&format!(
        "◆  No setting changed in {}",
        world.config_file().display()
    ));
    let from = |start: &str| {
        WALK_SCREEN
            .iter()
            .position(|row| row.starts_with(start))
            .expect("a row of the walk")
    };
    let mut want: Vec<String> = vec!["┌  bilbo setup".to_owned(), "│".to_owned()];
    want.extend(
        WALK_SCREEN[from("◇  Setup will")..from("◆  Saved")]
            .iter()
            .map(|row| (*row).to_owned()),
    );
    want.push(unchanged);
    want.extend(
        WALK_SCREEN[from("◆  Saved") + 1..]
            .iter()
            .map(|row| (*row).to_owned()),
    );
    assert_eq!(shown(&talk), want);
    let share = world.fixture.display().to_string();
    let home = world.home().display().to_string();
    assert_eq!(
        rows_of(&talk.piped),
        [
            (
                "notes",
                "kept",
                format!("{home}/.local/share/bilbo/notes is followed as markdown")
            ),
            ("claude", "kept", format!("{MARKETPLACE_ID} from {share}")),
            (
                "codex",
                "skipped",
                "setup.codex.enabled is false".to_owned()
            ),
            (
                "codex-hooks",
                "skipped",
                "the codex step was skipped".to_owned()
            ),
            ("agy", "kept", format!("bilbo from {share}")),
            ("refresh-timer", "kept", world.timer_line("refresh", "10m")),
            ("derive-timer", "kept", world.timer_line("derive", "30m")),
        ]
        .map(|(step, status, detail)| (step.to_owned(), status.to_owned(), detail))
    );
    let again = world.talk_in(
        &["setup", "--plugin", &fixture],
        &[],
        keyed(&plan),
        on_the_pty(TALL),
    );
    assert_eq!(
        report_of(&shown(&again)),
        [
            "",
            "◆  Agents' notes       Already set up",
            "◆  Claude Code         Already set up",
            "○  Codex               Left out, as you chose",
            "○  Codex permissions   Left out with Codex",
            "◆  Antigravity         Already set up",
            "◆  Sessions and notes  Already set up",
            "◆  AI notes            Runs every 30 minutes",
            "",
            "◆  Setup done: 5 already set up, 2 left out",
            "   To change an answer later, run bilbo setup --ask",
        ]
    );
    assert_eq!(
        fs::read_to_string(world.config_file()).expect("config"),
        held
    );
}

#[test]
fn a_key_file_is_kept_under_a_umask_that_leaves_the_owner_without_write() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new("setup-pty-file-umask");
    world.furnish();
    for name in KEEPERS {
        fs::remove_file(world.tools.join(name)).expect("a stand-in removed");
    }
    let state = world.scratch.dir.join("state/bilbo");
    fs::create_dir_all(&state).expect("a state folder");
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).expect("a mode");
    let fixture = world.flag();
    let plan = key_plan(KEY);
    let talk = world.talk_under(
        Some("0277"),
        &["setup", "--plugin", &fixture],
        &[],
        keyed(&plan),
        PERSON,
    );
    assert!(
        !talk.terminal.contains("couldn't save your API key"),
        "{}",
        talk.terminal
    );
    let file = world.scratch.dir.join("state/bilbo/keys/anthropic");
    assert_eq!(
        fs::read(&file).expect("the key file"),
        format!("{KEY}\n").into_bytes()
    );
    let folder = file.parent().expect("the keys folder");
    assert_eq!(
        fs::metadata(folder).expect("a folder").permissions().mode() & 0o7777,
        0o700
    );
}

#[test]
fn a_machine_with_no_store_program_keeps_the_key_in_a_private_file() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new("setup-pty-file");
    world.furnish();
    for name in KEEPERS {
        fs::remove_file(world.tools.join(name)).expect("a stand-in removed");
    }
    let fixture = world.flag();
    let plan = key_plan(KEY);
    let talk = world.talk_in(&["setup", "--plugin", &fixture], &[], keyed(&plan), PERSON);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let store = if cfg!(target_os = "macos") {
        "keychain"
    } else {
        "keyring"
    };
    let rows = shown(&talk);
    let at = rows
        .iter()
        .position(|row| {
            *row == format!("●  bilbo can't use a {store} here. When you finish setup,")
        })
        .expect("the file's info line");
    assert_eq!(
        rows[at + 1],
        "│  it saves the key in a file only you can read:"
    );
    let file = world.scratch.dir.join("state/bilbo/keys/anthropic");
    assert_eq!(rows[at + 2], fit(&format!("│  {}", file.display())));
    assert_eq!(
        fs::read(&file).expect("the key file"),
        format!("{KEY}\n").into_bytes()
    );
    assert_eq!(
        fs::metadata(&file).expect("a file").permissions().mode() & 0o777,
        0o600
    );
    assert!(!String::from_utf8_lossy(&talk.raw).contains("PLUM"));
    let config = fs::read_to_string(world.config_file()).expect("the config");
    let command = key_command(&config);
    assert_eq!(command.len(), 5, "{command:?}");
    assert_eq!(
        command[..4],
        [
            "/bin/sh",
            "-c",
            "IFS= read -r key < \"$1\" && printf '%s\\n' \"$key\"",
            "sh"
        ]
    );
    assert_eq!(command[4], file.display().to_string());
    let printed = Command::new(&command[0])
        .args(&command[1..])
        .env_clear()
        .output()
        .expect("the key command runs");
    assert!(printed.status.success());
    assert_eq!(printed.stderr, b"");
    assert_eq!(String::from_utf8_lossy(&printed.stdout), format!("{KEY}\n"));
}

#[test]
fn a_linked_config_gets_the_lines_to_set_by_hand_and_with_them_the_next_run_changes_nothing() {
    let world = World::new("setup-pty-linked");
    world.furnish();
    let target = world.scratch.dir.join("config/managed.toml");
    fs::write(&target, "").expect("a target");
    fs::remove_file(world.config_file()).expect("removed");
    std::os::unix::fs::symlink(&target, world.config_file()).expect("a link");
    let fixture = world.flag();
    let plan = key_plan(KEY);
    let talk = world.talk_in(
        &["setup", "--plugin", &fixture],
        &[],
        keyed(&plan),
        Options {
            window: Some(Window {
                rows: 90,
                cols: 600,
            }),
            all_on_the_pty: false,
            stderr_to_a_pipe: false,
            mode: None,
        },
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(2), None),
        "{}",
        talk.terminal
    );
    let rows = shown(&talk);
    let head = rows
        .iter()
        .position(|row| row.starts_with("■  cannot save the answers in "))
        .expect("the refusal");
    assert!(rows[head].contains("it is a symbolic link; set them by hand:"));
    let lines: Vec<&str> = rows[head + 1..]
        .iter()
        .filter_map(|row| row.strip_prefix("   "))
        .collect();
    let split = lines
        .iter()
        .position(|line| *line == "add these lines to it:")
        .expect("the tables");
    let last = lines
        .iter()
        .position(|line| *line == "your API key is saved in your macOS keychain")
        .or_else(|| {
            lines
                .iter()
                .position(|line| line.starts_with("your API key is saved in"))
        })
        .expect("the key's line");
    assert!(
        lines[..split]
            .iter()
            .any(|line| line.starts_with("llm.anthropic.api.key_command = [")),
        "{lines:#?}"
    );
    assert_eq!(
        world.programs.item(keeper(), "bilbo", "anthropic"),
        Some(KEY.as_bytes().to_vec())
    );
    let writable = World::new("setup-pty-linked-twin");
    writable.furnish();
    let twin_fixture = writable.flag();
    let twin_plan = key_plan(KEY);
    let twin = writable.talk_in(
        &["setup", "--plugin", &twin_fixture],
        &[],
        keyed(&twin_plan),
        PERSON,
    );
    assert_eq!(twin.code, Some(0), "{}", twin.terminal);
    let written = format!(
        "{}\n\n{}\n",
        lines[..split].join("\n"),
        lines[split + 1..last].join("\n")
    );
    fs::write(&target, written).expect("the lines are written");
    let view = |w: &World| {
        let run = w.run_with(&w.bin, &["config"], &[]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        let folder = w.scratch.dir.display().to_string();
        let seen = format!(" ({folder}/config/config.toml:");
        run.stdout
            .replace(&folder, "S")
            .lines()
            .map(|line| {
                line.split(&seen.replace(&folder, "S"))
                    .next()
                    .unwrap_or(line)
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(view(&world), view(&writable));
    let plan = [(&[APPLY][..], keys(&[ENTER]))];
    let next = world.talk_in(&["setup", "--plugin", &fixture], &[], keyed(&plan), PERSON);
    assert_eq!(
        (next.code, next.signal),
        (Some(0), None),
        "{}",
        next.terminal
    );
    assert!(
        shown(&next)
            .iter()
            .any(|row| row.starts_with("◆  No setting changed in ")),
        "{:#?}",
        shown(&next)
    );
}

#[test]
fn ask_starts_from_what_is_set_and_writes_the_one_answer_that_changed() {
    let world = walked_first("setup-pty-ask");
    let held = fs::read_to_string(world.config_file()).expect("config");
    let fixture = world.flag();
    let kept = [
        (
            &[TOOLS, "◼ Claude Code", "◻ Codex", "◼ Antigravity"][..],
            keys(&[ENTER]),
        ),
        (&[NOTES, "◉ Yes / ○ No"][..], keys(&[ENTER])),
        (
            &[FOLDERS, "◼ ~/vault", "◼ ~/Field Notes", "◻ ~/Notes"][..],
            keys(&[ENTER]),
        ),
        (&[MODEL, "◉ Yes / ○ No"][..], keys(&[ENTER])),
        (&[ACCOUNT, "◉ Your Claude Code login"][..], keys(&[ENTER])),
        (&[APPLY][..], keys(&[ENTER])),
    ];
    let talk = world.talk_in(
        &["setup", "--ask", "--plugin", &fixture],
        &[],
        keyed(&kept),
        PERSON,
    );
    assert_eq!(talk.code, Some(0), "{}", talk.terminal);
    assert_eq!(
        fs::read_to_string(world.config_file()).expect("config"),
        held
    );
    let plan = [
        (
            &[TOOLS, "◼ Claude Code", "◻ Codex", "◼ Antigravity"][..],
            keys(&[b" ", ENTER]),
        ),
        (&[NOTES, "◉ Yes / ○ No"][..], keys(&[ENTER])),
        (
            &[FOLDERS, "◼ ~/vault", "◼ ~/Field Notes", "◻ ~/Notes"][..],
            keys(&[ENTER]),
        ),
        (&[MODEL, "◉ Yes / ○ No"][..], keys(&[ENTER])),
        (&[ACCOUNT, "◉ Your Claude Code login"][..], keys(&[ENTER])),
        (&[APPLY][..], keys(&[ENTER])),
    ];
    let talk = world.talk_in(
        &["setup", "--ask", "--plugin", &fixture],
        &[],
        keyed(&plan),
        PERSON,
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let home = world.home().display().to_string();
    let after = fs::read_to_string(world.config_file()).expect("config");
    let want = held
        .replace(
            "[setup.claude]\nenabled = true",
            "[setup.claude]\nenabled = false",
        )
        .replace(
            &format!("[[follow]]\npath = \"{home}/.claude/projects\"\nkind = \"session\"\n\n"),
            "",
        );
    assert_ne!(want, held);
    assert_eq!(after, want);
}

fn sends_by_the_login(world: &World) {
    fs::write(
        world.config_file(),
        format!(
            "[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"tool\"\n\n[[follow]]\npath = \"{}/.claude/projects\"\nkind = \"session\"\n",
            world.home().display()
        ),
    )
    .expect("a config");
}

fn ask_plan(key: &str) -> Vec<(&'static [&'static str], Vec<u8>)> {
    vec![
        (&[TOOLS][..], keys(&[ENTER])),
        (&[NOTES][..], keys(&[b"n"])),
        (&[MODEL][..], keys(&[ENTER])),
        (&[ACCOUNT][..], keys(&[DOWN, ENTER])),
        (&[ASK_KEY][..], keys(&[key.as_bytes(), ENTER])),
        (&[APPLY][..], keys(&[ENTER])),
    ]
}

#[test]
fn a_keep_that_fails_is_said_by_its_end() {
    let store = if cfg!(target_os = "macos") {
        "add"
    } else {
        "store"
    };
    let model = "[derive]\nenabled = true\nall = [\"session\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"tool\"\n";
    for (name, arm, head) in [
        ("refused", true, "▲  bilbo couldn't save your API key."),
        (
            "another",
            false,
            "▲  bilbo couldn't confirm your API key was saved.",
        ),
    ] {
        let world = World::new(&format!("setup-pty-keep-{name}"));
        world.furnish();
        sends_by_the_login(&world);
        if arm {
            world
                .programs
                .fail(keeper(), store, Fail::Exit("the store said no"), false)
                .expect("armed");
        } else {
            world
                .programs
                .other_key(keeper(), b"OTHER")
                .expect("another key");
        }
        let fixture = world.flag();
        let plan = ask_plan(KEY);
        let talk = world.talk_in(
            &["setup", "--ask", "--plugin", &fixture],
            &[],
            keyed(&plan),
            on_the_pty(TALL),
        );
        assert_eq!(
            (talk.code, talk.signal),
            (Some(1), None),
            "{name}: {}",
            talk.terminal
        );
        let rows = shown(&talk);
        assert!(rows.iter().any(|row| row == head), "{name}: {rows:#?}");
        assert!(
            !rows.iter().any(|row| row.contains("may have changed")),
            "{name}"
        );
        assert_eq!(
            rows.iter()
                .any(|row| row == "│  Your login keyring may be locked or not set up yet."),
            arm && cfg!(target_os = "linux"),
            "{name}"
        );
        assert!(
            rows.iter()
                .any(|row| row == "◆  AI notes            Runs every 30 minutes"),
            "{name}: {rows:#?}"
        );
        let config = fs::read_to_string(world.config_file()).expect("config");
        assert!(!config.contains("key_command"), "{name}: {config}");
        assert!(config.contains(model), "{name}: {config}");
        assert!(!String::from_utf8_lossy(&talk.raw).contains("PLUM"));
    }
    a_replacing_key_that_cannot_be_kept_says_the_slot_may_have_changed();
}

fn a_replacing_key_that_cannot_be_kept_says_the_slot_may_have_changed() {
    let store = if cfg!(target_os = "macos") {
        "add"
    } else {
        "store"
    };
    let world = World::new("setup-pty-maybe");
    world.furnish();
    let fixture = world.flag();
    let plan = key_plan(KEY);
    let talk = world.talk_in(&["setup", "--plugin", &fixture], &[], keyed(&plan), PERSON);
    assert_eq!(talk.code, Some(0), "{}", talk.terminal);
    let held = fs::read_to_string(world.config_file()).expect("config");
    world
        .programs
        .fail(keeper(), store, Fail::Exit("the store said no"), false)
        .expect("armed");
    let replacing = [
        (&[TOOLS][..], keys(&[ENTER])),
        (&[NOTES][..], keys(&[ENTER])),
        (&[MODEL][..], keys(&[ENTER])),
        (&[ACCOUNT][..], keys(&[ENTER])),
        (
            &[ASK_KEY, "leave it empty to keep the current key"][..],
            keys(&[b"sk-test-PLUM-NEW", ENTER]),
        ),
        (&[APPLY][..], keys(&[ENTER])),
    ];
    let talk = world.talk_in(
        &["setup", "--ask", "--plugin", &fixture],
        &[],
        keyed(&replacing),
        on_the_pty(TALL),
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(1), None),
        "{}",
        talk.terminal
    );
    let rows = shown(&talk);
    assert!(
        rows.iter()
            .any(|row| row == "▲  bilbo couldn't save your API key."),
        "{rows:#?}"
    );
    assert!(
        rows.iter().any(|row| row.contains("may have changed")),
        "{rows:#?}"
    );
    assert_eq!(
        fs::read_to_string(world.config_file()).expect("config"),
        held
    );
    assert!(!String::from_utf8_lossy(&talk.raw).contains("PLUM"));
}

#[test]
fn the_folder_list_completes_adds_and_refuses() {
    let world = World::new("setup-pty-folders");
    world.furnish();
    let home = world.home();
    if cfg!(target_os = "macos") {
        fs::create_dir_all(home.join("Documents/vault")).expect("a vault");
        fs::create_dir_all(home.join("Documents/private/hidden-child")).expect("a folder");
        fs::create_dir_all(home.join("shelf/shelf-child")).expect("a folder");
        std::os::unix::fs::symlink("Documents/private", home.join("shortcut")).expect("a link");
        let settings = home.join("Library/Application Support/obsidian/obsidian.json");
        fs::write(
            &settings,
            format!(
                "{{\"vaults\":{{\"f2c1\":{{\"path\":\"{0}/vault\"}},\"a9b8\":{{\"path\":\"{0}/Documents/vault\"}}}}}}",
                home.display()
            ),
        )
        .expect("obsidian's settings");
    }
    let fixture = world.flag();
    let guarded: &[&str] = &["Choose a folder outside ~/Documents."];
    let empty: &[&str] = &["+ type or paste"];
    let plan: Vec<(Look<'static>, Vec<u8>)> = vec![
        (at(&[TOOLS]), keys(&[ENTER])),
        (at(&[NOTES]), keys(&[b"y"])),
        (at(&[FOLDERS]), keys(&[DOWN, DOWN, b"~/Fi"])),
        (
            Look {
                shows: &["+ ~/Field Notes/", "Field Trips"],
                picked: Some("    Field Notes/"),
                cursor: Some(("+ ~/Fi", 9)),
                ..Look::default()
            },
            keys(&[TAB]),
        ),
        (
            Look {
                shows: &["+ ~/Field Notes/"],
                cursor: Some(("+ ~/Field Notes/", 19)),
                ..Look::default()
            },
            keys(&[ENTER]),
        ),
        (at(&["◼ ~/Field Notes"]), keys(&[b"~/Notes/todo.md", ENTER])),
        (at(&["That's a file."]), keys(&[ESC])),
        (at(empty), keys(&[b"~/Feld", ENTER])),
        (at(&["There's no folder at that path."]), keys(&[ESC])),
    ];
    let mut steps = keyed(&plan);
    let typed: Vec<Vec<u8>> = [
        keys(&[b"~/documents/x", ENTER]),
        keys(&[b"~/shortcut", ENTER]),
        keys(&[b"~/F"]),
        keys(&[&[0x7f], b"sh"]),
        keys(&[b"~/shortcut/"]),
        keys(&[&[3]]),
        keys(&[b"~/shelf/"]),
    ]
    .to_vec();
    let behind = Look {
        shows: &["+ ~/shortcut/"],
        lacks: &["hidden-child"],
        cursor: Some(("+ ~/shortcut/", 16)),
        ..Look::default()
    };
    let none_offered = Look {
        shows: &["+ ~/sh", "    shelf/"],
        lacks: &["shortcut"],
        cursor: Some(("+ ~/sh", 9)),
        ..Look::default()
    };
    let sibling = Look {
        shows: &["+ ~/shelf/", "    shelf-child/"],
        ..Look::default()
    };
    if cfg!(target_os = "macos") {
        steps.extend([
            Step::Screen(empty),
            Step::Bytes(&typed[0]),
            Step::Screen(guarded),
            Step::Bytes(ESC),
            Step::Screen(empty),
            Step::Bytes(&typed[1]),
            Step::Screen(guarded),
            Step::Bytes(ESC),
            Step::Screen(empty),
            Step::Bytes(&typed[2]),
            Step::Screen(&["+ ~/F", "    Field Trips/"]),
            Step::Bytes(&typed[3]),
            Step::Look(none_offered),
            Step::Bytes(ESC),
            Step::Screen(empty),
            Step::Bytes(&typed[4]),
            Step::Screen(&["+ ~/shortcut/"]),
            Step::Bytes(ESC),
            Step::Screen(empty),
            Step::Bytes(&typed[6]),
            Step::Look(sibling),
            Step::Bytes(ESC),
            Step::Screen(empty),
            Step::Bytes(&typed[4]),
            Step::Look(behind),
        ]);
    } else {
        steps.push(Step::Screen(empty));
    }
    steps.push(Step::Bytes(&typed[5]));
    let talk = world.talk_in(&["setup", "--plugin", &fixture], &[], steps, PERSON);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(1), None),
        "{}",
        talk.terminal
    );
    nothing_happened(&world, &talk, "");
    if cfg!(target_os = "macos") {
        assert!(
            talk.terminal.contains("Setup skipped ~/Documents/vault."),
            "{}",
            talk.terminal
        );
    }
}

#[test]
fn a_block_taller_than_the_window_is_a_window_of_its_rows() {
    let short = Options {
        window: Some(Window {
            rows: 12,
            cols: 100,
        }),
        all_on_the_pty: false,
        stderr_to_a_pipe: false,
        mode: None,
    };
    let world = World::new("setup-pty-short");
    world.furnish();
    let fixture = world.flag();
    let plan = walk_plan();
    let mut steps = keyed(&plan[..7]);
    steps.push(Step::Screen(&[APPLY, "enter confirm"]));
    steps.push(Step::HangUp);
    let talk = world.talk_in(&["setup", "--plugin", &fixture], &[], steps, short);
    let screen = talk.screen();
    let from = |start: &str| {
        WALK_SCREEN
            .iter()
            .position(|row| row.starts_with(start))
            .expect("a row of the walk")
    };
    let apply = from("◇  Apply these changes?");
    let mut want = vec!["│  9 lines above · make the window taller to see them".to_owned()];
    want.extend(
        WALK_SCREEN[apply - 8..apply]
            .iter()
            .map(|row| (*row).to_owned()),
    );
    want.extend(
        [
            "◈  Apply these changes?",
            "│  ◉ Yes / ○ No",
            "└  ←→ choose · enter confirm",
        ]
        .map(str::to_owned),
    );
    assert_eq!(screen.rows, want);
    let boxed = &WALK_SCREEN[from("◇  Setup will")..apply - 2];
    for line in boxed {
        let held = boxed.iter().filter(|other| *other == line).count();
        let seen = screen
            .scrolled
            .iter()
            .chain(&screen.rows)
            .filter(|row| *row == line)
            .count();
        assert!(
            seen <= held,
            "{line:?} is held {seen} times: {screen:#?}",
            screen = screen.rows
        );
    }
    assert_eq!(
        screen.scrolled.last().map(String::as_str),
        Some("│"),
        "{:#?}",
        screen.scrolled
    );

    let crowded = World::new("setup-pty-crowded");
    crowded.furnish();
    let mut spelt = Vec::new();
    for n in 1..=20 {
        fs::create_dir_all(crowded.home().join(format!("f{n:02}"))).expect("a folder");
        spelt.push(format!("\"~/f{n:02}\""));
    }
    fs::write(
        crowded.config_file(),
        format!("setup.suggest = [{}]\n", spelt.join(", ")),
    )
    .expect("config");
    let fixture = crowded.flag();
    let plan: Vec<(Look<'static>, Vec<u8>)> = vec![
        (at(&[TOOLS]), keys(&[ENTER])),
        (at(&[NOTES]), keys(&[b"y"])),
        (at(&[FOLDERS]), keys(&[UP, b"~/Fi"])),
        (
            Look {
                shows: &["+ ~/Field Notes/", "Field Trips"],
                picked: Some("    Field Notes/"),
                cursor: Some(("+ ~/Fi", 9)),
                ..Look::default()
            },
            keys(&[DOWN]),
        ),
    ];
    let mut steps = keyed(&plan);
    steps.push(Step::Look(Look {
        shows: &["+ ~/Field Trips/", "Field Notes/", "Field Trips/"],
        picked: Some("    Field Trips/"),
        cursor: Some(("+ ~/Fi", 9)),
        ..Look::default()
    }));
    steps.push(Step::HangUp);
    let talk = crowded.talk_in(
        &["setup", "--plugin", &fixture],
        &[],
        steps,
        Options {
            window: Some(Window {
                rows: 12,
                cols: 100,
            }),
            all_on_the_pty: false,
            stderr_to_a_pipe: false,
            mode: None,
        },
    );
    let rows = talk.screen().rows;
    assert_eq!(
        rows[0],
        "│  15 lines above · make the window taller to see them"
    );
    assert_eq!(
        rows[8..],
        [
            "│  + ~/Field Trips/",
            "│      Field Notes/",
            "│      Field Trips/",
            "└  tab complete · ↑↓ choose · enter add typed path · esc clear the path",
        ]
    );
}
