use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use super::Run;
use super::scratch::{CLAUDE, MAIN, SUBAGENT, Scratch};

const OTHER: &str = "9b1d2c3e-4f5a-4b6c-8d7e-0f1a2b3c4d5e";
const ROLLOUT: &str = "rollout-2026-11-06T09-10-00-019a4f2e-7c1d-7b3a-9e55-2d8c41f0a6b7.jsonl";
const META: &[u8] =
    include_bytes!("../../../libs/entries/rust/fixtures/session/agent-ad63c2b3c9e7a4b3d.meta.json");
const CODEX: &[u8] = include_bytes!(
    "../../../libs/entries/rust/fixtures/session/rollout-2026-11-06T09-10-00-019a4f2e-7c1d-7b3a-9e55-2d8c41f0a6b7.jsonl"
);
const CODEX_PACKED: &[u8] = include_bytes!(
    "../../../libs/entries/rust/fixtures/session/rollout-2026-11-06T09-10-00-019a4f2e-7c1d-7b3a-9e55-2d8c41f0a6b7.jsonl.zst"
);
const SECOND: &str = "rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl";
const SECOND_PACKED: &[u8] = include_bytes!(
    "../../../libs/entries/rust/fixtures/session/rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl.zst"
);
const ROLLOUT_ID: &str = "019a4f2e-7c1d-7b3a-9e55-2d8c41f0a6b7";

pub(crate) fn counts(
    new: u64,
    appended: u64,
    generation: u64,
    unchanged: u64,
    refused: u64,
) -> String {
    format!(
        "new {new}, appended {appended}, new generation {generation}, unchanged {unchanged}, refused {refused}"
    )
}

pub(crate) fn write_sessions(dir: &Path) {
    let project = dir.join("home/.claude/projects/-home-me-src-garden");
    for (path, bytes) in [
        (project.join(format!("{MAIN}.jsonl")), CLAUDE),
        (
            project.join(format!("{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.jsonl")),
            SUBAGENT,
        ),
        (
            project.join(format!(
                "{MAIN}/subagents/agent-ad63c2b3c9e7a4b3d.meta.json"
            )),
            META,
        ),
        (project.join("memory/MEMORY.md"), b"- a memory\n"),
        (project.join(format!("memory/{OTHER}.jsonl")), CLAUDE),
        (
            project.join(format!("{MAIN}/tool-results/{OTHER}.jsonl")),
            CLAUDE,
        ),
        (
            project.join(format!("{MAIN}/workflows/{OTHER}.jsonl")),
            CLAUDE,
        ),
        (
            project.join(format!("{MAIN}/subagents/workflows/wf_1/agent-b2.jsonl")),
            SUBAGENT,
        ),
        (
            dir.join("home/.codex/sessions/2026/11/06").join(ROLLOUT),
            CODEX,
        ),
    ] {
        fs::create_dir_all(path.parent().expect("a parent")).expect("folders");
        fs::write(path, bytes).expect("a fixture");
    }
}

/// Every run of the binary gets this HOME, never the real one.
fn harness(test: &str) -> Scratch {
    let scratch = Scratch::new(test);
    write_sessions(&scratch.dir);
    scratch
}

fn main_session(scratch: &Scratch) -> PathBuf {
    scratch.dir.join(format!(
        "home/.claude/projects/-home-me-src-garden/{MAIN}.jsonl"
    ))
}

fn skipped_agy(scratch: &Scratch) -> String {
    format!(
        "bilbo: skipped {}: no such file or folder\n",
        scratch.path("home/.gemini/antigravity-cli/brain")
    )
}

pub(crate) fn first(run: &Run) -> &str {
    run.stdout.lines().next().unwrap_or_default()
}

