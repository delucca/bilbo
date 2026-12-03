use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Value, json};

const TEN: [&str; 10] = [
    ".agents/plugins/marketplace.json",
    ".claude-plugin/marketplace.json",
    "plugins/bilbo/.antigravity-plugin/plugin.json",
    "plugins/bilbo/.claude-plugin/plugin.json",
    "plugins/bilbo/.codex-plugin/plugin.json",
    "plugins/bilbo/hooks.json",
    "plugins/bilbo/hooks/hooks.json",
    "plugins/bilbo/skills/note/SKILL.md",
    "plugins/bilbo/skills/recall/SKILL.md",
    "plugins/bilbo/skills/reference/SKILL.md",
];

#[expect(
    clippy::disallowed_methods,
    reason = "Bazel names the plugin's anchor file through PLUGIN_ANCHOR"
)]
fn root() -> PathBuf {
    match std::env::var("PLUGIN_ANCHOR") {
        Ok(anchor) => {
            let runfiles = runfiles::Runfiles::create().expect("runfiles");
            let anchor = runfiles
                .rlocation(anchor)
                .expect("the anchor is in the runfiles");
            anchor
                .parent()
                .and_then(Path::parent)
                .expect("the repo's root")
                .to_path_buf()
        }
        Err(_) => Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
    }
}

fn read(name: &str) -> String {
    let path = root().join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn json(name: &str) -> Value {
    serde_json::from_str(&read(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn walk(base: &Path, dir: &Path, found: &mut BTreeSet<String>, folders: &mut BTreeSet<String>) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|error| panic!("cannot read {}: {error}", dir.display()));
    folders.insert(
        dir.strip_prefix(base)
            .expect("under the root")
            .to_string_lossy()
            .into_owned(),
    );
    for entry in entries {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            walk(base, &path, found, folders);
        } else {
            let name = path.strip_prefix(base).expect("under the root");
            found.insert(name.to_string_lossy().into_owned());
        }
    }
}

const SKILLS: [(&str, &str); 3] = [
    ("note", "plugins/bilbo/skills/note/SKILL.md"),
    ("recall", "plugins/bilbo/skills/recall/SKILL.md"),
    ("reference", "plugins/bilbo/skills/reference/SKILL.md"),
];

fn frontmatter(text: &str) -> Vec<(String, String)> {
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("---"));
    lines
        .take_while(|line| *line != "---")
        .map(|line| {
            let (key, value) = line.split_once(": ").expect("key: value");
            (key.to_owned(), value.to_owned())
        })
        .collect()
}

#[test]
fn the_plugin_holds_its_files_and_no_other() {
    let base = root();
    let mut found = BTreeSet::new();
    let mut folders = BTreeSet::new();
    for folder in ["plugins", ".claude-plugin", ".agents/plugins"] {
        walk(&base, &base.join(folder), &mut found, &mut folders);
    }
    assert_eq!(found, TEN.iter().map(|name| (*name).to_owned()).collect());
    let standing: BTreeSet<String> = TEN
        .iter()
        .flat_map(|name| Path::new(name).ancestors().skip(1))
        .map(|folder| folder.to_string_lossy().into_owned())
        .filter(|folder| !folder.is_empty() && folder != ".agents")
        .collect();
    assert_eq!(folders, standing);
    let mut skills = BTreeSet::new();
    walk(
        &base,
        &base.join("plugins/bilbo/skills"),
        &mut skills,
        &mut BTreeSet::new(),
    );
    let folders: BTreeSet<&str> = skills
        .iter()
        .map(|name| name.split('/').nth(3).expect("a skill's folder"))
        .collect();
    assert_eq!(folders, BTreeSet::from(["note", "recall", "reference"]));
}

#[test]
fn both_marketplaces_name_bilbo_and_point_at_the_plugin() {
    let claude = json(".claude-plugin/marketplace.json");
    assert_eq!(claude["name"], "bilbo");
    assert_eq!(claude["plugins"].as_array().map(Vec::len), Some(1));
    assert_eq!(claude["plugins"][0]["name"], "bilbo");
    assert_eq!(claude["plugins"][0]["source"], "./plugins/bilbo");
    let codex = json(".agents/plugins/marketplace.json");
    assert_eq!(codex["name"], "bilbo");
    assert_eq!(codex["plugins"].as_array().map(Vec::len), Some(1));
    assert_eq!(codex["plugins"][0]["name"], "bilbo");
    assert_eq!(codex["plugins"][0]["source"]["path"], "./plugins/bilbo");
}

