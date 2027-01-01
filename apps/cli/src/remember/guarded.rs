//! The disk as a run may look at it on a guess: a path the system keeps apps out of is left alone,
//! since a look there puts a prompt on the screen. A follow is not a guess: the person named it.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use bilbo_entries::files::{Files, Node};
use bilbo_entries::follows::Follow;
use bilbo_store::entries::Stamp;

use super::disk::Disk;

pub struct Guarded {
    /// Each as written and as the disk spells it.
    follows: Vec<PathBuf>,
    guards: Box<dyn Fn(&Path) -> bool>,
}

impl Guarded {
    #[must_use]
    pub fn new(follows: &[Follow], guards: Box<dyn Fn(&Path) -> bool>) -> Guarded {
        Guarded {
            follows: follows
                .iter()
                .flat_map(|follow| [Some(follow.path.clone()), Disk.canonical(&follow.path).ok()])
                .flatten()
                .collect(),
            guards,
        }
    }

    fn open(&self, path: &Path) -> io::Result<()> {
        if (self.guards)(path) && !self.follows.iter().any(|follow| path.starts_with(follow)) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        Ok(())
    }
}

impl Files for Guarded {
    fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        self.open(path)?;
        Disk.canonical(path)
    }

    fn node(&self, path: &Path) -> io::Result<Node> {
        self.open(path)?;
        Disk.node(path)
    }

    fn list(&self, folder: &Path) -> io::Result<Vec<OsString>> {
        self.open(folder)?;
        Disk.list(folder)
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.open(path)?;
        Disk.read(path)
    }

    fn stamp(&self, path: &Path) -> io::Result<Stamp> {
        self.open(path)?;
        Disk.stamp(path)
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::Path;

    use bilbo_entries::files::Files;
    use bilbo_entries::follows::Follow;

    use super::Guarded;

    #[test]
    fn a_guarded_path_is_looked_at_only_under_a_follow() {
        let guarded = Guarded::new(
            &[Follow {
                path: "/guarded/followed".into(),
                kind: None,
            }],
            Box::new(|path| path.starts_with("/guarded")),
        );
        let kind = |path: &str| {
            guarded
                .node(Path::new(path))
                .expect_err("nothing is there")
                .kind()
        };
        assert_eq!(kind("/guarded/other"), io::ErrorKind::PermissionDenied);
        assert_eq!(
            kind("/guarded/followed-not"),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(kind("/guarded/followed/a"), io::ErrorKind::NotFound);
        assert_eq!(kind("/elsewhere-that-is-not"), io::ErrorKind::NotFound);
    }
}
