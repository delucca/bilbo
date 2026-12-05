use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use bilbo_cli::setup::carried::{FILES, clear, id, place};
use bilbo_store::layout::Layout;

static COUNTER: AtomicU32 = AtomicU32::new(0);

#[expect(
    clippy::disallowed_methods,
    reason = "Bazel gives each test its scratch folder in TEST_TMPDIR"
)]
fn scratch_dir(test: &str) -> PathBuf {
    let base = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    base.canonicalize()
        .expect("canonical scratch base")
        .join(format!(
            "{test}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ))
}

struct Disk {
    base: PathBuf,
    layout: Layout,
    state: PathBuf,
}

impl Drop for Disk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn disk(test: &str) -> Disk {
    let base = scratch_dir(test);
    fs::create_dir(&base).expect("scratch");
    let state = base.join("state");
    let layout = Layout {
        root: base.join("store"),
        state: state.clone(),
        cache: base.join("cache"),
    };
    Disk {
        base,
        layout,
        state,
    }
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).expect("metadata").mode() & 0o7777
}

fn names(folder: &Path) -> BTreeSet<String> {
    fs::read_dir(folder)
        .expect("a folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

fn real(disk: &Disk) -> PathBuf {
    fs::canonicalize(&disk.state).expect("the state folder was made")
}

#[test]
fn place_writes_the_tree_with_its_modes() {
    let disk = disk("modes");
    let target = place(&disk.layout, "claude").expect("placed");
    assert_eq!(target, real(&disk).join("plugin/claude").join(id()));
    for (name, text) in FILES {
        let path = target.join(name);
        assert_eq!(fs::read_to_string(&path).expect("a file"), text);
        assert_eq!(mode(&path), 0o644, "{name}");
    }
    assert_eq!(mode(&target), 0o755);
    assert_eq!(mode(&target.join("plugins/bilbo/skills/note")), 0o755);
    let state = real(&disk);
    assert_eq!(mode(&state.join("plugin")), 0o700);
    assert_eq!(mode(&state.join("plugin/claude")), 0o700);
    assert_eq!(names(&state.join("plugin/claude")), BTreeSet::from([id()]));
}

#[test]
fn a_second_place_leaves_the_folder_as_it_was() {
    let disk = disk("again");
    let first = place(&disk.layout, "codex").expect("placed");
    let before = fs::metadata(&first).expect("metadata").ino();
    let marker = fs::metadata(first.join(FILES[0].0))
        .expect("metadata")
        .ino();
    let second = place(&disk.layout, "codex").expect("placed again");
    assert_eq!(first, second);
    assert_eq!(fs::metadata(&second).expect("metadata").ino(), before);
    assert_eq!(
        fs::metadata(second.join(FILES[0].0))
            .expect("metadata")
            .ino(),
        marker
    );
}

#[test]
fn a_copy_that_differs_is_replaced() {
    let disk = disk("differs");
    let target = place(&disk.layout, "agy").expect("placed");
    let wanted = FILES[3];
    let changed = |target: &Path| {
        let text = fs::read_to_string(target.join(wanted.0)).expect("a file");
        assert_eq!(text, wanted.1, "the copy is whole again");
    };

    fs::write(target.join(wanted.0), "changed").expect("write");
    let again = place(&disk.layout, "agy").expect("placed");
    changed(&again);

    fs::write(again.join("extra.txt"), "x").expect("write");
    let again = place(&disk.layout, "agy").expect("placed");
    assert!(!again.join("extra.txt").exists());
    changed(&again);

    fs::remove_file(again.join(wanted.0)).expect("remove");
    symlink("/etc/hosts", again.join(wanted.0)).expect("link");
    let again = place(&disk.layout, "agy").expect("placed");
    assert!(
        !fs::symlink_metadata(again.join(wanted.0))
            .expect("metadata")
            .file_type()
            .is_symlink()
    );
    changed(&again);
}

#[test]
fn a_stale_temporary_folder_is_replaced() {
    let disk = disk("stale");
    let first = place(&disk.layout, "claude").expect("placed");
    let tool = first.parent().expect("the tool's folder").to_path_buf();
    fs::remove_dir_all(&first).expect("remove");
    let stale = tool.join(format!(".{}.{}.tmp", id(), std::process::id()));
    fs::create_dir_all(stale.join("left")).expect("stale");
    fs::write(stale.join("left/over"), "x").expect("write");
    let placed = place(&disk.layout, "claude").expect("placed");
    assert_eq!(placed, first);
    assert!(!stale.exists());
    assert_eq!(names(&tool), BTreeSet::from([id()]));
}

#[test]
fn clear_deletes_the_tool_with_every_copy_then_plugin_when_empty() {
    let disk = disk("clear");
    let target = place(&disk.layout, "claude").expect("placed");
    place(&disk.layout, "codex").expect("placed");
    let tool = target.parent().expect("the tool's folder").to_path_buf();
    fs::create_dir_all(tool.join("0123456789abcdef/inner")).expect("older");
    fs::create_dir_all(tool.join(".0123456789abcdef.7.tmp")).expect("stale");
    fs::write(tool.join("stray"), "x").expect("stray");
    let state = real(&disk);
    clear(&disk.layout, "claude").expect("cleared");
    assert!(!state.join("plugin/claude").exists());
    assert!(state.join("plugin/codex").is_dir());
    clear(&disk.layout, "codex").expect("cleared");
    assert!(!state.join("plugin").exists());
    clear(&disk.layout, "codex").expect("nothing there is fine");
}

#[test]
fn clear_makes_no_state_folder() {
    let disk = disk("none");
    clear(&disk.layout, "claude").expect("nothing to do");
    assert!(!disk.state.exists());
}

fn refuses_through_a_link(test: &str, link_at: &str) {
    let disk = disk(test);
    place(&disk.layout, "claude").expect("placed");
    let state = real(&disk);
    let outside = state.parent().expect("scratch").join("outside");
    fs::create_dir_all(outside.join("claude/keep")).expect("outside");
    fs::write(outside.join("claude/keep/file"), "x").expect("write");
    let (link, held) = match link_at {
        "plugin" => {
            fs::remove_dir_all(state.join("plugin")).expect("remove");
            (state.join("plugin"), outside.clone())
        }
        _ => {
            fs::remove_dir_all(state.join("plugin/claude")).expect("remove");
            (state.join("plugin/claude"), outside.join("claude"))
        }
    };
    symlink(&held, &link).expect("link");

    let sentence = clear(&disk.layout, "claude").expect_err("refused");
    assert!(
        sentence.starts_with(&format!("cannot delete {}", link.display())),
        "{sentence}"
    );
    assert!(outside.join("claude/keep/file").is_file());
    let sentence = place(&disk.layout, "claude").expect_err("refused");
    assert!(
        sentence.starts_with(&format!("cannot write {}", link.display())),
        "{sentence}"
    );
    assert_eq!(
        names(&outside.join("claude")),
        BTreeSet::from(["keep".to_owned()])
    );
    assert!(
        fs::symlink_metadata(&link)
            .expect("metadata")
            .file_type()
            .is_symlink()
    );
}

#[test]
fn a_plugin_folder_that_is_a_link_is_refused_by_place_and_clear() {
    refuses_through_a_link("link-plugin", "plugin");
}

#[test]
fn a_tool_folder_that_is_a_link_is_refused_by_place_and_clear() {
    refuses_through_a_link("link-tool", "tool");
}

#[test]
fn a_plugin_or_tool_that_is_no_folder_is_refused_by_place_and_clear() {
    for (test, at) in [("file-plugin", "plugin"), ("file-tool", "plugin/claude")] {
        let disk = disk(test);
        place(&disk.layout, "claude").expect("placed");
        let path = real(&disk).join(at);
        fs::remove_dir_all(&path).expect("remove");
        fs::write(&path, "x").expect("a file");
        let sentence = clear(&disk.layout, "claude").expect_err("refused");
        assert!(
            sentence.starts_with(&format!("cannot delete {}", path.display())),
            "{sentence}"
        );
        let sentence = place(&disk.layout, "claude").expect_err("refused");
        assert!(
            sentence.starts_with(&format!("cannot write {}", path.display())),
            "{sentence}"
        );
        assert!(path.is_file());
    }
}

#[test]
fn a_plugin_or_tool_folder_others_can_write_is_refused_and_nothing_is_written() {
    for at in ["plugin", "plugin/claude"] {
        let disk = disk("open-folder");
        let target = place(&disk.layout, "claude").expect("placed");
        let path = real(&disk).join(at);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o777)).expect("a mode");
        fs::remove_dir_all(&target).expect("remove the copy");
        let said = format!("{} is not a private folder of this user", path.display());
        assert_eq!(place(&disk.layout, "claude"), Err(said.clone()));
        assert!(!target.exists());
        assert_eq!(clear(&disk.layout, "claude"), Err(said));
    }
}

#[test]
fn a_state_folder_others_can_write_is_a_sentence_and_nothing_is_written() {
    let disk = disk("open-state");
    fs::create_dir_all(&disk.state).expect("state");
    fs::set_permissions(&disk.state, fs::Permissions::from_mode(0o777)).expect("mode");
    let sentence = place(&disk.layout, "claude").expect_err("refused");
    assert!(!sentence.is_empty());
    assert!(!disk.state.join("plugin").exists());
}

fn lock_a_folder_inside(folder: &Path) -> Option<PathBuf> {
    let locked = folder.join("locked");
    fs::create_dir_all(&locked).expect("a folder");
    fs::write(locked.join("file"), "x").expect("a file");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).expect("a mode");
    if fs::remove_file(locked.join("file")).is_ok() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("a mode");
        return None;
    }
    Some(locked)
}

