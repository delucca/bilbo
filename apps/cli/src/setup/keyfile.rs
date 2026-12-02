use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use bilbo_setup::secret::{Held, Holder, Secret, Slot, Trouble, reading, utf8};
use bilbo_store::layout::Layout;
use bilbo_store::segments::{State, Store};
use rustix::fs::{AtFlags, FileType, Mode, OFlags, fchmod, openat, renameat, statat, unlinkat};
use std::os::unix::fs::MetadataExt;

use super::folders::resolve;
use super::notes::canonical_of;
use crate::console::private::{self, How};

const FOLDER: &str = "keys";
const LINE: &str = "IFS= read -r key < \"$1\" && printf '%s\\n' \"$key\"";

pub struct KeyFile {
    layout: Layout,
    config: PathBuf,
    shell: String,
}

impl KeyFile {
    pub fn new(layout: Layout, config: PathBuf, shell: &str) -> KeyFile {
        KeyFile {
            layout,
            config,
            shell: shell.to_owned(),
        }
    }

    pub fn path(&self, account: &str) -> PathBuf {
        canonical_of(&self.layout.state).join(FOLDER).join(account)
    }

    pub fn clashes(&self, account: &str) -> Result<bool, Trouble> {
        let slot = self.path(account);
        let temporary = slot.with_file_name(format!(".{account}.new"));
        let config = match fs::metadata(&self.config) {
            Ok(config) => Some(config),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(cannot("read", &self.config, &error)),
        };
        for path in [&slot, &temporary] {
            if self.leads_to(path) {
                return Ok(true);
            }
            let Some(config) = &config else {
                continue;
            };
            match fs::metadata(path) {
                Ok(found) if found.dev() == config.dev() && found.ino() == config.ino() => {
                    return Ok(true);
                }
                Ok(_) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) => {}
                Err(error) => return Err(cannot("read", path, &error)),
            }
        }
        Ok(false)
    }

    fn leads_to(&self, path: &Path) -> bool {
        let Ok(meta) = fs::symlink_metadata(&self.config) else {
            return false;
        };
        if !meta.file_type().is_symlink() {
            return false;
        }
        let Ok(text) = fs::read_link(&self.config) else {
            return false;
        };
        let target = self
            .config
            .parent()
            .map_or(text.clone(), |parent| parent.join(&text));
        let clean = resolve(&target);
        canonical_of(&clean) == canonical_of(path)
    }

    fn collides(&self, keys: &fs::File, name: &str, path: &Path) -> Result<bool, Trouble> {
        if self.leads_to(path) {
            return Ok(true);
        }
        let config = match fs::metadata(&self.config) {
            Ok(config) => config,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(cannot("read", &self.config, &error)),
        };
        match statat(keys, name, AtFlags::SYMLINK_NOFOLLOW) {
            Err(rustix::io::Errno::NOENT) => return Ok(false),
            Err(error) => return Err(cannot("read", path, &io::Error::from(error))),
            Ok(found) if FileType::from_raw_mode(found.st_mode) != FileType::RegularFile => {
                return Ok(false);
            }
            Ok(_) => {}
        }
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let admitted = openat(keys, name, flags, Mode::empty())
            .map(fs::File::from)
            .map_err(|error| cannot("read", path, &io::Error::from(error)))?;
        let held = admitted
            .metadata()
            .map_err(|error| cannot("read", path, &error))?;
        Ok(held.dev() == config.dev() && held.ino() == config.ino())
    }

    fn state(&self, make: bool) -> Result<Option<State>, Trouble> {
        Store::state_folder(&self.layout, make).map_err(|error| Trouble::Words(error.to_string()))
    }
}

fn cannot(action: &str, path: &Path, error: &io::Error) -> Trouble {
    if private::is_refusal(error) {
        return Trouble::Words(error.to_string());
    }
    Trouble::Words(format!(
        "cannot {action} {}: {}",
        path.display(),
        bilbo_settings::fault::words(error)
    ))
}