#[test]
fn a_projects_folder_and_a_sessions_folder_are_kept_and_a_second_run_keeps_nothing() {
    let scratch = harness("sessions_twice");
    let projects = scratch.path("home/.claude/projects");
    let sessions = scratch.path("home/.codex/sessions");
    let run = scratch.run(&["remember", &projects, "--kind", "session"]);
    assert_eq!(
        (run.code, first(&run)),
        (0, counts(3, 0, 0, 0, 0).as_str()),
        "{}",
        run.stderr
    );
    let run = scratch.run(&["remember", &sessions]);
    assert_eq!(
        (run.code, first(&run)),
        (0, counts(1, 0, 0, 0, 0).as_str()),
        "{}",
        run.stderr
    );
    let run = scratch.run(&["remember", &projects, "--kind", "session"]);
    assert_eq!(first(&run), counts(0, 0, 0, 3, 0));
    let run = scratch.run(&["remember", &sessions]);
    assert_eq!(first(&run), counts(0, 0, 0, 1, 0));
    assert_eq!(
        scratch.run(&["remember", &projects]).code,
        2,
        "two kinds claim"
    );
}

#[test]
fn a_grown_session_appends_only_its_new_lines() {
    let scratch = harness("sessions_grown");
    let main = main_session(&scratch);
    let path = main.to_str().expect("UTF-8");
    assert_eq!(scratch.run(&["remember", path]).code, 0);
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(&main)
        .expect("open");
    file.write_all(b"{\"type\":\"user\",\"sessionId\":\"s\"}\n")
        .expect("grow");
    let run = scratch.run(&["remember", path]);
    assert_eq!(first(&run), counts(0, 1, 0, 0, 0));
}

#[test]
fn refresh_with_no_follow_declared_runs_the_three_default_follows() {
    let scratch = harness("refresh_defaults");
    write_brain(&scratch.dir);
    let run = scratch.run(&["refresh"]);
    assert_eq!((run.code, run.stderr.as_str()), (0, ""));
    assert_eq!(first(&run), counts(6, 0, 0, 0, 0));
    let run = scratch.run(&["refresh"]);
    assert_eq!((run.code, run.stderr.as_str()), (0, ""));
    assert_eq!(first(&run), counts(0, 0, 0, 6, 0));
}

