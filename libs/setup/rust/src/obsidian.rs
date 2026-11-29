use std::ffi::OsString;
use std::path::PathBuf;

use bilbo_settings::edit::read_regular;
use bilbo_settings::folder::{Folder, home};
use serde_json::Value;

use crate::suggest::Listed;

const FILE: &str = "obsidian.json";

const ELSEWHERE: Folder = Folder {
    xdg: "XDG_CONFIG_HOME",
    under_xdg: "obsidian",
    under_home: ".config/obsidian",
};

pub struct Obsidian {
    file: PathBuf,
}

impl Obsidian {
    pub fn new(var: &dyn Fn(&str) -> Option<OsString>, macos: bool) -> Option<Obsidian> {
        let folder = if macos {
            home(var).ok()?.join("Library/Application Support/obsidian")
        } else {
            ELSEWHERE.locate(var).ok()?
        };
        Some(Obsidian {
            file: folder.join(FILE),
        })
    }
}

fn vaults(bytes: &[u8]) -> Option<Vec<PathBuf>> {
    let document: Value = serde_json::from_slice(bytes).ok()?;
    let mut paths = Vec::new();
    for vault in document.get("vaults")?.as_object()?.values() {
        let path = PathBuf::from(vault.get("path")?.as_str()?);
        if !path.is_absolute() {
            return None;
        }
        paths.push(path);
    }
    paths.sort();
    Some(paths)
}

impl Listed for Obsidian {
    fn phrase(&self) -> &str {
        "an Obsidian vault"
    }

    fn folders(&self) -> Vec<PathBuf> {
        read_regular(&self.file)
            .ok()
            .and_then(|bytes| vaults(&bytes))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::{Obsidian, vaults};

    fn fixture(name: &str) -> &'static str {
        match name {
            "vaults.json" => include_str!("../fixtures/obsidian/vaults.json"),
            "not-json.json" => include_str!("../fixtures/obsidian/not-json.json"),
            "no-vaults.json" => include_str!("../fixtures/obsidian/no-vaults.json"),
            "vaults-list.json" => include_str!("../fixtures/obsidian/vaults-list.json"),
            "no-path.json" => include_str!("../fixtures/obsidian/no-path.json"),
            "path-number.json" => include_str!("../fixtures/obsidian/path-number.json"),
            "relative-path.json" => include_str!("../fixtures/obsidian/relative-path.json"),
            other => panic!("no fixture {other}"),
        }
    }

    fn vars<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn the_vaults_paths_are_read_sorted_and_no_other_field() {
        assert_eq!(
            vaults(fixture("vaults.json").as_bytes()),
            Some(vec![
                PathBuf::from("/home/me/garden"),
                PathBuf::from("/home/me/vault")
            ])
        );
    }

    #[test]
    fn a_file_of_another_shape_gives_no_folder_at_all() {
        for name in [
            "not-json.json",
            "no-vaults.json",
            "vaults-list.json",
            "no-path.json",
            "path-number.json",
            "relative-path.json",
        ] {
            assert_eq!(vaults(fixture(name).as_bytes()), None, "{name}");
        }
    }

    #[test]
    fn the_file_is_looked_for_where_obsidian_keeps_its_settings() {
        let file = |pairs: &[(&str, &str)], macos: bool| {
            Obsidian::new(&vars(pairs), macos).map(|app| app.file)
        };
        assert_eq!(
            file(&[("HOME", "/home/me")], true),
            Some(PathBuf::from(
                "/home/me/Library/Application Support/obsidian/obsidian.json"
            ))
        );
        assert_eq!(
            file(
                &[("HOME", "/home/me"), ("XDG_CONFIG_HOME", "/home/me/cfg")],
                true
            ),
            Some(PathBuf::from(
                "/home/me/Library/Application Support/obsidian/obsidian.json"
            ))
        );
        assert_eq!(
            file(
                &[("HOME", "/home/me"), ("XDG_CONFIG_HOME", "/home/me/cfg")],
                false
            ),
            Some(PathBuf::from("/home/me/cfg/obsidian/obsidian.json"))
        );
        for xdg in [None, Some("cfg"), Some("")] {
            let mut pairs = vec![("HOME", "/home/me")];
            if let Some(xdg) = xdg {
                pairs.push(("XDG_CONFIG_HOME", xdg));
            }
            assert_eq!(
                file(&pairs, false),
                Some(PathBuf::from("/home/me/.config/obsidian/obsidian.json")),
                "{xdg:?}"
            );
        }
        assert_eq!(file(&[], false), None);
        assert_eq!(file(&[("XDG_CONFIG_HOME", "cfg")], false), None);
        assert_eq!(file(&[], true), None);
    }
}