#[test]
fn claudes_manifests_set_no_version_and_codexs_sets_bilbos() {
    fn names_a_version(value: &Value) -> bool {
        match value {
            Value::Object(map) => map.contains_key("version") || map.values().any(names_a_version),
            Value::Array(items) => items.iter().any(names_a_version),
            _ => false,
        }
    }
    for name in [
        ".claude-plugin/marketplace.json",
        "plugins/bilbo/.claude-plugin/plugin.json",
        "plugins/bilbo/.antigravity-plugin/plugin.json",
    ] {
        assert!(!names_a_version(&json(name)), "{name}");
    }
    assert_eq!(
        json("plugins/bilbo/.codex-plugin/plugin.json")["version"],
        env!("CARGO_PKG_VERSION")
    );
}

#[test]
fn the_descriptions_agree() {
    let marketplace = json(".claude-plugin/marketplace.json");
    let mut found = vec![marketplace["plugins"][0]["description"].clone()];
    for name in [
        "plugins/bilbo/.claude-plugin/plugin.json",
        "plugins/bilbo/.codex-plugin/plugin.json",
        "plugins/bilbo/.antigravity-plugin/plugin.json",
    ] {
        found.push(json(name)["description"].clone());
    }
    assert!(found[0].as_str().is_some_and(|text| !text.is_empty()));
    assert!(found.iter().all(|text| *text == found[0]), "{found:?}");
}

#[test]
fn a_skills_frontmatter_holds_the_four_keys_in_order_and_its_folders_name() {
    for (folder, name) in SKILLS {
        let keys: Vec<(String, String)> = frontmatter(&read(name));
        assert_eq!(
            keys.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>(),
            ["name", "description", "license", "allowed-tools"],
            "{name}"
        );
        assert_eq!(keys[0].1, folder, "{name}");
    }
}

#[test]
fn a_description_is_one_line_of_at_most_1024_characters() {
    for (_, name) in SKILLS {
        let text = read(name);
        let description = frontmatter(&text)
            .into_iter()
            .find(|(key, _)| key == "description")
            .map(|(_, value)| value)
            .expect("a description");
        assert!(!description.is_empty() && !description.contains('\n'));
        assert!(description.chars().count() <= 1024, "{name}");
    }
}

fn entries(text: &str) -> Vec<String> {
    frontmatter(text)
        .into_iter()
        .find(|(key, _)| key == "allowed-tools")
        .map(|(_, value)| value)
        .expect("allowed-tools")
        .split(", ")
        .filter_map(|entry| entry.strip_prefix("Bash(")?.strip_suffix(')'))
        .map(str::to_owned)
        .collect()
}

fn covers(entries: &[String], command: &str) -> bool {
    entries.iter().any(|entry| {
        if let Some(prefix) = entry.strip_suffix(" *") {
            command.starts_with(&format!("{prefix} "))
        } else if let Some(prefix) = entry.strip_suffix('*') {
            command.starts_with(prefix)
        } else {
            command == entry
        }
    })
}

fn commands(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut closing = false;
    let mut draft = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if draft {
            draft = trimmed != "EOF";
            continue;
        }
        let numbered = trimmed
            .split_once(". ")
            .filter(|(number, _)| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
            .map_or(trimmed, |(_, rest)| rest);
        if !closing && numbered == "```bash" {
            closing = true;
        } else if closing && trimmed == "```" {
            closing = false;
        } else if closing && !trimmed.is_empty() {
            draft = trimmed.ends_with("<<'EOF'");
            found.push(trimmed.to_owned());
        }
    }
    found
}