#[test]
fn a_home_with_no_agy_folder_skips_that_follow_and_says_so() {
    let scratch = harness("refresh_no_agy");
    let run = scratch.run(&["refresh"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(first(&run), counts(4, 0, 0, 0, 0));
    assert_eq!(run.stderr, skipped_agy(&scratch));
}

#[test]
fn refresh_takes_no_argument_and_touches_no_store() {
    let scratch = harness("refresh_argument");
    let run = scratch.run(&["refresh", "x"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "bilbo: unexpected argument 'x'\nbilbo: usage: bilbo refresh\nbilbo: see 'bilbo refresh --help'\n"
    );
    for folder in ["store", "state", "cache"] {
        assert!(!scratch.dir.join(folder).exists(), "{folder}");
    }
}

#[test]
fn refresh_with_declared_follows_runs_those_instead() {
    let scratch = harness("bare_declared");
    scratch.write("a.md", "a\n");
    let config = format!(
        "[[follow]]\npath = \"{}\"\n\n[[follow]]\npath = \"~/gone\"\nkind = \"session\"\n",
        scratch.path("notes")
    );
    scratch.config(&config);
    let run = scratch.run(&["refresh"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(first(&run), counts(1, 0, 0, 0, 0));
    assert_eq!(
        run.stderr,
        format!(
            "bilbo: skipped {}: no such file or folder\n",
            scratch.path("home/gone")
        )
    );
}

#[test]
fn follow_saves_the_target_in_the_config_file_after_the_defaults() {
    let scratch = harness("follow_saves");
    scratch.write("a.md", "a\n");
    let config = scratch.path("config/config.toml");
    fs::write(&config, "# mine\n[store]\ncompression = 3").expect("a config");
    let notes = scratch.path("notes");
    let run = scratch.run(&["remember", &notes, "--follow"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(first(&run), counts(1, 0, 0, 0, 0));
    assert_eq!(
        run.stderr,
        format!(
            "bilbo: saved the follow in {config}, after the default follows it would replace\n"
        )
    );
    let home = scratch.path("home");
    assert_eq!(
        fs::read_to_string(&config).expect("the config"),
        format!(
            "# mine\n[store]\ncompression = 3\n\n\
             [[follow]]\npath = \"{home}/.claude/projects\"\nkind = \"session\"\n\n\
             [[follow]]\npath = \"{home}/.codex/sessions\"\nkind = \"session\"\n\n\
             [[follow]]\npath = \"{home}/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n\
             [[follow]]\npath = \"{notes}\"\nkind = \"markdown\"\n"
        )
    );
    let again = scratch.run(&["remember", &notes, "--follow"]);
    assert_eq!(
        again.stderr,
        format!("bilbo: {notes} is followed already\n")
    );
    scratch.write("b.md", "b\n");
    let bare = scratch.run(&["refresh"]);
    assert_eq!(first(&bare), counts(5, 0, 0, 1, 0));
}

#[test]
fn follow_never_replaces_a_linked_config_file_and_prints_the_lines_to_add() {
    let scratch = harness("follow_linked");
    scratch.write("a.md", "a\n");
    let config = scratch.path("config/config.toml");
    let managed = scratch.dir.join("managed.toml");
    fs::write(
        &managed,
        "[[follow]]\npath = \"~/.claude/projects\"\nkind = \"session\"\n",
    )
    .expect("the managed file");
    fs::remove_file(&config).expect("remove");
    symlink(&managed, &config).expect("link");
    let notes = scratch.path("notes");
    let run = scratch.run(&["remember", &notes, "--follow"]);
    assert_eq!(run.code, 2);
    assert_eq!(
        first(&run),
        counts(1, 0, 0, 0, 0),
        "the target is kept first"
    );
    assert_eq!(
        run.stderr,
        format!(
            "bilbo: cannot save the follow in {config}: it is a symbolic link; add these lines to it:\n\
             bilbo: [[follow]]\n\
             bilbo: path = \"{notes}\"\n\
             bilbo: kind = \"markdown\"\n"
        )
    );
    assert!(
        fs::symlink_metadata(&config)
            .expect("link")
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read_to_string(&managed).expect("managed"),
        "[[follow]]\npath = \"~/.claude/projects\"\nkind = \"session\"\n"
    );
}

fn payload(scratch: &Scratch) -> Vec<String> {
    let bytes = fs::read(scratch.dir.join("cache/bilbo/index/meta.json")).expect("meta.json");
    let text = String::from_utf8(bytes).expect("UTF-8");
    let key = text.find("\"payload\"").expect("a payload");
    let at = key + text[key..].find(":").expect("a colon");
    let at = at + text[at..].find('"').expect("the payload's quote") + 1;
    let end = at + text[at..].find('"').expect("the end of the payload");
    text[at..end]
        .split("\\n")
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn seq(lines: &[String]) -> u64 {
    lines
        .iter()
        .find_map(|line| line.strip_prefix("seq "))
        .expect("a seq line")
        .parse()
        .expect("a number")
}

#[test]
fn the_index_follows_a_refresh_over_a_session_that_grew() {
    let scratch = harness("index_follows");
    let bare = scratch.run(&["refresh"]);
    assert_eq!(bare.code, 0, "{}", bare.stderr);
    let lines = payload(&scratch);
    assert_eq!(lines.last().map(String::as_str), Some("failed -"));

    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(main_session(&scratch))
        .expect("open");
    file.write_all(b"{\"type\":\"user\",\"sessionId\":\"s\"}\n")
        .expect("grow");
    let bare = scratch.run(&["refresh"]);
    assert_eq!(bare.code, 0, "{}", bare.stderr);
    assert_eq!(bare.stderr, skipped_agy(&scratch));
    assert_eq!(first(&bare), counts(0, 1, 0, 3, 0));
    let grown = payload(&scratch);
    assert!(seq(&grown) > seq(&lines), "{grown:?}");
    assert_eq!(grown[..6], lines[..6], "the manifest stays");
    assert_eq!(grown.last().map(String::as_str), Some("failed -"));

    let reindexed = scratch.run(&["reindex"]);
    assert_eq!(reindexed.code, 0, "{}", reindexed.stderr);
    let rebuilt = payload(&scratch);
    assert_eq!(rebuilt[..6], lines[..6]);
    assert_eq!(rebuilt.last().map(String::as_str), Some("failed -"));
}

#[test]
fn a_refresh_that_finds_the_store_held_exits_0_at_once_asks_for_one_more_run_and_the_next_run_takes_it()
 {
    let scratch = harness("held");
    assert_eq!(scratch.run(&["refresh"]).code, 0);
    let state = scratch.dir.join("state/bilbo");
    let lock = fs::File::open(state.join("store.lock")).expect("the lock file");
    lock.lock().expect("hold the store");
    let writer = fs::File::open(state.join("store.writer")).expect("the writer's lock file");
    writer.lock().expect("as a writer does");
    let run = scratch.run(&["refresh"]);
    assert_eq!((run.code, run.stdout.as_str()), (0, ""));
    assert_eq!(
        run.stderr,
        format!(
            "{}bilbo: another bilbo is writing the store; requested another pass over the follows\n",
            skipped_agy(&scratch)
        )
    );
    assert_eq!(
        fs::metadata(state.join("store.again")).expect("flag").len(),
        1
    );
    writer.unlock().expect("release");
    lock.unlock().expect("release");
    let run = scratch.run(&["refresh"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stderr
            .lines()
            .any(|line| line.starts_with("bilbo: ran the follows again for another bilbo:")),
        "{}",
        run.stderr
    );
    assert_eq!(
        fs::metadata(state.join("store.again")).expect("flag").len(),
        0
    );
}

#[test]
fn follow_creates_a_config_file_that_is_missing() {
    let scratch = harness("follow_absent");
    scratch.write("a.md", "a\n");
    let notes = scratch.path("notes");
    let config = scratch.dir.join("home/.config/bilbo/config.toml");
    assert!(!config.exists());
    let run = scratch.run_without(&["remember", &notes, "--follow"], "BILBO_CONFIG");
    assert_eq!(run.code, 0, "{}", run.stderr);
    let home = scratch.path("home");
    assert_eq!(
        fs::read_to_string(&config).expect("the new config"),
        format!(
            "[[follow]]\npath = \"{home}/.claude/projects\"\nkind = \"session\"\n\n\
             [[follow]]\npath = \"{home}/.codex/sessions\"\nkind = \"session\"\n\n\
             [[follow]]\npath = \"{home}/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n\
             [[follow]]\npath = \"{notes}\"\nkind = \"markdown\"\n"
        )
    );
    assert!(
        scratch
            .dir
            .join("home/.config/bilbo/config.toml.lock")
            .exists()
    );
}

#[test]
fn follow_refuses_a_read_only_config_file_and_leaves_its_bytes() {
    let scratch = harness("follow_read_only");
    scratch.write("a.md", "a\n");
    let config = scratch.config("# mine\n");
    fs::set_permissions(&config, fs::Permissions::from_mode(0o400)).expect("read-only");
    let notes = scratch.path("notes");
    let run = scratch.run(&["remember", &notes, "--follow"]);
    assert_eq!(run.code, 2);
    assert_eq!(
        first(&run),
        counts(1, 0, 0, 0, 0),
        "the target is kept first"
    );
    assert!(
        run.stderr.starts_with(&format!(
            "bilbo: cannot save the follow in {config}: it is read-only; add these lines to it:\n"
        )),
        "{}",
        run.stderr
    );
    assert_eq!(fs::read_to_string(&config).expect("config"), "# mine\n");
    assert!(!scratch.dir.join("config/config.toml.lock").exists());
}

#[test]
fn follow_names_the_inline_table_when_a_read_only_or_linked_config_declares_follow_inline() {
    for (case, declared) in [
        ("empty", "follow = []\n"),
        (
            "populated",
            "# mine\nfollow = [{ path = \"/elsewhere\" }]\n\n[store]\ncompression = 3\n",
        ),
    ] {
        for linked in [false, true] {
            let scratch = harness(&format!("follow_inline_{case}_{linked}"));
            scratch.write("a.md", "a\n");
            let config = scratch.config(declared);
            let managed = scratch.dir.join("managed.toml");
            let (target, reason) = if linked {
                fs::write(&managed, declared).expect("the managed file");
                fs::remove_file(&config).expect("remove");
                symlink(&managed, &config).expect("link");
                (managed.clone(), "it is a symbolic link")
            } else {
                fs::set_permissions(&config, fs::Permissions::from_mode(0o400)).expect("read-only");
                (PathBuf::from(&config), "it is read-only")
            };
            let notes = scratch.path("notes");
            let run = scratch.run(&["remember", &notes, "--follow"]);
            assert_eq!(run.code, 2, "{case} linked={linked}: {}", run.stderr);
            assert_eq!(
                run.stderr,
                format!(
                    "bilbo: cannot save the follow in {config}: {reason}; add this table to its follow array:\n\
                     bilbo: {{ path = \"{notes}\", kind = \"markdown\" }}\n"
                ),
                "{case} linked={linked}"
            );
            assert_eq!(
                fs::read_to_string(&target).expect("the bytes"),
                declared,
                "{case} linked={linked}"
            );
            assert!(!scratch.dir.join("config/config.toml.lock").exists());
        }
    }
}

#[test]
fn follow_that_cannot_write_leaves_the_files_bytes_and_no_temporary_file() {
    let scratch = harness("follow_failed_write");
    scratch.write("a.md", "a\n");
    let config = scratch.config("# mine\n[store]\ncompression = 3");
    let folder = scratch.dir.join("config");
    fs::write(folder.join("config.toml.lock"), b"").expect("the lock a save leaves");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).expect("no new file in it");
    let notes = scratch.path("notes");
    let run = scratch.run(&["remember", &notes, "--follow"]);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).expect("restore");
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(
        run.stderr
            .contains(&format!("bilbo: cannot save the follow in {config}: ")),
        "{}",
        run.stderr
    );
    assert_eq!(
        fs::read_to_string(&config).expect("config"),
        "# mine\n[store]\ncompression = 3"
    );
    let mut names: Vec<String> = fs::read_dir(&folder)
        .expect("the folder")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(names, ["config.toml", "config.toml.lock"]);
}

fn put(scratch: &Scratch, name: &str, bytes: &[u8]) {
    let path = scratch.dir.join("home/.codex/sessions").join(name);
    fs::create_dir_all(path.parent().expect("a parent")).expect("folders");
    fs::write(path, bytes).expect("a rollout");
}

#[test]
fn a_session_whose_file_is_gone_stays_in_recall() {
    let scratch = harness("session_gone");
    put(&scratch, &format!("2026/11/07/{SECOND}.zst"), SECOND_PACKED);
    let run = scratch.run(&["refresh"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let before = scratch.run(&["recall", "--", "beans"]);
    assert_eq!(before.code, 0, "{}", before.stderr);
    let reference = before
        .stdout
        .lines()
        .find_map(|line| line.strip_prefix("=== "))
        .and_then(|header| header.split('\t').next())
        .expect("a hit")
        .to_owned();
    fs::remove_file(
        scratch
            .dir
            .join("home/.codex/sessions/2026/11/06")
            .join(ROLLOUT),
    )
    .expect("the harness removes the rollout");

    let run = scratch.run(&["refresh"]);
    assert_eq!(
        (run.code, run.stderr.as_str()),
        (0, skipped_agy(&scratch).as_str())
    );
    assert_eq!(first(&run), counts(0, 0, 0, 4, 0));
    assert_eq!(
        run.stdout.lines().nth(1),
        Some("records 0, raw bytes 0, stored bytes 0")
    );
    let after = scratch.run(&["recall", "--", "beans"]);
    assert_eq!(after.code, 0, "{}", after.stderr);
    let found = after
        .stdout
        .lines()
        .find_map(|line| line.strip_prefix("=== "))
        .and_then(|header| header.split('\t').next())
        .expect("a hit");
    assert_eq!(found, reference);
}

#[test]
fn a_sessions_folder_with_plain_and_packed_rollouts_keeps_each_once() {
    let scratch = harness("packed_each_once");
    let sessions = scratch.path("home/.codex/sessions");
    fs::remove_dir_all(&sessions).expect("only the test's rollouts");
    put(&scratch, &format!("2026/11/06/{ROLLOUT}"), CODEX);
    put(&scratch, &format!("2026/11/07/{SECOND}.zst"), SECOND_PACKED);
    let run = scratch.run(&["remember", &sessions]);
    assert_eq!(
        (run.code, first(&run)),
        (0, counts(2, 0, 0, 0, 0).as_str()),
        "{}",
        run.stderr
    );
    let run = scratch.run(&["remember", &sessions]);
    assert_eq!((run.code, first(&run)), (0, counts(0, 0, 0, 2, 0).as_str()));
}

#[test]
fn a_packed_rollout_that_replaces_a_plain_one_stays_the_same_entry() {
    let scratch = harness("packed_replaces_plain");
    let sessions = scratch.path("home/.codex/sessions");
    let plain = scratch
        .dir
        .join("home/.codex/sessions/2026/11/06")
        .join(ROLLOUT);
    let run = scratch.run(&["remember", &sessions]);
    assert_eq!(first(&run), counts(1, 0, 0, 0, 0));
    fs::remove_file(&plain).expect("Codex removes the plain file");
    put(&scratch, &format!("2026/11/06/{ROLLOUT}.zst"), CODEX_PACKED);
    let run = scratch.run(&["remember", &sessions]);
    assert_eq!((run.code, first(&run)), (0, counts(0, 0, 0, 1, 0).as_str()));
    assert!(
        run.stdout
            .lines()
            .nth(1)
            .is_some_and(|line| line.starts_with("records 0,")),
        "{}",
        run.stdout
    );
    let read = scratch.run(&["read", ROLLOUT_ID]);
    assert_eq!(read.code, 0, "{}", read.stderr);
    let label = read
        .stdout
        .lines()
        .find_map(|line| line.strip_prefix("label: "))
        .expect("a label");
    assert!(label.ends_with(".jsonl (capture)"), "{label}");
    assert!(
        read.stdout.lines().any(|line| line == "generation: 1"),
        "{}",
        read.stdout
    );
}

const AGY_P: &str = "3f9d2c1a-6b7e-4f50-8a21-9c4d5e6f7a8b";
const AGY_C: &str = "1a7c0e5d-2b3f-4c68-9d70-1e2f3a4b5c6d";
const AGY_CONVERSATION: &str =
    include_str!("../../../libs/entries/rust/fixtures/session/agy-conversation.jsonl");
const AGY_DIGEST: &str = "digest.markdown.floor = 0\ndigest.session.floor = 0\ndigest.note.floor = 0\ndigest.session.old_after = \"36500d\"\ndigest.session.subagents = false\ndigest.session.parts = false\ndigest.note.width = 300\ndigest.summary.enabled = true\ndigest.markdown.most = 6\ndigest.session.most = 6\ndigest.note.most = 6\n";

fn write_brain(dir: &Path) {
    let brain = dir.join("home/.gemini/antigravity-cli/brain");
    for (path, bytes) in [
        (
            brain.join(format!(
                "{AGY_P}/.system_generated/logs/transcript_full.jsonl"
            )),
            AGY_CONVERSATION.as_bytes(),
        ),
        (
            brain.join(format!(
                "{AGY_C}/.system_generated/logs/transcript_full.jsonl"
            )),
            include_bytes!("../../../libs/entries/rust/fixtures/session/agy-subagent.jsonl"),
        ),
        (
            brain.join(format!("{AGY_P}/.system_generated/subagents/{AGY_C}.json")),
            include_bytes!("../../../libs/entries/rust/fixtures/session/agy-subagent.json"),
        ),
    ] {
        fs::create_dir_all(path.parent().expect("a parent")).expect("folders");
        fs::write(path, bytes).expect("a fixture");
    }
}

#[test]
fn an_agy_brain_folder_is_kept_read_recalled_and_digested() {
    let scratch = Scratch::new("agy_end_to_end");
    write_brain(&scratch.dir);
    scratch.config(&super::scratch::closed(&format!(
        "{AGY_DIGEST}\n[[follow]]\npath = \"~/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n"
    )));
    let run = scratch.run(&["refresh"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(first(&run), counts(2, 0, 0, 0, 0));
    let parent = scratch.run(&["read", AGY_P]);
    assert_eq!(parent.code, 0, "{}", parent.stderr);
    assert!(
        parent.stdout.contains("\nkind: session\n"),
        "{}",
        parent.stdout
    );
    let child = scratch.run(&["read", AGY_C]);
    assert_eq!(child.code, 0, "{}", child.stderr);
    assert!(
        child
            .stdout
            .lines()
            .any(|line| line.starts_with("label: bilbo:")),
        "{}",
        child.stdout
    );
    let found = scratch.run(&["recall", "bark mulch"]);
    assert_eq!(found.code, 0, "{}", found.stderr);
    let (reference, lines) = first(&found)
        .strip_prefix("=== ")
        .and_then(|header| header.split_once('\t'))
        .expect("a hit's header with its tab");
    let lines: usize = lines
        .split(' ')
        .next()
        .and_then(|count| count.parse().ok())
        .expect("a line count");
    assert!(lines > 0, "{}", found.stdout);
    let reference = reference.to_owned();
    let read = scratch.run(&["read", &reference]);
    assert_eq!(read.code, 0, "{}", read.stderr);
    let prompt = br#"{"session_id":"11111111-2222-4333-8444-555555555555","prompt":"bark mulch bags shed north bed"}"#;
    let listed = scratch.run_with_input(&["digest"], prompt);
    assert_eq!(listed.code, 0, "{}", listed.stderr);
    assert!(
        first(&listed).starts_with("sessions: 1 may bear on this prompt"),
        "{}",
        listed.stdout
    );
    let step = format!("{}\n", AGY_CONVERSATION.lines().next().expect("a record"));
    fs::write(scratch.dir.join("transcript.jsonl"), &step).expect("a transcript");
    let input = serde_json::json!({
        "conversationId": AGY_P,
        "transcriptPath": scratch.path("transcript.jsonl"),
        "invocationNum": 0,
    })
    .to_string();
    let own = scratch.run_with_input(&["digest", "--agy"], input.as_bytes());
    assert_eq!(
        (own.code, own.stdout.as_str(), own.stderr.as_str()),
        (0, "", "")
    );
    let scoped = scratch.run(&["recall", "--in", "brain", "bark mulch"]);
    assert_eq!(scoped.code, 0, "{}", scoped.stderr);
    assert!(
        scoped
            .stderr
            .lines()
            .any(|line| line.starts_with("bilbo: --in kept 2 entries")),
        "{}",
        scoped.stderr
    );
}
