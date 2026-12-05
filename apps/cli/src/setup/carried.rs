use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use bilbo_store::layout::Layout;
use bilbo_store::segments::Store;
use xxhash_rust::xxh3::xxh3_64;

use super::notes::cannot;
use crate::console::private;

const FOLDER: &str = "plugin";

pub const FILES: [(&str, &str); 11] = [
    (
        ".agents/plugins/marketplace.json",
        include_str!("../../../../.agents/plugins/marketplace.json"),
    ),
    (
        ".claude-plugin/marketplace.json",
        include_str!("../../../../.claude-plugin/marketplace.json"),
    ),
    (
        "plugins/bilbo/.antigravity-plugin/plugin.json",
        include_str!("../../../../plugins/bilbo/.antigravity-plugin/plugin.json"),
    ),
    (
        "plugins/bilbo/.claude-plugin/plugin.json",
        include_str!("../../../../plugins/bilbo/.claude-plugin/plugin.json"),
    ),
    (
        "plugins/bilbo/.codex-plugin/plugin.json",
        include_str!("../../../../plugins/bilbo/.codex-plugin/plugin.json"),
    ),
    (
        "plugins/bilbo/hooks.json",
        include_str!("../../../../plugins/bilbo/hooks.json"),
    ),
    (
        "plugins/bilbo/hooks/hooks.json",
        include_str!("../../../../plugins/bilbo/hooks/hooks.json"),
    ),
    (
        "plugins/bilbo/skills/note/SKILL.md",
        include_str!("../../../../plugins/bilbo/skills/note/SKILL.md"),
    ),
    (
        "plugins/bilbo/skills/recall/SKILL.md",
        include_str!("../../../../plugins/bilbo/skills/recall/SKILL.md"),
    ),
    (
        "plugins/bilbo/skills/reference/SKILL.md",
        include_str!("../../../../plugins/bilbo/skills/reference/SKILL.md"),
    ),
    (
        "plugins/bilbo/skills/remember/SKILL.md",
        include_str!("../../../../plugins/bilbo/skills/remember/SKILL.md"),
    ),
];

fn id_of(files: &[(&str, &str)]) -> String {
    let mut bytes = Vec::new();
    for (name, text) in files {
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0x1f);
        bytes.extend_from_slice(text.as_bytes());
        bytes.push(0x1e);
    }
    format!("{:016x}", xxh3_64(&bytes))
}

pub fn id() -> String {
    id_of(&FILES)
}

pub fn place(layout: &Layout, step: &str) -> Result<PathBuf, String> {
    let state = Store::state_folder(layout, true)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "the state folder is missing".to_owned())?;
    let plugin = state.path().join(FOLDER);
    let tool = plugin.join(step);
    let target = tool.join(id());
    let held = made(state.folder(), FOLDER, &plugin)?;
    made(&held, step, &tool)?;
    if holds_exactly(&target) {
        return Ok(target);
    }
    let id = id();
    let temp = tool.join(format!(".{id}.{}.tmp", std::process::id()));
    let written = remove(&temp)
        .and_then(|()| write_tree(&temp))
        .and_then(|()| remove(&target))
        .and_then(|()| fs::rename(&temp, &target));
    if let Err(error) = written {
        let _ = remove(&temp);
        return Err(cannot("write", &target, &error));
    }
    Ok(target)
}

pub fn clear(layout: &Layout, step: &str) -> Result<(), String> {
    let Some(state) = Store::state_folder(layout, false).map_err(|error| error.to_string())? else {
        return Ok(());
    };
    let plugin = state.path().join(FOLDER);
    let tool = plugin.join(step);
    let Some(held) = seen(state.folder(), FOLDER, &plugin)? else {
        return Ok(());
    };
    if seen(&held, step, &tool)?.is_none() {
        return Ok(());
    }
    remove(&tool).map_err(|error| cannot("delete", &tool, &error))?;
    match fs::remove_dir(&plugin) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(cannot("delete", &plugin, &error)),
    }
}

fn seen(parent: &fs::File, name: &str, path: &Path) -> Result<Option<fs::File>, String> {
    private::existing_exact_folder(parent, name, path)
        .map_err(|error| cannot("delete", path, &error))
}

fn made(parent: &fs::File, name: &str, path: &Path) -> Result<fs::File, String> {
    match private::existing_exact_folder(parent, name, path) {
        Ok(Some(held)) => Ok(held),
        Ok(None) => private::exact_folder(parent, name, path)
            .map_err(|unmade| cannot("write", path, unmade.error.error())),
        Err(error) => Err(cannot("write", path, &error)),
    }
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn write_tree(root: &Path) -> io::Result<()> {
    let folder = |path: &Path| -> io::Result<()> {
        fs::DirBuilder::new().mode(0o755).create(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))
    };
    folder(root)?;
    let mut made = BTreeSet::new();
    for (name, text) in FILES {
        for ancestor in Path::new(name)
            .ancestors()
            .skip(1)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            if !ancestor.as_os_str().is_empty() && made.insert(ancestor) {
                folder(&root.join(ancestor))?;
            }
        }
        let path = root.join(name);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }
    Ok(())
}

fn holds_exactly(target: &Path) -> bool {
    let mut files = BTreeMap::new();
    let mut folders = BTreeSet::new();
    if !walk(target, Path::new(""), &mut files, &mut folders) {
        return false;
    }
    let wanted: BTreeSet<PathBuf> = FILES
        .iter()
        .flat_map(|(name, _)| Path::new(name).ancestors().skip(1))
        .filter(|folder| !folder.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .collect();
    folders == wanted
        && files.len() == FILES.len()
        && FILES.iter().all(|(name, text)| {
            files
                .get(Path::new(name))
                .is_some_and(|b| b == text.as_bytes())
        })
}

fn walk(
    base: &Path,
    at: &Path,
    files: &mut BTreeMap<PathBuf, Vec<u8>>,
    folders: &mut BTreeSet<PathBuf>,
) -> bool {
    let Ok(entries) = fs::read_dir(base.join(at)) else {
        return false;
    };
    for entry in entries {
        let Ok(entry) = entry else {
            return false;
        };
        let relative = at.join(entry.file_name());
        let Ok(kind) = entry.file_type() else {
            return false;
        };
        if kind.is_dir() {
            folders.insert(relative.clone());
            if !walk(base, &relative, files, folders) {
                return false;
            }
        } else if kind.is_file() {
            let Ok(bytes) = fs::read(entry.path()) else {
                return false;
            };
            files.insert(relative, bytes);
        } else {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_is_sixteen_hex_digits() {
        let id = id_of(&[("a", "b")]);
        assert_eq!(id.len(), 16);
        assert!(id.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(id, id_of(&[("a", "b")]));
    }

    #[test]
    fn the_id_follows_each_byte_each_name_and_the_order() {
        let base = id_of(&[("a", "b"), ("c", "d")]);
        for other in [
            id_of(&[("a", "x"), ("c", "d")]),
            id_of(&[("x", "b"), ("c", "d")]),
            id_of(&[("c", "d"), ("a", "b")]),
            id_of(&[("a", "b")]),
            id_of(&[("a", "bc"), ("", "d")]),
        ] {
            assert_ne!(base, other);
        }
    }

    #[test]
    fn the_files_are_sorted_relative_and_unique() {
        let names: Vec<&str> = FILES.iter().map(|(name, _)| *name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(names, sorted);
        assert!(
            names
                .iter()
                .all(|name| !name.starts_with('/') && !name.contains(".."))
        );
        assert!(FILES.iter().all(|(_, text)| !text.is_empty()));
    }
}