#[test]
fn every_command_a_skill_runs_is_allowed_or_left_to_the_person() {
    for (_, name) in SKILLS {
        let text = read(name);
        let allowed = entries(&text);
        let found = commands(&text);
        assert!(!found.is_empty(), "{name}");
        if name.contains("/note/") {
            assert!(found.iter().any(|command| command.starts_with("rm ")));
            assert!(
                found
                    .iter()
                    .any(|command| command.starts_with("bilbo forget "))
            );
        }
        for command in found {
            assert!(
                !command.contains(';') && !command.contains('&') && !command.contains('|'),
                "{name}: {command}"
            );
            let left = command.starts_with("rm ") || command.starts_with("bilbo forget ");
            if left {
                assert!(!covers(&allowed, &command), "{name}: {command}");
            } else {
                assert!(covers(&allowed, &command), "{name}: {command}");
            }
        }
        for left in ["rm x", "mv x y", "bilbo forget x"] {
            assert!(!covers(&allowed, left), "{name}: {left}");
        }
        if name.contains("/reference/") {
            for write in [
                "bilbo tag x --add y",
                "bilbo tag 01JC5Q3V7XKM4P8R2T6W9YB0DG --remove y",
            ] {
                assert!(!covers(&allowed, write), "{name}: {write}");
            }
        }
    }
}

fn hook_files() -> (Value, Value) {
    (
        json("plugins/bilbo/hooks/hooks.json"),
        json("plugins/bilbo/hooks.json"),
    )
}

const COMPACT: &str = "command -v bilbo >/dev/null 2>&1 || exit 0; echo 'Context was compacted. If this session settled something later sessions should know, such as a decision, a gotcha or a plan, save it with the bilbo note skill once the current task allows.'";

#[test]
fn the_hooks_file_holds_the_two_events_and_their_commands() {
    assert_eq!(
        hook_files().0,
        json!({
            "hooks": {
                "UserPromptSubmit": [{
                    "hooks": [{
                        "type": "command",
                        "command": "command -v bilbo >/dev/null 2>&1 || exit 0; bilbo digest; exit 0",
                        "timeout": 10
                    }]
                }],
                "SessionStart": [{
                    "matcher": "compact",
                    "hooks": [{
                        "type": "command",
                        "command": COMPACT,
                        "timeout": 10
                    }]
                }]
            }
        })
    );
}

#[test]
fn agys_hooks_file_runs_the_digest_before_each_model_call() {
    assert_eq!(
        hook_files().1,
        json!({
            "bilbo-digest": {
                "PreInvocation": [{
                    "type": "command",
                    "command": "command -v bilbo >/dev/null 2>&1 || exit 0; bilbo digest --agy; exit 0",
                    "timeout": 10
                }]
            }
        })
    );
}

