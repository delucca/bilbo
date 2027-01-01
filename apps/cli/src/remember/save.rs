use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use bilbo_entries::exclude::{Rule, Rules};
use bilbo_entries::files::Files;
use bilbo_entries::follows::Follow;
use bilbo_settings::edit;
use bilbo_settings::folder;
use bilbo_settings::key::{Origin, quote};

use crate::console::message::{Detail, Message, sanitize};
use crate::console::settings::{self, Settings};
use crate::console::theme::Mark;
use crate::remember::disk::Disk;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saved {
    /// `defaults`: the file declared no follow, so the defaults were written before the new one.
    /// `unsynced`: why its folder could not be synced after the rename.
    Added {
        config: PathBuf,
        defaults: bool,
        unsynced: Option<String>,
    },
    Already(PathBuf),
    Excluded(String),
}

impl Saved {
    pub fn message(&self) -> Message {
        match self {
            Self::Added {
                config,
                defaults,
                unsynced,
            } => {
                let mut text = format!("saved the follow in {}", config.display());
                if *defaults {
                    text.push_str(", after the default follows it would replace");
                }
                match unsynced {
                    Some(error) => Message::warning(&format!(
                        "{text}; its folder could not be synced: {error}"
                    )),
                    None => Message::done(&text),
                }
            }
            Self::Already(path) => {
                Message::same(&format!("{} is followed already", path.display()))
            }
            Self::Excluded(reason) => Message::warning(&format!("not saved as a follow: {reason}")),
        }
    }
}