#[test]
fn a_write_the_system_refuses_names_the_copy_and_leaves_no_temporary_folder() {
    let disk = disk("write-refused");
    let target = place(&disk.layout, "claude").expect("placed");
    let tool = target.parent().expect("the tool's folder").to_path_buf();
    fs::write(target.join(FILES[0].0), "changed").expect("a changed copy");
    let Some(locked) = lock_a_folder_inside(&target) else {
        return;
    };
    let sentence = place(&disk.layout, "claude").expect_err("refused");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("a mode");
    assert!(
        sentence.starts_with(&format!("cannot write {}: ", target.display())),
        "{sentence}"
    );
    assert_eq!(names(&tool), BTreeSet::from([id()]));
}

#[test]
fn a_delete_the_system_refuses_names_the_tool_folder() {
    let disk = disk("delete-refused");
    let target = place(&disk.layout, "claude").expect("placed");
    let tool = target.parent().expect("the tool's folder").to_path_buf();
    let Some(locked) = lock_a_folder_inside(&target) else {
        return;
    };
    let sentence = clear(&disk.layout, "claude").expect_err("refused");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("a mode");
    assert!(
        sentence.starts_with(&format!("cannot delete {}: ", tool.display())),
        "{sentence}"
    );
    assert!(target.is_dir());
}