fn prompt_hooks() -> [(String, &'static str); 2] {
    let (shared, agy) = hook_files();
    [
        (
            shared["hooks"]["UserPromptSubmit"][0]["hooks"][0]["command"]
                .as_str()
                .expect("a command")
                .to_owned(),
            "digest",
        ),
        (
            agy["bilbo-digest"]["PreInvocation"][0]["command"]
                .as_str()
                .expect("a command")
                .to_owned(),
            "digest --agy",
        ),
    ]
}

fn compact_hook() -> String {
    hook_files().0["hooks"]["SessionStart"][0]["hooks"][0]["command"]
        .as_str()
        .expect("a command")
        .to_owned()
}

static NEXT: AtomicU32 = AtomicU32::new(0);

struct Folder(PathBuf);

impl std::ops::Deref for Folder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch() -> Folder {
    loop {
        let dir = std::env::temp_dir().join(format!(
            "bilbo-plugin-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        match fs::create_dir(&dir) {
            Ok(()) => return Folder(dir),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => panic!("{}: {error}", dir.display()),
        }
    }
}

struct Ran {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn run_hook(command: &str, path: &Path) -> Ran {
    let done = Command::new("/bin/sh")
        .arg("-c")
        .arg(command)
        .env_clear()
        .env("PATH", path)
        .output()
        .expect("sh runs");
    Ran {
        code: done.status.code(),
        stdout: String::from_utf8_lossy(&done.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&done.stderr).into_owned(),
    }
}

fn stand_in(dir: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("bilbo");
    fs::write(&path, format!("#!/bin/sh\n{body}")).expect("a stand-in");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("executable");
}

#[test]
fn a_prompt_hook_is_silent_and_exits_0_without_bilbo() {
    let empty = scratch();
    for (command, _) in prompt_hooks() {
        let ran = run_hook(&command, &empty);
        assert_eq!(
            (ran.code, ran.stdout.as_str(), ran.stderr.as_str()),
            (Some(0), "", ""),
            "{command}"
        );
    }
}

#[test]
fn a_prompt_hook_exits_0_when_bilbo_exits_2() {
    for (command, asked) in prompt_hooks() {
        let dir = scratch();
        let log = dir.join("calls");
        stand_in(
            &dir,
            &format!(
                "echo \"$*\" >> '{}'\necho blocked >&2\nexit 2\n",
                log.display()
            ),
        );
        let ran = run_hook(&command, &dir);
        assert_eq!((ran.code, ran.stdout.as_str()), (Some(0), ""), "{command}");
        assert_eq!(
            fs::read_to_string(&log).expect("a call"),
            format!("{asked}\n")
        );
    }
}

#[test]
fn the_compact_hook_is_silent_without_bilbo_and_never_runs_it() {
    let command = compact_hook();
    let empty = scratch();
    let ran = run_hook(&command, &empty);
    assert_eq!(
        (ran.code, ran.stdout.as_str(), ran.stderr.as_str()),
        (Some(0), "", "")
    );
    let dir = scratch();
    let mark = dir.join("mark");
    stand_in(&dir, &format!("echo ran > '{}'\n", mark.display()));
    let ran = run_hook(&command, &dir);
    assert_eq!(ran.code, Some(0));
    assert!(
        ran.stdout.starts_with("Context was compacted."),
        "{}",
        ran.stdout
    );
    assert!(ran.stdout.contains("bilbo note skill"));
    assert_eq!(ran.stdout.lines().count(), 1);
    assert!(!mark.exists());
}

#[test]
fn no_manifest_names_the_hooks() {
    for name in [
        "plugins/bilbo/.claude-plugin/plugin.json",
        "plugins/bilbo/.codex-plugin/plugin.json",
        "plugins/bilbo/.antigravity-plugin/plugin.json",
    ] {
        assert!(json(name).get("hooks").is_none(), "{name}");
    }
}

fn allowed(text: &str) -> Vec<String> {
    frontmatter(text)
        .into_iter()
        .find(|(key, _)| key == "allowed-tools")
        .map(|(_, value)| value)
        .expect("allowed-tools")
        .split(", ")
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_skills_allowed_tools_are_the_ones_the_plan_lists() {
    assert_eq!(
        allowed(&read("plugins/bilbo/skills/recall/SKILL.md")),
        ["Bash(bilbo recall *)", "Bash(bilbo read *)"]
    );
    assert_eq!(
        allowed(&read("plugins/bilbo/skills/note/SKILL.md")),
        [
            "Bash(bilbo config setup.notes)",
            "Bash(bilbo config follow)",
            "Bash(bilbo remember *)",
            "Bash(bilbo recall *)",
            "Bash(bilbo read *)",
            "Bash(realpath *)",
            "Bash(ls *)",
            "Bash(mv -n *)",
            "Read",
            "Write",
            "Edit"
        ]
    );
    assert_eq!(
        allowed(&read("plugins/bilbo/skills/reference/SKILL.md")),
        [
            "Bash(bilbo tag)",
            "Bash(bilbo tag tag*)",
            "Bash(bilbo recall *)",
            "Bash(bilbo read *)",
            "Bash(bilbo cite *)"
        ]
    );
}

#[test]
fn the_skills_name_the_commands_and_lines_bilbo_has() {
    let recall = read("plugins/bilbo/skills/recall/SKILL.md");
    assert_eq!(
        commands(&recall),
        [
            "bilbo recall -- '<words of the topic>'",
            "bilbo recall --in='<value>' -- '<words of the topic>'",
            "bilbo read '<ref>'",
            "bilbo read '<id>#g<n>:r<k>' --budget <that number>",
            "bilbo read '<the ref up to its #>'",
            "bilbo read '<a source of the note's first line>'",
            "bilbo recall --page 2 -- '<words of the topic>'",
        ]
    );
    for text in [
        "nothing matched",
        "nothing on page <n>: the list ended on page <m>",
        "nothing is kept yet; …",
        "no store at <root>",
        "another bilbo is writing the store",
        "the query was not logged: …",
        "--in '<value>' names no entry",
        "--in '<value>' ends the id of <n> entries: …; give one id in full",
        "the index is behind the store by <n> entries",
        "the index cannot be compared with the store's catalog",
        "--in may name fewer entries than it should",
        "left out <n> hits the store no longer gives as indexed",
        "more: ",
    ] {
        assert!(recall.contains(&format!("`{text}`")), "recall: {text}");
    }
    let note = read("plugins/bilbo/skills/note/SKILL.md");
    assert!(
        note.contains("`bilbo: nothing is kept yet; …`")
            && note.contains("`bilbo: no store at <root>`"),
        "note: the two lines of a store that keeps nothing"
    );
    assert_eq!(
        commands(&note),
        [
            "bilbo config setup.notes",
            "bilbo config follow",
            "bilbo remember '<their folder>' --kind markdown --follow",
            "realpath '<the notes folder>'",
            "bilbo recall --in='<folder>' --kind markdown -- '<words of the subject>'",
            "bilbo read '<that part>'",
            "bilbo recall --page 2 --in='<folder>' --kind markdown -- '<words of the subject>'",
            "ls -R '<folder>'",
            "bilbo remember '<folder>' --kind markdown",
            "realpath '<path>'",
            "bilbo remember '<path>'",
            "bilbo remember '<path>'",
            "bilbo read '<id>'",
            "realpath '<that folder>'",
            "mv -n '<old path>' '<new path>'",
            "bilbo remember '<new path>'",
            "bilbo read '<id>'",
            "rm '<path>'",
            "bilbo forget '<id>'",
            "bilbo read '<id>'",
            "bilbo remember '<its path>'",
            "bilbo recall --in='<its path>' --kind markdown -- '<words of the file's title>'",
            "bilbo remember '<path>'",
        ]
    );
    for text in [
        "bilbo setup",
        "kind = \"markdown\"",
        "bilbo forget '<its id>'",
        "bilbo: the query was not logged: …",
    ] {
        assert!(note.contains(&format!("`{text}`")), "note: {text}");
    }
    let reference = read("plugins/bilbo/skills/reference/SKILL.md");
    assert_eq!(
        commands(&reference),
        [
            "bilbo tag",
            "bilbo tag tag:<corpus>",
            "bilbo read '<the guide's id>'",
            "bilbo read '<the guide's id>#r1-<n>'",
            "bilbo read '<id>'",
            "bilbo read '<id>#r1-<n>'",
            "bilbo read '<ref>' --budget 2000",
            "bilbo recall --budget 1500 --in=tag:<corpus> -- '<words>'",
            "bilbo read '<the ref up to its #>'",
            "bilbo read '<the ref up to its #>#r<a>-<b>'",
            "bilbo cite - <<'EOF'",
        ]
    );
    for text in [
        "no store at <root>",
        "another bilbo is writing the store",
        "tag:<name> names no entry",
        "--in '<value>' names no entry",
        "nothing matched",
        "the query was not logged: …",
        "end: …",
        "more: bilbo read <ref>",
        "cut: ",
        "checked <n>, ok <n>, elsewhere <n>, failed <n>",
        "ok",
        "elsewhere",
        "too short",
        "not found",
        "not a locator",
        "outside the entry",
        "not an id",
        "no entry",
        "several entries",
        "unread kind",
    ] {
        assert!(
            reference.contains(&format!("`{text}`")),
            "reference: {text}"
        );
    }
    assert!(reference.contains("bilbo:<id>#r<a>-<b> \"<quote>\""));
}

#[test]
fn the_note_skill_finds_one_notes_folder_or_stops() {
    let note = read("plugins/bilbo/skills/note/SKILL.md");
    let at = |text: &str| {
        note.find(text)
            .unwrap_or_else(|| panic!("the skill holds {text:?}"))
    };
    let order = [
        "```bash\n   bilbo config setup.notes\n   ```",
        "```bash\n   bilbo config follow\n   ```",
        "- The first command printed an empty line: there is no notes folder.",
        "- A followed Markdown folder resolves to the path the first command's path resolves to:",
        "- No followed Markdown folder does, and the follows hold exactly one `path` whose `kind` is `markdown`, counted also when it does not resolve:",
        "- No Markdown folder is followed: the machine was not set up.",
        "- Anything else: stop, and say that you cannot tell where notes go",
        "Then resolve the notes folder's path once:",
    ];
    let places: Vec<usize> = order.iter().map(|text| at(text)).collect();
    assert!(
        places.windows(2).all(|pair| pair[0] < pair[1]),
        "{places:?}"
    );
    let within = |text: &str, from: &str, to: &str| {
        let (start, end) = (at(from), at(to));
        let found = at(text);
        assert!(start < found && found < end, "{text}");
    };
    within(
        "A hit whose file stands under one of the paths kept in step 1, a folder of the person's own inside <folder>, is no note of this folder either: pass it over the same way.",
        "3. **Find a note on the subject.**",
        "4. **A new note.**",
    );
    within(
        "First resolve the file's path, and for a move its new path too: when either stands under one of the paths kept in step 1, touch nothing, say that the file is in a folder of the person's own, which this skill only reads, and stop.",
        "## Before it touches a file",
        "1. **The entry.**",
    );
    assert!(note.contains(
        "One that holds the notes folder is the person's own only outside the notes folder"
    ));
    assert!(!note.contains("exactly one Markdown folder is followed"));
    assert!(!note.contains("With several, ask which."));
    let tools = allowed(&note);
    assert_eq!(
        tools[..2],
        [
            "Bash(bilbo config setup.notes)",
            "Bash(bilbo config follow)"
        ]
    );
    assert!(!tools.contains(&"Bash(bilbo config)".to_owned()));
}

#[test]
fn the_note_skill_tells_a_free_name_by_a_look_whose_answer_shows() {
    let note = read("plugins/bilbo/skills/note/SKILL.md");
    let start = note.find("4. **A new note.**").expect("step 4");
    let end = note.find("5. **An update.**").expect("step 5");
    let step = &note[start..end];
    let at = |text: &str| {
        step.find(text)
            .unwrap_or_else(|| panic!("step 4 holds {text:?}"))
    };
    let free = at("The name is free only when Read answers that no file is there.");
    let write = at("2. Write the file with Write");
    let block = at("```bash\n      realpath '<path>'\n      ```");
    let keep = at("3. Keep it");
    let prints = at("It prints `<path>` again, byte for byte.");
    assert!(free < write && write < block && block < prints && prints < keep);
    assert!(!step.contains("test -e"));
    assert!(!step.contains("test -L"));
    let link = at("`realpath '<path>'`. When it prints a path other than `<path>`");
    let unread = at("Read nothing there");
    let reads = at("read `<path>` with Read");
    assert!(link < unread && unread < reads && reads < free);
    let refused = at("When the session refused `realpath`, you cannot tell a link at the name");
    assert!(link < refused && refused < free);
    assert!(!step[..link].contains("Read"));
}

#[test]
fn the_note_skill_takes_a_folder_for_empty_only_when_bilbo_saw_all_of_it() {
    let note = read("plugins/bilbo/skills/note/SKILL.md");
    let start = note
        .find("3. **Find a note on the subject.**")
        .expect("step 3");
    let end = note.find("4. **A new note.**").expect("step 4");
    let step = &note[start..end];
    let block = step
        .find("bilbo remember '<folder>' --kind markdown\n   ```")
        .expect("the remember block");
    let after = &step[block..];
    let close = after.find("**With the note,**").expect("the way on");
    let items = &after[..close];
    let first = items
        .find(
            "- `refused 0` and the line `nothing to keep: markdown claims no file under <folder>`",
        )
        .expect("the first item");
    let second = items
        .find("- `refused 0` and no such line")
        .expect("the second item");
    let third = items.find("- Any other count").expect("the third item");
    let fourth = items
        .find("- No such first line: bilbo did not say what it saw")
        .expect("the fourth item");
    assert!(first < second && second < third && third < fourth);
    assert!(step.contains("(`Permission denied`)"));
    assert!(!step.contains("bilbo now keeps every note"));
    assert!(items[first..second].contains("Do not search again"));
    assert!(items[third..].contains("you do not know that there is none"));
    let said = "nothing to keep: markdown claims no file under <folder>";
    assert_eq!(step.matches(said).count(), 1);
    assert!(items[first..second].contains(said));
}

#[test]
fn the_note_skill_asks_no_look_whose_answer_does_not_show() {
    let note = read("plugins/bilbo/skills/note/SKILL.md");
    for test in ["test -e", "test -f", "test -L"] {
        assert!(!note.contains(test), "the skill asks {test:?}");
    }
    let part = |from: &str, to: &str| {
        let start = note.find(from).unwrap_or_else(|| panic!("{from:?}"));
        let end = start + note[start..].find(to).unwrap_or_else(|| panic!("{to:?}"));
        &note[start..end]
    };
    let rename = part("6. **A rename.**", "7. **A delete.**");
    let link = rename
        .find("`realpath '<new path>'`. When it prints a path other than `<new path>`")
        .expect("the rename's link look");
    let unread = rename.find("read nothing there").expect("the stop unread");
    let free = rename
        .find("read `<new path>` with Read, and go on only when it answers that no file is there")
        .expect("the rename's free name");
    let moved = rename.find("mv -n '<old path>'").expect("the move");
    let seen = rename
        .find("Read answers that no file is at `<old path>`; `realpath '<new path>'` prints `<new path>` again, byte for byte; and Read shows the note's text at `<new path>`")
        .expect("the rename's three looks");
    assert!(link < unread && unread < free && free < moved && moved < seen);
    let refused = rename
        .find("When a look is refused, you do not know what the move did")
        .expect("the rename's refused look");
    assert!(seen < refused);
    let stopped = rename
        .find("When the session refused `realpath`, stop the rename, and read nothing there.")
        .expect("the rename's refused realpath");
    assert!(free < stopped && stopped < moved);
    let delete = part("7. **A delete.**", "8. **A note with no file.**");
    let rm = delete.find("rm '<path>'").expect("the rm");
    let gone = delete
        .find("say that the file was not removed")
        .expect("the delete's stop");
    let refused = delete
        .find("When the read is refused, you do not know whether the file is gone")
        .expect("the delete's refused read");
    assert!(rm < gone && gone < refused);
    assert!(!delete.contains("or Read does not answer that no file is at"));
    for (name, text, operand, instruction) in [
        (
            "From a file to its entry",
            part("## From a file to its entry", "## Before it touches a file"),
            "realpath '<its path>'",
            "read it with Read",
        ),
        (
            "the second check",
            part(
                "2. **The path is a file.**",
                "3. **The path is the label's.**",
            ),
            "realpath '<path>'",
            "then Read shows",
        ),
    ] {
        let link = text.find(operand).expect(name);
        let read = text.find("Read").expect(name);
        let reading = text.find(instruction).expect(name);
        assert!(
            link < read && link < reading,
            "{name}: the link is asked before any read"
        );
    }
    let entry = part("## From a file to its entry", "## Before it touches a file");
    let refused = entry
        .find("A read that is refused is no answer")
        .expect("the refused read");
    let passed = entry
        .find("A file that fails one of them")
        .expect("the file passed over");
    assert!(refused < passed);
    let unknown = entry
        .find("When the session refused `realpath`, you do not know: do not pass the file over")
        .expect("the refused link look");
    assert!(unknown < passed);
    let place = part("## Before a write in place", "## After every keep");
    let count = place.find("`ls -ld '<path>'`").expect("the count");
    let refused = place
        .find("When the session refuses `ls` there")
        .expect("the refused look");
    let stop = place.find("write nothing into the file").expect("the stop");
    assert!(count < refused && refused < stop);
}

#[test]
fn the_flakes_setup_variables_are_the_setup_keys() {
    let flake = fs::read_to_string(root().join("flake.nix")).expect("the flake");
    let list = flake
        .split("setupVariables = [")
        .nth(1)
        .and_then(|rest| rest.split("];").next())
        .expect("the flake's list of setup variables");
    let named: BTreeSet<String> = list
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect();
    let keys: BTreeSet<String> =
        bilbo_cli::console::settings::keys(&bilbo_cli::kind_keys(), &bilbo_cli::provider_keys())
            .into_iter()
            .filter(|about| about.name.starts_with("setup."))
            .filter_map(|about| about.variable.map(str::to_owned))
            .collect();
    assert!(!keys.is_empty());
    assert_eq!(
        named, keys,
        "the flake's setupVariables and the CLI's setup keys"
    );
}