#[must_use]
pub fn ruled(exclude: &[Rule], target: &Path) -> Option<String> {
    if exclude.is_empty() {
        return None;
    }
    let rules = Rules::new(exclude, &Disk);
    [Some(target.to_path_buf()), Disk.canonical(target).ok()]
        .into_iter()
        .flatten()
        .find_map(|path| {
            rules.over(&path).map(|rule| {
                format!(
                    "exclude names the path {}, which is or holds {}",
                    rule.display(),
                    target.display()
                )
            })
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remedy {
    Tables(String),
    ArrayItem(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub config: PathBuf,
    pub reason: String,
    pub remedy: Remedy,
}

impl Refusal {
    pub fn message(&self) -> Message {
        let (ask, lines) = match &self.remedy {
            Remedy::Tables(lines) => ("add these lines to it:", lines),
            Remedy::ArrayItem(item) => ("add this table to its follow array:", item),
        };
        Message {
            person_only: false,
            runs: Vec::new(),
            mark: Mark::Error,
            text: sanitize(&format!(
                "cannot save the follow in {}: {}; {ask}",
                self.config.display(),
                self.reason
            )),
            details: vec![Detail::Literal(lines.trim_end().to_owned())],
        }
    }
}

/// Where `save_with` is, for a test that races two saves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saving {
    /// About to take the lock beside the config file.
    Locking,
    /// Holds the lock and has read the file; writes next.
    Read,
}

/// Appends `follow` as a `[[follow]]` table, every earlier byte kept. A file that declared no
/// follow gets the defaults first, since a declared follow replaces them.
pub fn save(
    settings: &Settings,
    follow: &Follow,
    var: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Saved, Refusal> {
    save_with(settings, follow, var, &mut |_| {})
}

/// Reads the file again under `<config>.lock`, so two saves at once keep both follows.
pub fn save_with(
    settings: &Settings,
    follow: &Follow,
    var: &dyn Fn(&str) -> Option<OsString>,
    hook: &mut dyn FnMut(Saving),
) -> Result<Saved, Refusal> {
    if let Some(reason) = ruled(&settings.exclude.value, &follow.path) {
        return Ok(Saved::Excluded(reason));
    }
    let config = &settings.config.value;
    let refusal = |reason: String, remedy: Remedy| Refusal {
        config: config.clone(),
        reason,
        remedy,
    };
    let first_lines = if declares_inline(config, &settings.follow.origin) {
        Remedy::ArrayItem(settings::inline_follow(follow))
    } else {
        Remedy::Tables(lines(
            &settings.follow.value,
            settings.follow.origin == Origin::Default,
            follow,
            &settings.exclude.value,
        ))
    };
    edit::check(config).map_err(|reason| refusal(reason, first_lines.clone()))?;
    let locked =
        |error: std::io::Error| refusal(bilbo_settings::fault::words(&error), first_lines.clone());
    let lock = edit::lock_file(config).map_err(locked)?;
    hook(Saving::Locking);
    lock.lock().map_err(locked)?;
    let kind: Vec<_> = settings.kind.iter().map(|(key, _)| *key).collect();
    let current = settings::load(var, &edit::read_regular, &kind, &settings.group)
        .map_err(|error| refusal(error.to_string(), first_lines.clone()))?;
    if let Some(reason) = ruled(&current.exclude.value, &follow.path) {
        return Ok(Saved::Excluded(reason));
    }
    if current.follow.value.iter().any(|declared| {
        fs::canonicalize(&declared.path).unwrap_or_else(|_| declared.path.clone()) == follow.path
    }) {
        return Ok(Saved::Already(follow.path.clone()));
    }
    let defaults = current.follow.origin == Origin::Default;
    let lines = lines(
        &current.follow.value,
        defaults,
        follow,
        &current.exclude.value,
    );
    let refuse = |reason: String| refusal(reason, Remedy::Tables(lines.clone()));
    let before = edit::read(config).map_err(refuse)?;
    hook(Saving::Read);
    if let Origin::File { line, .. } = current.follow.origin
        && edit::inline(&before, line)
    {
        return Err(Refusal {
            config: config.clone(),
            reason: "it declares follow as an inline array".to_owned(),
            remedy: Remedy::ArrayItem(settings::inline_follow(follow)),
        });
    }
    let text = edit::appended(&before, &lines);
    let loaded = settings::load(
        var,
        &|path| {
            if path == config {
                Ok(text.clone())
            } else {
                edit::read_regular(path)
            }
        },
        &kind,
        &settings.group,
    )
    .map_err(|error| refuse(error.to_string()))?;
    if !loaded.follow.value.contains(follow) {
        return Err(refuse("the file would not declare it".to_owned()));
    }
    let unsynced = edit::replace(config, &text)
        .map_err(|error| refuse(bilbo_settings::fault::words(&error)))?;
    Ok(Saved::Added {
        config: config.clone(),
        defaults,
        unsynced,
    })
}

fn lines(declared: &[Follow], defaults: bool, follow: &Follow, exclude: &[Rule]) -> String {
    let mut tables: Vec<&Follow> = if defaults {
        declared
            .iter()
            .filter(|default| ruled(exclude, &default.path).is_none())
            .collect()
    } else {
        Vec::new()
    };
    tables.push(follow);
    let tables: Vec<String> = tables.into_iter().map(table).collect();
    tables.join("\n")
}

pub fn table(follow: &Follow) -> String {
    let mut text = format!("[[follow]]\npath = {}\n", folder::show(&follow.path));
    if let Some(kind) = &follow.kind {
        text.push_str(&format!("kind = {}\n", quote(kind)));
    }
    text
}

/// Judged before any refusal: a read-only or linked file is read as it is.
fn declares_inline(config: &Path, origin: &Origin) -> bool {
    let Origin::File { line, .. } = origin else {
        return false;
    };
    edit::read_regular(config)
        .ok()
        .is_some_and(|bytes| edit::inline(&bytes, *line))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bilbo_entries::follows::Follow;

    use std::fs;

    use bilbo_settings::key::{About, Default, Key, quote};

    use super::{Detail, Refusal, Remedy, Saved, save_with, table};
    use crate::console::settings::{self, Group};
    use crate::console::theme::Mark;
    use crate::console::view::View;

    fn follow(path: &str, kind: Option<&str>) -> Follow {
        Follow {
            path: PathBuf::from(path),
            kind: kind.map(str::to_owned),
        }
    }

    const MARK: Key<String> = Key {
        about: About {
            name: "test.mark",
            variable: None,
            default: Default::Toml(r#""""#),
            allowed: "a word",
            doc: "a text key",
        },
        parse: |value| {
            value
                .text()
                .map(str::to_owned)
                .ok_or_else(|| value.refuse())
        },
        show: |text| quote(text),
    };

    static GROUP: Group = Group {
        about: &[&MARK.about],
        resolve: |source| Ok(vec![MARK.shown(&MARK.resolve(source)?)]),
    };

    #[test]
    fn a_save_loads_with_the_groups_the_settings_were_loaded_with() {
        let dir = std::env::temp_dir().join(format!("bilbo-save-group-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a folder");
        let config = dir.join("config.toml");
        let old = "[test]\nmark = \"a\"\n";
        fs::write(&config, old).expect("a config");
        let var = |name: &str| match name {
            "BILBO_CONFIG" => Some(config.clone().into_os_string()),
            "HOME" => Some("/h".into()),
            _ => None,
        };
        let loaded = settings::load(&var, &|path| fs::read(path), &crate::kind_keys(), &[&GROUP])
            .expect("loads");
        let added = follow(&dir.display().to_string(), Some("markdown"));
        let saved = save_with(&loaded, &added, &var, &mut |_| {}).expect("saves");
        assert!(matches!(saved, Saved::Added { .. }));
        let text = fs::read_to_string(&config).expect("the file");
        let defaults = "[[follow]]\npath = \"/h/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/h/.codex/sessions\"\nkind = \"session\"\n\n[[follow]]\npath = \"/h/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n";
        assert_eq!(text, format!("{old}\n{defaults}{}", table(&added)));
    }

    #[test]
    fn a_follow_a_path_rule_names_is_not_saved() {
        let dir = std::env::temp_dir().join(format!("bilbo-save-ruled-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a folder");
        let config = dir.join("config.toml");
        let old = "follow = []\n[[exclude]]\npath = \"/h/private\"\n";
        fs::write(&config, old).expect("a config");
        let var = |name: &str| match name {
            "BILBO_CONFIG" => Some(config.clone().into_os_string()),
            "HOME" => Some("/h".into()),
            _ => None,
        };
        let loaded =
            settings::load(&var, &|path| fs::read(path), &crate::kind_keys(), &[]).expect("loads");

        let saved = save_with(
            &loaded,
            &follow("/h/private/notes", None),
            &var,
            &mut |_| {},
        );

        let saved = saved.expect("an answer");
        assert_eq!(
            saved.message().text,
            "not saved as a follow: exclude names the path /h/private, which is or holds \
             /h/private/notes"
        );
        assert_eq!(fs::read_to_string(&config).expect("the file"), old);
    }

    #[test]
    fn a_rule_written_while_a_save_waits_for_the_lock_is_heeded() {
        let dir = std::env::temp_dir().join(format!("bilbo-save-late-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a folder");
        let config = dir.join("config.toml");
        fs::write(&config, "follow = []\n").expect("a config");
        let var = |name: &str| match name {
            "BILBO_CONFIG" => Some(config.clone().into_os_string()),
            "HOME" => Some("/h".into()),
            _ => None,
        };
        let loaded =
            settings::load(&var, &|path| fs::read(path), &crate::kind_keys(), &[]).expect("loads");
        let ruled = "follow = []\n[[exclude]]\npath = \"/h/private\"\n";

        let saved = save_with(&loaded, &follow("/h/private", None), &var, &mut |step| {
            if step == super::Saving::Locking {
                fs::write(&config, ruled).expect("a rule");
            }
        });

        assert!(matches!(saved, Ok(Saved::Excluded(_))), "{saved:?}");
        assert_eq!(fs::read_to_string(&config).expect("the file"), ruled);
    }

    fn variables(config: PathBuf) -> impl Fn(&str) -> Option<std::ffi::OsString> {
        move |name| match name {
            "BILBO_CONFIG" => Some(config.clone().into_os_string()),
            "HOME" => Some("/h".into()),
            _ => None,
        }
    }

    #[test]
    fn a_default_follow_a_path_rule_names_is_not_written_with_the_defaults() {
        let dir = std::env::temp_dir().join(format!("bilbo-save-default-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a folder");
        let config = dir.join("config.toml");
        let old = "[[exclude]]\npath = \"/h/.codex\"\n";
        fs::write(&config, old).expect("a config");
        let var = variables(config.clone());
        let loaded =
            settings::load(&var, &|path| fs::read(path), &crate::kind_keys(), &[]).expect("loads");
        let added = follow("/h/notes", Some("markdown"));

        let saved = save_with(&loaded, &added, &var, &mut |_| {}).expect("saves");

        assert!(matches!(saved, Saved::Added { .. }));
        let kept = "[[follow]]\npath = \"/h/.claude/projects\"\nkind = \"session\"\n\n[[follow]]\npath = \"/h/.gemini/antigravity-cli/brain\"\nkind = \"session\"\n\n";
        assert_eq!(
            fs::read_to_string(&config).expect("the file"),
            format!("{old}\n{kept}{}", table(&added))
        );
    }

    #[test]
    fn a_ruled_follow_is_said_before_a_config_that_cannot_be_written() {
        let dir = std::env::temp_dir().join(format!("bilbo-save-linked-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a folder");
        let real = dir.join("real.toml");
        fs::write(&real, "follow = []\n[[exclude]]\npath = \"/h/private\"\n").expect("a config");
        let config = dir.join("config.toml");
        let _ = fs::remove_file(&config);
        std::os::unix::fs::symlink(&real, &config).expect("a link");
        let var = variables(config);
        let loaded =
            settings::load(&var, &|path| fs::read(path), &crate::kind_keys(), &[]).expect("loads");

        let saved = save_with(&loaded, &follow("/h/private", None), &var, &mut |_| {});

        assert!(matches!(saved, Ok(Saved::Excluded(_))), "{saved:?}");
    }

    #[test]
    fn a_link_into_a_ruled_folder_is_ruled() {
        let dir = std::env::temp_dir().join(format!("bilbo-save-into-{}", std::process::id()));
        fs::create_dir_all(dir.join("private")).expect("a folder");
        let link = dir.join("link");
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(dir.join("private"), &link).expect("a link");
        let rule = bilbo_entries::exclude::Rule::Path(dir.join("private"));

        assert!(super::ruled(&[rule], &link).is_some());
    }

    #[test]
    fn a_follow_is_a_table_with_its_path_and_its_kind_when_it_has_one() {
        assert_eq!(
            table(&follow("/h/notes", Some("markdown"))),
            "[[follow]]\npath = \"/h/notes\"\nkind = \"markdown\"\n"
        );
        assert_eq!(
            table(&follow("/h/a \"b\"", None)),
            "[[follow]]\npath = \"/h/a \\\"b\\\"\"\n"
        );
    }

    #[test]
    fn a_refusal_gives_the_lines_to_paste() {
        let refusal = Refusal {
            config: PathBuf::from("/h/.config/bilbo/config.toml"),
            reason: "it is a symbolic link".to_owned(),
            remedy: Remedy::Tables(table(&follow("/h/notes", Some("markdown")))),
        };
        let message = refusal.message();
        assert_eq!(message.mark, Mark::Error);
        assert_eq!(
            message.lines(&View::PLAIN),
            [
                "bilbo: cannot save the follow in /h/.config/bilbo/config.toml: it is a symbolic link; add these lines to it:",
                "bilbo: [[follow]]",
                "bilbo: path = \"/h/notes\"",
                "bilbo: kind = \"markdown\"",
            ]
        );
    }

    #[test]
    fn each_remedy_keeps_its_own_introduction_and_the_refusals_own_reason() {
        let wide = View {
            columns: 1000,
            ..View::HUMAN
        };
        let config = PathBuf::from("/c/config.toml");
        let at = follow("/h/notes", Some("markdown"));
        let table_lines = table(&at);
        let item = settings::inline_follow(&at);
        let rows = [
            (
                "it is locked",
                Remedy::Tables(table_lines.clone()),
                "add these lines to it:",
                table_lines.trim_end().to_owned(),
            ),
            (
                "it declares follow as an inline array",
                Remedy::ArrayItem(item.clone()),
                "add this table to its follow array:",
                item.trim_end().to_owned(),
            ),
            (
                "it is a symbolic link",
                Remedy::ArrayItem(item.clone()),
                "add this table to its follow array:",
                item.trim_end().to_owned(),
            ),
        ];
        for (reason, remedy, ask, literal) in rows {
            let message = Refusal {
                config: config.clone(),
                reason: reason.to_owned(),
                remedy,
            }
            .message();
            let head = format!("cannot save the follow in /c/config.toml: {reason}; {ask}");
            assert_eq!(message.text, head);
            assert_eq!(message.details, [Detail::Literal(literal.clone())]);
            let mut plain = vec![format!("bilbo: {head}")];
            plain.extend(literal.lines().map(|line| format!("bilbo: {line}")));
            assert_eq!(message.plain_lines(), plain);
            let person = message.human_lines(&wide);
            assert_eq!(person.len(), plain.len());
            for (shown, line) in person[1..].iter().zip(literal.lines()) {
                assert_eq!(shown, &format!("   {line}"));
            }
        }
    }

    #[test]
    fn a_remedy_shown_at_a_terminal_reads_back_as_the_path() {
        let path = "/h/no\u{202e}tes";
        let at = follow(path, Some("markdown"));
        let loaded = |text: String| {
            settings::load(
                &|name| match name {
                    "BILBO_CONFIG" => Some("/c/config.toml".into()),
                    "HOME" => Some("/h".into()),
                    _ => None,
                },
                &|read: &std::path::Path| {
                    if read == std::path::Path::new("/c/config.toml") {
                        Ok(text.clone().into_bytes())
                    } else {
                        Err(std::io::ErrorKind::NotFound.into())
                    }
                },
                &crate::kind_keys(),
                &crate::provider_keys(),
            )
            .expect("settings")
            .follow
            .value
        };
        for (remedy, wrap) in [
            (Remedy::Tables(table(&at)), false),
            (Remedy::ArrayItem(settings::inline_follow(&at)), true),
        ] {
            let message = Refusal {
                config: PathBuf::from("/c/config.toml"),
                reason: "it is locked".to_owned(),
                remedy,
            }
            .message();
            let shown = message.human_lines(&View {
                columns: 1000,
                ..View::HUMAN
            });
            assert!(
                shown.iter().all(|line| !line.contains('\u{202e}')),
                "{shown:?}"
            );
            assert!(
                shown.iter().any(|line| line.contains("\\u202E")),
                "{shown:?}"
            );
            let copied: Vec<String> = shown[1..]
                .iter()
                .map(|line| {
                    line.trim_start()
                        .trim_start_matches("\x1b[2m")
                        .trim_end_matches("\x1b[22m")
                        .to_owned()
                })
                .collect();
            let body = copied.join("\n");
            let text = if wrap {
                format!("follow = [\n{body}\n]\n")
            } else {
                format!("{body}\n")
            };
            let follows = loaded(text);
            assert_eq!(follows.last().map(|follow| &follow.path), Some(&at.path));
            let plain = message.plain_lines().join("\n");
            assert!(plain.contains('\u{202e}'));
        }
    }

    #[test]
    fn what_was_saved_reads_as_one_line() {
        let config = PathBuf::from("/c/config.toml");
        let said = |saved: Saved| {
            let message = saved.message();
            (message.mark, message.text)
        };
        assert_eq!(
            said(Saved::Added {
                config: config.clone(),
                defaults: false,
                unsynced: None
            }),
            (Mark::Done, "saved the follow in /c/config.toml".to_owned())
        );
        assert_eq!(
            said(Saved::Added {
                config,
                defaults: true,
                unsynced: None
            }),
            (
                Mark::Done,
                "saved the follow in /c/config.toml, after the default follows it would replace"
                    .to_owned()
            )
        );
        assert_eq!(
            said(Saved::Already(PathBuf::from("/h/notes"))),
            (Mark::Same, "/h/notes is followed already".to_owned())
        );
    }

    #[test]
    fn a_failed_folder_sync_after_the_rename_is_saved_with_a_warning() {
        let message = Saved::Added {
            config: "/c/config.toml".into(),
            defaults: false,
            unsynced: Some("no sync".into()),
        }
        .message();
        assert_eq!(message.mark, Mark::Warning);
        assert_eq!(
            message.text,
            "saved the follow in /c/config.toml; its folder could not be synced: no sync"
        );
    }
}
