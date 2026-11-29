use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use bilbo_programs::{Fail, Programs, plugin_folder};

use super::scratch::{Scratch, closed};
use super::sessions::write_sessions;
use super::tty::{self, Step, Talk};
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
        fs::hard_link(&real, &program)
            .or_else(|_| fs::copy(&real, &program).map(|_| ()))
            .expect("a copy of the binary");
        plugin_folder(&folder.join("share/bilbo")).expect("a plugin folder");
        program
    }

    fn share(&self, label: &str) -> PathBuf {
        self.scratch.dir.join(label).join("share/bilbo")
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
fn a_run_from_another_package_updates_the_plugins_and_the_timers() {
    let world = World::new("setup-another-package");
    let first = world.package("one");
    let second = world.package("two");
    let skill = world
        .share("two")
        .join("plugins/bilbo/skills/recall/SKILL.md");
    let text = fs::read_to_string(&skill).expect("a skill");
    fs::write(&skill, format!("{text}One more line.\n")).expect("a changed skill");
    assert_eq!(world.setup(&first).code, 0);
    let run = world.setup(&second);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let (one, two) = (world.share("one"), world.share("two"));
    assert_eq!(
        statuses(&run),
        [
            ("notes".to_owned(), "kept".to_owned()),
            ("claude".to_owned(), "updated".to_owned()),
            ("codex".to_owned(), "updated".to_owned()),
            ("codex-hooks".to_owned(), "kept".to_owned()),
            ("agy".to_owned(), "updated".to_owned()),
            ("refresh-timer".to_owned(), "updated".to_owned()),
            ("derive-timer".to_owned(), "updated".to_owned()),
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
    assert!(details[5].contains("; its unit differed"), "{}", details[5]);
    for verb in ["refresh", "derive"] {
        let text = world.unit_text(verb);
        assert!(text.contains(&second.display().to_string()), "{verb}");
        assert!(!text.contains(&first.display().to_string()), "{verb}");
    }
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
    let first = pair.package("one");
    let second = pair.package("two");
    let skill = pair
        .share("two")
        .join("plugins/bilbo/skills/recall/SKILL.md");
    let text = fs::read_to_string(&skill).expect("a skill");
    fs::write(&skill, format!("{text}One more line.\n")).expect("a changed skill");
    assert_eq!(pair.setup(&first).code, 0);
    assert_eq!(pair.setup(&second).code, 0);
    audit_names(
        &pair,
        &[
            pair.share("one").display().to_string(),
            pair.share("two").display().to_string(),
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

const REMOVAL: [&str; 6] = [
    "claude",
    "codex-hooks",
    "codex",
    "agy",
    "refresh-timer",
    "derive-timer",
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
    let first = world.package("one");
    let run = world.run_with(&first, &["setup"], &[]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    fs::remove_dir_all(world.share("one")).expect("the package's folder is gone");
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

const Q1: &str = "An empty answer takes every tool listed.\n";
const Q2: &str = "bilbo keeps them in its store, on this machine.\n";
const Q3: &str = "agents write in the notes folder alone.\n";
const MORE: &str = "Type its number or its path, then Enter. An empty answer goes on.\n";
const Q4: &str = "The note skill writes there and in no other folder.\n";
const Q5: &str = "The model writes notes, and summaries while they are on, and bilbo keeps them.\n";
const TAGGED: &str = "and every entry tagged with them.\n";
const ANOTHER: &str = "An empty answer goes on.\n";

impl World {
    fn config_file(&self) -> PathBuf {
        self.scratch.dir.join("config/config.toml")
    }

    fn lock_file(&self) -> PathBuf {
        self.scratch.dir.join("config/config.toml.lock")
    }

    fn notes_folder(&self) -> PathBuf {
        self.home().join(".local/share/bilbo/notes")
    }

    fn furnish(&self) {
        write_sessions(&self.scratch.dir);
        let home = self.home();
        for folder in ["vault", "Documents/vault", "Notes"] {
            fs::create_dir_all(home.join(folder)).expect("a folder");
        }
        let settings = if cfg!(target_os = "macos") {
            home.join("Library/Application Support/obsidian")
        } else {
            home.join(".config/obsidian")
        };
        fs::create_dir_all(&settings).expect("obsidian's folder");
        fs::write(
            settings.join("obsidian.json"),
            format!(
                "{{\"vaults\":{{\"a\":{{\"path\":\"{h}/vault\"}},\"b\":{{\"path\":\"{h}/Documents/vault\"}}}}}}",
                h = home.display()
            ),
        )
        .expect("obsidian.json");
    }

    fn talk(&self, words: &[&str], extra: &[(&str, &str)], steps: Vec<Step<'_>>) -> Talk {
        let mut command = Command::new(&self.bin);
        command.env_clear();
        for (name, value) in self.scratch.env() {
            command.env(name, value);
        }
        command.env("PATH", &self.tools).envs(tty::ENV);
        for (name, value) in extra {
            command.env(name, value);
        }
        command.args(words);
        tty::converse(command, steps, Duration::from_secs(60))
    }

    fn flag(&self) -> String {
        self.fixture.display().to_string()
    }

    fn calls(&self) -> Vec<String> {
        self.since(&[0; 5])
    }

    fn first_run(&self) -> Talk {
        self.scratch.config("");
        let fixture = self.flag();
        let missing = self.home().join("missing").display().to_string();
        let vault = if cfg!(target_os = "macos") { "1" } else { "2" };
        self.talk(
            &["setup", "--plugin", &fixture],
            &[],
            vec![
                Step::Wait(Q1),
                Step::Type("9"),
                Step::Wait(Q1),
                Step::Type("1"),
                Step::Wait(Q2),
                Step::Type(""),
                Step::Wait(Q3),
                Step::Type(&missing),
                Step::Wait(Q3),
                Step::Type("relative"),
                Step::Wait(Q3),
                Step::Type(vault),
                Step::Wait(MORE),
                Step::Type(""),
                Step::Wait(Q4),
                Step::Type(""),
                Step::Wait(Q5),
                Step::Type("2"),
                Step::Wait(TAGGED),
                Step::Type("."),
                Step::Wait(TAGGED),
                Step::Type("garden"),
                Step::Wait(ANOTHER),
                Step::Type(""),
            ],
        )
    }

    fn valid_first_run(&self) -> Talk {
        self.scratch.config("");
        let fixture = self.flag();
        let vault = if cfg!(target_os = "macos") { "1" } else { "2" };
        self.talk(
            &["setup", "--plugin", &fixture],
            &[],
            vec![
                Step::Wait(Q1),
                Step::Type("1"),
                Step::Wait(Q2),
                Step::Type(""),
                Step::Wait(Q3),
                Step::Type(vault),
                Step::Wait(MORE),
                Step::Type(""),
                Step::Wait(Q4),
                Step::Type(""),
                Step::Wait(Q5),
                Step::Type("2"),
                Step::Wait(TAGGED),
                Step::Type("garden"),
                Step::Wait(ANOTHER),
                Step::Type(""),
            ],
        )
    }

    fn first_run_text(&self) -> String {
        let h = self.home().display().to_string();
        let guard = if cfg!(target_os = "macos") {
            format!(
                "\u{25cf}  {h}/Documents/vault is not followed: macOS keeps bilbo's timer out of {h}/Documents; move the folder, or follow it by hand once bilbo has access in System Settings\n"
            )
        } else {
            String::new()
        };
        let (suggested, vault) = if cfg!(target_os = "macos") {
            (
                format!("   1  {h}/vault, an Obsidian vault\n   2  {h}/Notes\n"),
                "1",
            )
        } else {
            (
                format!(
                    "   1  {h}/Documents/vault, an Obsidian vault\n   2  {h}/vault, an Obsidian vault\n   3  {h}/Notes\n"
                ),
                "2",
            )
        };
        let q1 = "\u{25cf}  Which tools should get bilbo's plugin?\n   1  Claude Code\n   2  Codex, where bilbo also trusts the plugin's hooks\n   3  AGY\n   Type the numbers, then Enter; 0 for none. An empty answer takes every tool listed.\n";
        let q2 = format!(
            "\u{25cf}  Whose sessions should bilbo keep?\n   1  Claude Code's, in {h}/.claude/projects: 3 session files\n   2  Codex's, in {h}/.codex/sessions: 1 session file\n   Type the numbers, then Enter; 0 for none. An empty answer takes every folder listed.\n   bilbo keeps them in its store, on this machine.\n"
        );
        let q3 = format!(
            "\u{25cf}  Which folders of Markdown notes should bilbo read?\n{suggested}   Type the numbers, or one folder's path, then Enter. An empty answer adds none.\n   bilbo reads these folders and writes no file in them; agents write in the notes folder alone.\n"
        );
        let q4 = format!(
            "\u{25cf}  Where should agents write new notes?\n   1  {h}/.local/share/bilbo/notes, bilbo's own folder\n   2  {h}/vault\n   Type 1 or 2, then Enter. An empty answer takes 1.\n   The note skill writes there and in no other folder.\n"
        );
        let q5 = "\u{25cf}  Should a model write notes about your sessions?\n   1  no\n   2  yes, through Claude Code and its own login\n   3  yes, through Anthropic's API, with a key\n   4  yes, through OpenAI's API, with a key\n   Type 1, 2, 3 or 4, then Enter. An empty answer is no: bilbo sends nothing to a model.\n   With a yes, a timer can send the text of what you name next to a model of that provider, as it stops growing. The model writes notes, and summaries while they are on, and bilbo keeps them.\n";
        let names = "\u{25cf}  What may be sent?\n   Type words of a path, then Enter: a project's name, or a folder's. An entry's id names that one entry. An empty answer names none.\n   The words name every session whose file's path, or a folder it worked in, holds them, every Markdown file whose path holds them, in a folder's name or its own, and every entry tagged with them.\n";
        format!(
            "{q1}9\n\u{25b2}  '9' is not 1, 2 or 3\n{q1}1\n{q2}\n{guard}{q3}{h}/missing\n\u{25b2}  {h}/missing is not a folder\n{q3}relative\n\u{25b2}  'relative' is not an absolute path\n{q3}{vault}\n\u{25cf}  Another folder?\n   Type its number or its path, then Enter. An empty answer goes on.\n\n{q4}\n{q5}2\n\u{25cf}  the model is claude-sonnet-5-5\n   change it with bilbo config set llm.anthropic.model <model>\n{names}.\n\u{25b2}  '.' has no letter or digit\n{names}garden\n\u{25cf}  Another name?\n   An empty answer goes on.\n\n\u{25cf}  saved the answers in {config}\n",
            config = self.config_file().display()
        )
    }

    fn after_the_first_run(&self) -> String {
        let h = self.home().display().to_string();
        format!(
            "[setup.claude]\nenabled = true\n\n[setup.codex]\nenabled = false\n\n[setup.agy]\nenabled = false\n\n[setup]\nnotes = \"{notes}\"\n\n[derive]\nenabled = true\nin = [\"garden\"]\n\n[llm]\nprovider = \"anthropic\"\n\n[llm.anthropic]\nvia = \"tool\"\n\n[llm.anthropic.tool]\nprogram = \"{tools}/claude\"\n\n[[follow]]\npath = \"{h}/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"{h}/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"{h}/vault\"\nkind = \"markdown\"\n\n[[follow]]\npath = \"{notes}\"\nkind = \"markdown\"\n",
            notes = self.notes_folder().display(),
            tools = self.tools.display()
        )
    }
}

fn as_pairs(rows: &[Row]) -> Vec<(&str, &str)> {
    rows.iter()
        .map(|(step, status, _)| (step.as_str(), status.as_str()))
        .collect()
}

#[test]
fn a_person_at_a_terminal_answers_every_question_and_setup_does_as_answered() {
    let world = World::new("setup-pty-first");
    world.furnish();
    let talk = world.first_run();
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    assert_eq!(talk.terminal, world.first_run_text());
    let fixture = world.fixture.display().to_string();
    let rows = rows_of(&talk.piped);
    let detail = |step: &str| {
        rows.iter()
            .find(|(name, _, _)| name == step)
            .map(|(_, _, detail)| detail.clone())
            .unwrap_or_default()
    };
    assert_eq!(
        as_pairs(&rows),
        [
            ("notes", "installed"),
            ("claude", "installed"),
            ("codex", "skipped"),
            ("codex-hooks", "skipped"),
            ("agy", "skipped"),
            ("refresh-timer", "installed"),
            ("derive-timer", "installed"),
        ]
    );
    assert_eq!(
        detail("notes"),
        format!("made {}", world.notes_folder().display())
    );
    assert_eq!(detail("claude"), format!("{MARKETPLACE_ID} from {fixture}"));
    assert_eq!(detail("codex"), "setup.codex.enabled is false");
    assert_eq!(detail("codex-hooks"), "the codex step was skipped");
    assert_eq!(detail("agy"), "setup.agy.enabled is false");
    assert_eq!(detail("refresh-timer"), world.timer_line("refresh", "10m"));
    assert_eq!(detail("derive-timer"), world.timer_line("derive", "30m"));
    assert_eq!(
        fs::read_to_string(world.config_file()).expect("the config"),
        world.after_the_first_run()
    );
    assert!(world.programs.log("codex").is_empty());
    assert!(world.programs.log("agy").is_empty());
}

#[test]
fn after_the_answers_a_second_run_and_a_removal_ask_nothing_and_change_no_byte_of_the_config() {
    let world = World::new("setup-pty-second");
    world.furnish();
    let first = world.valid_first_run();
    assert_eq!(first.code, Some(0), "{}", first.terminal);
    let bytes = fs::read(world.config_file()).expect("the config");
    let fixture = world.flag();

    let second = world.talk(&["setup", "--plugin", &fixture], &[], vec![]);
    assert_eq!((second.code, second.signal), (Some(0), None));
    assert_eq!(second.terminal, "");
    assert_eq!(
        as_pairs(&rows_of(&second.piped)),
        [
            ("notes", "kept"),
            ("claude", "kept"),
            ("codex", "skipped"),
            ("codex-hooks", "skipped"),
            ("agy", "skipped"),
            ("refresh-timer", "kept"),
            ("derive-timer", "kept"),
        ]
    );
    assert_eq!(fs::read(world.config_file()).expect("the config"), bytes);

    let removal = world.talk(&["setup", "--remove"], &[], vec![]);
    assert_eq!((removal.code, removal.signal), (Some(0), None));
    assert_eq!(removal.terminal, "");
    assert_eq!(
        as_pairs(&rows_of(&removal.piped)),
        [
            ("claude", "removed"),
            ("codex-hooks", "skipped"),
            ("codex", "skipped"),
            ("agy", "skipped"),
            ("refresh-timer", "removed"),
            ("derive-timer", "removed"),
        ]
    );
    assert_eq!(fs::read(world.config_file()).expect("the config"), bytes);
}

#[test]
fn ask_at_a_terminal_shows_what_is_set_and_writes_the_one_answer_that_changed() {
    let world = World::new("setup-pty-ask");
    world.furnish();
    let first = world.valid_first_run();
    assert_eq!(first.code, Some(0), "{}", first.terminal);
    let single = "provider = 'anthropic'\n";
    let before = fs::read_to_string(world.config_file())
        .expect("the config")
        .replace("provider = \"anthropic\"\n", single);
    assert!(before.contains(single), "{before}");
    fs::write(world.config_file(), &before).expect("the config in another spelling");
    let fixture = world.flag();
    let talk = world.talk(
        &["setup", "--ask", "--plugin", &fixture],
        &[],
        vec![
            Step::Wait("keeps what is set now: 1.\n"),
            Step::Type(""),
            Step::Wait(Q2),
            Step::Type("1"),
            Step::Wait(Q3),
            Step::Type(""),
            Step::Wait(Q4),
            Step::Type(""),
            Step::Wait(Q5),
            Step::Type(""),
        ],
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let h = world.home().display().to_string();
    let at = |text: &str| {
        talk.terminal
            .find(text)
            .unwrap_or_else(|| panic!("{text:?} in {}", talk.terminal))
    };
    let order = [
        "Which tools should get bilbo's plugin?",
        "An empty answer keeps what is set now: 1.\n",
        "Whose sessions should bilbo keep?",
        "An empty answer keeps what is set now: 1 and 2.\n",
        "Which folders of Markdown notes should bilbo read?",
        &format!("{h}/Notes\n"),
        "Where should agents write new notes?",
        "Type 1 or 2, then Enter. An empty answer keeps what is set now: 1.\n",
        "Should a model write notes about your sessions?",
        "An empty answer keeps what is set now: 2.\n",
        &format!("saved the answers in {}\n", world.config_file().display()),
    ];
    let places: Vec<usize> = order.iter().map(|text| at(text)).collect();
    assert!(
        places.windows(2).all(|pair| pair[0] < pair[1]),
        "{places:?}"
    );
    assert_eq!(
        as_pairs(&rows_of(&talk.piped)),
        [
            ("notes", "kept"),
            ("claude", "kept"),
            ("codex", "skipped"),
            ("codex-hooks", "skipped"),
            ("agy", "skipped"),
            ("refresh-timer", "kept"),
            ("derive-timer", "kept"),
        ]
    );
    let codex = format!("[[follow]]\npath = \"{h}/.codex/sessions\"\nkind = \"session\"\n\n");
    assert_eq!(
        fs::read_to_string(world.config_file()).expect("the config"),
        before.replace(&codex, "")
    );
    assert!(
        fs::read_to_string(world.config_file())
            .expect("the config")
            .contains(single)
    );
}

#[test]
fn the_end_of_input_or_an_interrupt_at_a_question_leaves_the_machine_as_it_was() {
    let untouched = |world: &World, talk: &Talk| {
        assert_eq!(talk.piped, "");
        assert_eq!(
            fs::read_to_string(world.config_file()).expect("the config"),
            ""
        );
        assert!(!world.lock_file().exists());
        assert!(!world.notes_folder().exists());
        assert!(world.calls().is_empty(), "{:?}", world.calls());
    };
    let world = World::new("setup-pty-end");
    world.scratch.config("");
    let fixture = world.flag();
    let talk = world.talk(
        &["setup", "--plugin", &fixture],
        &[],
        vec![Step::Wait(Q1), Step::End],
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let asked = talk.terminal.find(Q1).expect("the question");
    let said = talk
        .terminal
        .find("nothing saved and no step run: the input ended before the last answer")
        .expect("the line");
    assert!(asked < said, "{}", talk.terminal);
    untouched(&world, &talk);

    let world = World::new("setup-pty-interrupt");
    world.scratch.config("");
    let fixture = world.flag();
    let talk = world.talk(
        &["setup", "--plugin", &fixture],
        &[],
        vec![
            Step::Wait(Q1),
            Step::Type(""),
            Step::Wait(Q2),
            Step::Interrupt,
        ],
    );
    assert_eq!(
        (talk.code, talk.signal),
        (None, Some(2)),
        "{}",
        talk.terminal
    );
    untouched(&world, &talk);
}

#[test]
fn a_linked_config_gets_the_lines_to_set_by_hand_and_with_them_the_next_run_asks_nothing() {
    let world = World::new("setup-pty-link");
    write_sessions(&world.scratch.dir);
    let target = world.scratch.dir.join("managed.toml");
    fs::write(&target, "").expect("a target");
    fs::remove_file(world.config_file()).expect("the scratch's config goes");
    std::os::unix::fs::symlink(&target, world.config_file()).expect("a link");
    let fixture = world.flag();
    let talk = world.talk(
        &["setup", "--plugin", &fixture],
        &[],
        vec![
            Step::Wait(Q1),
            Step::Type(""),
            Step::Wait(Q2),
            Step::Type(""),
            Step::Wait(Q3),
            Step::Type(""),
            Step::Wait(Q5),
            Step::Type(""),
        ],
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(2), None),
        "{}",
        talk.terminal
    );
    assert_eq!(talk.piped, "");
    assert!(world.calls().is_empty(), "{:?}", world.calls());
    assert_eq!(fs::read_to_string(&target).expect("the target"), "");
    let h = world.home().display().to_string();
    let end = format!(
        "\u{25a0}  cannot save the answers in {}: it is a symbolic link; set them by hand:\n   setup.claude.enabled = true\n   setup.codex.enabled = true\n   setup.agy.enabled = true\n   derive.enabled = false\n   add these lines to it:\n   [[follow]]\n   path = \"{h}/.claude/projects\"\n   kind = \"session\"\n\n   [[follow]]\n   path = \"{h}/.codex/sessions\"\n   kind = \"session\"\n\n   [[follow]]\n   path = \"{}\"\n   kind = \"markdown\"\n",
        world.config_file().display(),
        world.notes_folder().display()
    );
    assert!(talk.terminal.ends_with(&end), "{}", talk.terminal);

    let at = end.find("   setup.claude").expect("the first detail");
    let mut by_hand = String::new();
    for line in end[at..].lines() {
        let line = line.strip_prefix("   ").unwrap_or(line);
        if line != "add these lines to it:" {
            by_hand.push_str(line);
            by_hand.push('\n');
        }
    }
    fs::write(&target, by_hand).expect("the lines set by hand");
    let again = world.talk(&["setup", "--plugin", &fixture], &[], vec![]);
    assert_eq!(
        (again.code, again.signal),
        (Some(0), None),
        "{}",
        again.terminal
    );
    assert_eq!(again.terminal, "");
    let rows = rows_of(&again.piped);
    assert_eq!(rows.len(), 7);
    assert!(
        rows.iter().all(|(_, status, _)| status == "installed"),
        "{rows:?}"
    );
    let follow = world.run_with(&world.bin, &["config", "follow"], &[]);
    assert_eq!(
        follow.stdout,
        format!(
            "[{{ path = \"{h}/.claude/projects\", kind = \"session\" }}, {{ path = \"{h}/.codex/sessions\", kind = \"session\" }}, {{ path = \"{}\", kind = \"markdown\" }}]\n",
            world.notes_folder().display()
        )
    );
}

#[test]
fn a_config_made_while_setup_asks_is_left_to_its_writer() {
    let world = World::new("setup-pty-changed");
    world.scratch.config("");
    let config = world.config_file();
    let fixture = world.flag();
    let mut write_it = || fs::write(&config, "# another writer\n").expect("a write");
    let talk = world.talk(
        &["setup", "--plugin", &fixture],
        &[],
        vec![
            Step::Wait(Q1),
            Step::Type(""),
            Step::Wait(Q2),
            Step::Do(&mut write_it),
            Step::Type(""),
            Step::Wait(Q3),
            Step::Type(""),
            Step::Wait(Q5),
            Step::Type(""),
        ],
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(2), None),
        "{}",
        talk.terminal
    );
    assert!(
        talk.terminal
            .ends_with("\u{25a0}  the config changed while setup asked; run bilbo setup again\n"),
        "{}",
        talk.terminal
    );
    assert!(!talk.terminal.contains("saved the answers"));
    assert_eq!(talk.piped, "");
    assert!(world.calls().is_empty(), "{:?}", world.calls());
    assert_eq!(
        fs::read_to_string(world.config_file()).expect("the config"),
        "# another writer\n"
    );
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