fn look(keys: &fs::File, name: &str, path: &Path) -> Result<Option<fs::File>, Trouble> {
    match private::open(keys, name, path, How::Read) {
        Ok(file) => private::exactly_private(&file, path)
            .map(|()| Some(file))
            .map_err(|error| cannot("read", path, &error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound && !private::is_refusal(&error) => {
            Ok(None)
        }
        Err(error) => Err(cannot("read", path, &error)),
    }
}

fn folder_of(state: &State, path: &Path, action: &str) -> Result<Option<fs::File>, Trouble> {
    let folder = path.parent().unwrap_or(path);
    private::existing_exact_folder(state.folder(), FOLDER, folder)
        .map_err(|error| cannot(action, folder, &error))
}

fn leftover(keys: &fs::File, name: &str, path: &Path) -> Result<bool, Trouble> {
    match look(keys, name, path)? {
        Some(_) => unlinkat(keys, name, AtFlags::empty())
            .map(|()| true)
            .map_err(|error| cannot("delete", path, &io::Error::from(error))),
        None => Ok(false),
    }
}

impl Holder for KeyFile {
    fn give_back(&self, slot: &Slot) -> Held {
        let wanted = self.path(&slot.account);
        if self.leads_to(&wanted) {
            return Held::Unasked(Trouble::Config(wanted));
        }
        let state = match self.state(false) {
            Ok(Some(state)) => state,
            Ok(None) => return Held::Nothing,
            Err(trouble) => return Held::Unasked(trouble),
        };
        let path = state.path().join(FOLDER).join(&slot.account);
        if let Err(trouble) = utf8(&path) {
            return Held::Unasked(trouble);
        }
        if self.leads_to(&path) {
            return Held::Unasked(Trouble::Config(path));
        }
        let keys = match folder_of(&state, &path, "read") {
            Ok(Some(keys)) => keys,
            Ok(None) => return Held::Nothing,
            Err(trouble) => return Held::Unasked(trouble),
        };
        match self.collides(&keys, &slot.account, &path) {
            Ok(false) => {}
            Ok(true) => return Held::Unasked(Trouble::Config(path)),
            Err(trouble) => return Held::Unasked(trouble),
        }
        let file = match look(&keys, &slot.account, &path) {
            Ok(Some(file)) => file,
            Ok(None) => return Held::Nothing,
            Err(trouble) => return Held::Unasked(trouble),
        };
        let mut line = Secret::default();
        match line.read_line_from(&file) {
            Ok(true) => {}
            Ok(false) => return Held::Unasked(Trouble::NoKey(path)),
            Err(error) => return Held::Unasked(cannot("read", &path, &error)),
        }
        match reading(&line) {
            Some(key) => Held::Key(key),
            None => Held::Unasked(Trouble::NoKey(path)),
        }
    }

    fn keep(&self, slot: &Slot, key: &Secret) -> Result<(), Trouble> {
        let wanted = canonical_of(&self.layout.state)
            .join(FOLDER)
            .join(&slot.account);
        utf8(&wanted)?;
        let state = self
            .state(true)?
            .ok_or_else(|| Trouble::Words("the state folder is missing".to_owned()))?;
        let path = state.path().join(FOLDER).join(&slot.account);
        let keys = match folder_of(&state, &path, "write")? {
            Some(keys) => keys,
            None => {
                let folder = path.parent().unwrap_or(&path);
                private::exact_folder(state.folder(), FOLDER, folder)
                    .map_err(|unmade| cannot("write", folder, unmade.error.error()))?
            }
        };
        if self.collides(&keys, &slot.account, &path)? {
            return Err(Trouble::Config(path));
        }
        look(&keys, &slot.account, &path)?;
        let temporary = format!(".{}.new", slot.account);
        let beside = path.with_file_name(&temporary);
        if self.collides(&keys, &temporary, &beside)? {
            return Err(Trouble::Config(beside));
        }
        leftover(&keys, &temporary, &beside)?;
        let mut file = private::open(&keys, &temporary, &beside, How::New)
            .map_err(|error| cannot("write", &beside, &error))?;
        let made = fchmod(&file, Mode::from_raw_mode(0o600))
            .map_err(io::Error::from)
            .and_then(|()| private::exactly_private(&file, &beside));
        let written = made.and_then(|()| {
            file.write_all(key.expose())
                .and_then(|()| file.write_all(b"\n"))
                .and_then(|()| file.sync_all())
        });
        let renamed = written
            .map_err(|error| cannot("write", &beside, &error))
            .and_then(|()| {
                renameat(&keys, &temporary, &keys, &slot.account)
                    .map_err(|error| cannot("write", &path, &io::Error::from(error)))
            });
        if let Err(trouble) = renamed {
            let _ = unlinkat(&keys, &temporary, AtFlags::empty());
            return Err(trouble);
        }
        keys.sync_all()
            .map_err(|error| cannot("write", path.parent().unwrap_or(&path), &error))
    }

    fn take_out(&self, slot: &Slot) -> Result<(), Trouble> {
        let wanted = self.path(&slot.account);
        if self.leads_to(&wanted) {
            return Err(Trouble::Config(wanted));
        }
        let Some(state) = self.state(false)? else {
            return Ok(());
        };
        let path = state.path().join(FOLDER).join(&slot.account);
        if self.leads_to(&path) {
            return Err(Trouble::Config(path));
        }
        let Some(keys) = folder_of(&state, &path, "delete")? else {
            return Ok(());
        };
        if self.collides(&keys, &slot.account, &path)? {
            return Err(Trouble::Config(path));
        }
        let temporary = format!(".{}.new", slot.account);
        let beside = path.with_file_name(&temporary);
        if self.collides(&keys, &temporary, &beside)? {
            return Err(Trouble::Config(beside));
        }
        let held = look(&keys, &slot.account, &path)?;
        leftover(&keys, &temporary, &beside)?;
        if held.is_none() {
            return Ok(());
        }
        unlinkat(&keys, &slot.account, AtFlags::empty())
            .map_err(|error| cannot("delete", &path, &io::Error::from(error)))
    }

    fn leftovers(&self, slot: &Slot) -> Result<bool, Trouble> {
        let wanted = self.path(&slot.account);
        let temporary = wanted.with_file_name(format!(".{}.new", slot.account));
        for linked in [wanted, temporary] {
            if self.leads_to(&linked) {
                return Err(Trouble::Config(linked));
            }
        }
        let Some(state) = self.state(false)? else {
            return Ok(false);
        };
        let path = state.path().join(FOLDER).join(&slot.account);
        let temporary = format!(".{}.new", slot.account);
        let beside = path.with_file_name(&temporary);
        if self.leads_to(&beside) {
            return Err(Trouble::Config(beside));
        }
        let Some(keys) = folder_of(&state, &path, "delete")? else {
            return Ok(false);
        };
        if self.collides(&keys, &temporary, &beside)? {
            return Err(Trouble::Config(beside));
        }
        leftover(&keys, &temporary, &beside)
    }

    fn command(&self, slot: &Slot) -> Option<Vec<String>> {
        let path = canonical_of(&self.layout.state)
            .join(FOLDER)
            .join(&slot.account);
        let path = utf8(&path).ok()?.to_owned();
        Some(
            [self.shell.as_str(), "-c", LINE, "sh", path.as_str()]
                .map(str::to_owned)
                .to_vec(),
        )
    }

    fn take_words(&self) -> &'static str {
        "deleting its file"
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use bilbo_setup::secret::{Held, Holder, Removal, Secret, Slot, Trouble, removal};
    use bilbo_store::layout::Layout;

    use super::KeyFile;

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(test: &str) -> Scratch {
        let base = std::env::temp_dir().canonicalize().expect("a temp folder");
        let mut attempt = 0;
        let dir = loop {
            let dir = base.join(format!("keyfile-{test}-{}-{attempt}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => break dir,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => attempt += 1,
                Err(error) => panic!("a scratch folder: {error}"),
            }
        };
        let scratch = Scratch(dir.clone());
        fs::create_dir(dir.join("state")).expect("a state folder");
        mode(&dir, 0o700);
        mode(&dir.join("state"), 0o700);
        scratch
    }

    fn mode(path: &Path, bits: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(bits)).expect("a mode");
    }

    fn holder(dir: &Path, config: &Path) -> KeyFile {
        KeyFile::new(
            Layout {
                root: dir.join("store"),
                state: dir.join("state"),
                cache: dir.join("cache"),
            },
            config.to_path_buf(),
            "/bin/sh",
        )
    }

    fn slot() -> Slot {
        Slot {
            service: "bilbo".to_owned(),
            account: "anthropic".to_owned(),
        }
    }

    fn key() -> Secret {
        Secret::new(b"PLUM".to_vec())
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut found: Vec<String> = fs::read_dir(folder)
            .expect("a folder")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        found.sort();
        found
    }

    #[test]
    fn what_the_system_refused_of_a_key_file_is_said_in_words() {
        assert_eq!(
            super::cannot(
                "read",
                std::path::Path::new("/k/anthropic"),
                &std::io::Error::from_raw_os_error(13)
            ),
            bilbo_setup::secret::Trouble::Words(
                "cannot read /k/anthropic: permission denied".to_owned()
            )
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_keys_folder_made_under_a_setgid_state_folder_is_kept_read_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("setgid-keys");
        let state = dir.0.join("state");
        mode(&state, 0o2700);
        let holding = holder(&dir.0, &dir.0.join("config.toml"));
        holding.keep(&slot(), &key()).expect("a key is kept");
        assert_eq!(holding.give_back(&slot()), Held::Key(key()));
        let keys = state.join("keys");
        assert_eq!(
            fs::metadata(&keys).expect("keys").permissions().mode() & 0o7777,
            0o700
        );
        assert_eq!(removal(&holding, &slot()), Removal::Removed);
        assert_eq!(removal(&holding, &slot()), Removal::Absent);
    }

    #[test]
    fn a_removal_the_slot_refuses_unlinks_no_leftover_first() {
        let dir = scratch("refused-before-leftover");
        let keys = dir.0.join("state/keys");
        fs::create_dir(&keys).expect("keys");
        mode(&keys, 0o700);
        let slot_file = keys.join("anthropic");
        fs::write(&slot_file, "PLUM\n").expect("a key");
        mode(&slot_file, 0o644);
        let temporary = keys.join(".anthropic.new");
        fs::write(&temporary, "PLUM\n").expect("an interrupted keep");
        mode(&temporary, 0o600);
        let holding = holder(&dir.0, &dir.0.join("config.toml"));
        assert!(holding.take_out(&slot()).is_err());
        assert_eq!(fs::read(&temporary).expect("kept"), b"PLUM\n");
        assert_eq!(fs::read(&slot_file).expect("kept"), b"PLUM\n");
    }

    #[test]
    fn the_key_file_is_this_users_alone_and_never_the_config() {
        let dir = scratch("alone");
        let config = dir.0.join("config.toml");
        fs::write(&config, "setup.notes = \"\"\n").expect("a config");
        let keys = dir.0.join("state/keys");
        let file = keys.join("anthropic");
        let holding = holder(&dir.0, &config);

        assert_eq!(holding.give_back(&slot()), Held::Nothing);
        assert_eq!(holding.take_out(&slot()), Ok(()));
        assert!(!keys.exists(), "a look and a removal make nothing");

        assert_eq!(holding.keep(&slot(), &key()), Ok(()));
        assert_eq!(fs::read(&file).expect("the key"), b"PLUM\n");
        let meta = fs::metadata(&file).expect("meta");
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(
            fs::metadata(&keys).expect("meta").permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(std::os::unix::fs::MetadataExt::nlink(&meta), 1);
        assert_eq!(names(&keys), ["anthropic"]);
        assert_eq!(holding.give_back(&slot()), Held::Key(key()));
        assert_eq!(
            holding.keep(&slot(), &Secret::new(b"PEAR".to_vec())),
            Ok(())
        );
        assert_eq!(fs::read(&file).expect("the key"), b"PEAR\n");
        assert_eq!(names(&keys), ["anthropic"]);

        let command = holding.command(&slot()).expect("a command");
        assert_eq!(command[0], "/bin/sh");
        assert_eq!(command[1], "-c");
        assert_eq!(command[3], "sh");
        assert_eq!(command[4], file.to_str().expect("UTF-8"));
        let printed = Command::new(&command[0])
            .args(&command[1..])
            .env_clear()
            .output()
            .expect("started");
        assert_eq!(printed.stdout, b"PEAR\n");
        assert_eq!(removal(&holding, &slot()), Removal::Removed);
        assert!(!file.exists());
        assert_eq!(removal(&holding, &slot()), Removal::Absent);
        something_else_at_the_name_is_refused_by_a_keep_a_read_and_a_removal();
        the_config_file_at_the_key_files_path_is_never_read_written_or_taken_out();
        a_file_with_no_key_its_command_prints_is_could_not_be_asked();
        a_state_folder_that_is_no_utf8_gives_no_command_and_a_keep_makes_nothing();
        a_config_that_is_a_dangling_link_to_the_slot_is_never_a_keep_target();
        a_leftover_temporary_is_replaced_only_when_it_is_bilbos_own();
        a_config_at_the_temporary_name_is_never_unlinked_and_a_temporary_alone_is_removed();
        a_read_stops_at_the_first_line_feed_and_a_bit_other_than_the_modes_refuses();
    }

    fn a_config_that_is_a_dangling_link_to_the_slot_is_never_a_keep_target() {
        let dir = scratch("dangling");
        let keys = dir.0.join("state/keys");
        fs::create_dir(&keys).expect("keys");
        mode(&keys, 0o700);
        let config = dir.0.join("config.toml");
        symlink(keys.join("anthropic"), &config).expect("a dangling link");
        let holding = holder(&dir.0, &config);
        let clash = Trouble::Config(keys.join("anthropic"));
        assert_eq!(holding.keep(&slot(), &key()), Err(clash.clone()));
        assert!(names(&keys).is_empty(), "nothing was made there");
        assert_eq!(holding.take_out(&slot()), Err(clash));
        let relative = dir.0.join("rel.toml");
        symlink("state/keys/../keys/anthropic", &relative).expect("a relative link");
        let holding = holder(&dir.0, &relative);
        assert!(matches!(
            holding.keep(&slot(), &key()),
            Err(Trouble::Config(_))
        ));
        assert!(names(&keys).is_empty());
    }

    fn a_leftover_temporary_is_replaced_only_when_it_is_bilbos_own() {
        let dir = scratch("leftover");
        let config = dir.0.join("config.toml");
        let holding = holder(&dir.0, &config);
        holding.keep(&slot(), &key()).expect("a key");
        let keys = dir.0.join("state/keys");
        let temporary = keys.join(".anthropic.new");
        fs::write(&temporary, "old").expect("a leftover");
        mode(&temporary, 0o600);
        assert_eq!(
            holding.keep(&slot(), &Secret::new(b"PEAR".to_vec())),
            Ok(())
        );
        assert_eq!(names(&keys), ["anthropic"]);
        assert_eq!(fs::read(keys.join("anthropic")).expect("key"), b"PEAR\n");
        fs::write(&temporary, "old").expect("a leftover");
        mode(&temporary, 0o600);
        assert_eq!(removal(&holding, &slot()), Removal::Removed);
        assert!(names(&keys).is_empty());
        fs::write(&temporary, "old").expect("a leftover");
        mode(&temporary, 0o644);
        let Err(Trouble::Words(said)) = holding.keep(&slot(), &key()) else {
            panic!("a refused keep");
        };
        assert!(said.contains(".anthropic.new"), "{said}");
        assert_eq!(fs::read(&temporary).expect("kept"), b"old");
        assert!(!keys.join("anthropic").exists());
    }

    fn a_config_at_the_temporary_name_is_never_unlinked_and_a_temporary_alone_is_removed() {
        let dir = scratch("temporary");
        let keys = dir.0.join("state/keys");
        fs::create_dir(&keys).expect("keys");
        mode(&keys, 0o700);
        let config = keys.join(".anthropic.new");
        fs::write(&config, "setup.notes = \"\"\n").expect("a config");
        mode(&config, 0o600);
        let slot_file = keys.join("anthropic");
        fs::write(&slot_file, "PLUM\n").expect("a key");
        mode(&slot_file, 0o600);
        let holding = holder(&dir.0, &config);
        let clash = Trouble::Config(config.clone());
        assert_eq!(holding.take_out(&slot()), Err(clash.clone()));
        assert_eq!(removal(&holding, &slot()), Removal::Failed(clash.clone()));
        assert_eq!(holding.keep(&slot(), &key()), Err(clash));
        assert_eq!(fs::read(&config).expect("kept"), b"setup.notes = \"\"\n");
        assert_eq!(fs::read(&slot_file).expect("kept"), b"PLUM\n");

        let alone = scratch("alone-temporary");
        let keys = alone.0.join("state/keys");
        fs::create_dir(&keys).expect("keys");
        mode(&keys, 0o700);
        let temporary = keys.join(".anthropic.new");
        fs::write(&temporary, "PLUM\n").expect("an interrupted keep");
        mode(&temporary, 0o600);
        let holding = holder(&alone.0, &alone.0.join("config.toml"));
        assert_eq!(removal(&holding, &slot()), Removal::Removed);
        assert!(names(&keys).is_empty());
        assert_eq!(removal(&holding, &slot()), Removal::Absent);
    }

    fn a_read_stops_at_the_first_line_feed_and_a_bit_other_than_the_modes_refuses() {
        let dir = scratch("bits");
        let config = dir.0.join("config.toml");
        let holding = holder(&dir.0, &config);
        holding.keep(&slot(), &key()).expect("a key");
        let keys = dir.0.join("state/keys");
        let file = keys.join("anthropic");
        fs::write(&file, "PLUM\nthe rest of it\n").expect("a file");
        assert_eq!(holding.give_back(&slot()), Held::Key(key()));
        mode(&file, 0o1600);
        assert!(matches!(holding.give_back(&slot()), Held::Unasked(_)));
        mode(&file, 0o600);
        mode(&keys, 0o1700);
        assert!(matches!(holding.give_back(&slot()), Held::Unasked(_)));
        assert!(holding.keep(&slot(), &key()).is_err());
        mode(&keys, 0o700);
    }

    fn something_else_at_the_name_is_refused_by_a_keep_a_read_and_a_removal() {
        let dir = scratch("obstacles");
        let config = dir.0.join("config.toml");
        fs::write(&config, "x").expect("a config");
        let holding = holder(&dir.0, &config);
        holding.keep(&slot(), &key()).expect("a key");
        let keys = dir.0.join("state/keys");
        let file = keys.join("anthropic");
        let other = dir.0.join("other");
        fs::write(&other, "x").expect("a file");
        mode(&other, 0o600);
        for obstacle in ["link", "folder", "twin", "640", "400"] {
            fs::remove_file(&file).ok();
            fs::remove_dir_all(&file).ok();
            match obstacle {
                "link" => symlink(&other, &file).expect("a link"),
                "folder" => fs::create_dir(&file).expect("a folder"),
                "twin" => {
                    fs::write(&file, "PLUM\n").expect("a file");
                    mode(&file, 0o600);
                    fs::hard_link(&file, keys.join("twin")).expect("a second name");
                }
                "640" | "400" => {
                    fs::write(&file, "PLUM\n").expect("a file");
                    mode(&file, if obstacle == "640" { 0o640 } else { 0o400 });
                }
                _ => unreachable!(),
            }
            let before = (
                fs::symlink_metadata(&file)
                    .expect("meta")
                    .permissions()
                    .mode(),
                fs::read(&file).ok(),
                names(&keys),
            );
            assert!(holding.keep(&slot(), &key()).is_err(), "{obstacle}");
            assert!(
                matches!(holding.give_back(&slot()), Held::Unasked(_)),
                "{obstacle}"
            );
            assert!(holding.take_out(&slot()).is_err(), "{obstacle}");
            assert!(
                matches!(removal(&holding, &slot()), Removal::Failed(_)),
                "{obstacle}"
            );
            let after = (
                fs::symlink_metadata(&file)
                    .expect("meta")
                    .permissions()
                    .mode(),
                fs::read(&file).ok(),
                names(&keys),
            );
            assert_eq!(before, after, "{obstacle}");
            fs::remove_file(keys.join("twin")).ok();
        }
        fs::remove_dir_all(&file).ok();
        fs::remove_file(&file).ok();
        assert_eq!(fs::read(&other).expect("untouched"), b"x");

        let keys_moved = dir.0.join("state/real");
        fs::rename(&keys, &keys_moved).expect("moved");
        symlink(&keys_moved, &keys).expect("a link");
        assert!(holding.keep(&slot(), &key()).is_err());
        assert!(matches!(holding.give_back(&slot()), Held::Unasked(_)));
        fs::remove_file(&keys).expect("link removed");
        fs::rename(&keys_moved, &keys).expect("moved back");
        mode(&keys, 0o755);
        assert!(holding.keep(&slot(), &key()).is_err());
        assert!(matches!(holding.give_back(&slot()), Held::Unasked(_)));
        mode(&keys, 0o700);
        mode(&dir.0.join("state"), 0o777);
        assert!(holding.keep(&slot(), &key()).is_err());
        assert!(matches!(holding.give_back(&slot()), Held::Unasked(_)));
    }

    fn the_config_file_at_the_key_files_path_is_never_read_written_or_taken_out() {
        let dir = scratch("config");
        let keys = dir.0.join("state/keys");
        fs::create_dir(&keys).expect("keys");
        mode(&keys, 0o700);
        let config = keys.join("anthropic");
        fs::write(&config, "setup.notes = \"\"\n").expect("a config");
        mode(&config, 0o600);
        let holding = holder(&dir.0, &config);
        let clash = Trouble::Config(config.clone());
        assert_eq!(holding.keep(&slot(), &key()), Err(clash.clone()));
        assert_eq!(holding.give_back(&slot()), Held::Unasked(clash.clone()));
        assert_eq!(holding.take_out(&slot()), Err(clash.clone()));
        assert_eq!(removal(&holding, &slot()), Removal::Failed(clash));
        assert_eq!(fs::read(&config).expect("kept"), b"setup.notes = \"\"\n");
        assert_eq!(names(&keys), ["anthropic"]);
        let other = Slot {
            account: "openai".to_owned(),
            ..slot()
        };
        assert_eq!(holding.keep(&other, &key()), Ok(()));
    }

    fn a_file_with_no_key_its_command_prints_is_could_not_be_asked() {
        let dir = scratch("nokey");
        let keys = dir.0.join("state/keys");
        fs::create_dir(&keys).expect("keys");
        mode(&keys, 0o700);
        let config = dir.0.join("config.toml");
        let holding = holder(&dir.0, &config);
        let file = keys.join("anthropic");
        for text in ["PLUM", "   \n", "\n", "a\u{7}b\n"] {
            fs::write(&file, text).expect("a file");
            mode(&file, 0o600);
            assert_eq!(
                holding.give_back(&slot()),
                Held::Unasked(Trouble::NoKey(file.clone())),
                "{text:?}"
            );
            assert_eq!(
                removal(&holding, &slot()),
                Removal::Failed(Trouble::NoKey(file.clone())),
                "{text:?}"
            );
            assert_eq!(fs::read(&file).expect("as it was"), text.as_bytes());
            let printed = Command::new("/bin/sh")
                .args(&holding.command(&slot()).expect("a command")[1..])
                .env_clear()
                .output()
                .expect("started");
            if !text.ends_with('\n') {
                assert!(printed.stdout.is_empty());
                assert_eq!(printed.status.code(), Some(1));
            }
        }
    }

    fn a_state_folder_that_is_no_utf8_gives_no_command_and_a_keep_makes_nothing() {
        let odd = PathBuf::from(OsString::from_vec(b"/nowhere/state-\xff".to_vec()));
        let holding = KeyFile::new(
            Layout {
                root: PathBuf::from("/nowhere/store"),
                state: odd.clone(),
                cache: PathBuf::from("/nowhere/cache"),
            },
            PathBuf::from("/nowhere/config.toml"),
            "/bin/sh",
        );
        assert_eq!(holding.command(&slot()), None);
        let Err(Trouble::NotUtf8(path)) = holding.keep(&slot(), &key()) else {
            panic!("a refused keep");
        };
        assert_eq!(path, odd.join("keys/anthropic"));
        assert!(!odd.exists());
    }

    #[test]
    fn a_read_of_the_key_never_goes_past_the_first_line_feed() {
        use std::io::Write;
        let dir = scratch("fifo");
        let fifo = dir.0.join("held");
        let made = Command::new("mkfifo").arg(&fifo).status().expect("mkfifo");
        assert!(made.success());
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&fifo)
            .expect("a held fifo");
        (&file).write_all(b"PLUM\n").expect("one line");
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = Secret::default();
            let ended = line.read_line_from(&file);
            let _ = send.send((ended.ok(), line));
        });
        let (ended, line) = receive
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the read came back without waiting for more");
        assert_eq!(ended, Some(true));
        assert_eq!(line, key());
    }

    #[test]
    fn a_state_folder_that_is_a_file_says_the_systems_error() {
        let dir = scratch("statefile");
        let state = dir.0.join("state-is-a-file");
        fs::write(&state, "x").expect("a file");
        mode(&state, 0o600);
        let holding = KeyFile::new(
            Layout {
                root: dir.0.join("store"),
                state: state.clone(),
                cache: dir.0.join("cache"),
            },
            dir.0.join("config.toml"),
            "/bin/sh",
        );
        let Held::Unasked(Trouble::Words(said)) = holding.give_back(&slot()) else {
            panic!("a store that could not be asked");
        };
        assert!(said.contains("it is not a folder"), "{said}");
        assert!(!said.contains("can be written by others"), "{said}");
        assert!(said.contains(state.to_str().expect("UTF-8")), "{said}");
    }
}
