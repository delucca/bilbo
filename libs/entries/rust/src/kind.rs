use std::path::{Path, PathBuf};

use bilbo_store::id::Id;

use crate::files::Files;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    label: PathBuf,
    files: Vec<PathBuf>,
    belongs_to: Option<PathBuf>,
    owner_files: Vec<PathBuf>,
}

impl Claim {
    #[must_use]
    pub fn file(path: PathBuf) -> Claim {
        Claim {
            files: vec![path.clone()],
            label: path,
            belongs_to: None,
            owner_files: Vec::new(),
        }
    }

    #[must_use]
    pub fn or(mut self, file: PathBuf) -> Claim {
        self.files.push(file);
        self
    }

    #[must_use]
    pub fn belonging_to(mut self, label: PathBuf) -> Claim {
        self.belongs_to = Some(label);
        self
    }

    /// Another file of the entry this one belongs to, such as the packed one: a rule may name it.
    #[must_use]
    pub fn owner_or(mut self, file: PathBuf) -> Claim {
        self.owner_files.push(file);
        self
    }

    #[must_use]
    pub fn label(&self) -> &Path {
        &self.label
    }

    #[must_use]
    pub fn belongs_to(&self) -> Option<&Path> {
        self.belongs_to.as_deref()
    }

    #[must_use]
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    #[must_use]
    pub fn owner_files(&self) -> &[PathBuf] {
        &self.owner_files
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Claims {
    pub entries: Vec<Claim>,
    pub refused: Vec<(PathBuf, String)>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Proposal {
    pub id: Option<Id>,
    /// The entry this one belongs to, such as a subagent's session.
    pub id_label: Option<Id>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal(pub String);

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refusal {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fields {
    Told(Vec<Field>),
    /// `text` is the part that could not be told.
    Untold {
        reason: String,
        text: String,
    },
}

pub trait Kind {
    fn name(&self) -> &'static str;
    /// The entries under `target` this kind takes, in a stable order, one per label. `target` is
    /// canonical, or names a file that is gone in a canonical folder.
    fn claims(&self, files: &dyn Files, target: &Path) -> Claims;
    fn unpack(&self, _file: &Path, bytes: Vec<u8>) -> Result<Vec<u8>, Refusal> {
        Ok(bytes)
    }
    /// Bytes after the last end are not a record yet (a line still being written): a later run
    /// keeps them.
    fn split(&self, bytes: &[u8]) -> Result<Vec<usize>, Refusal>;
    /// `kept` may know no entry: the id proposed never depends on it.
    fn propose(&self, claim: &Claim, bytes: &[u8], kept: &dyn Fn(&Path) -> Option<Id>) -> Proposal;
    fn withdraws_gone(&self) -> bool {
        false
    }
    fn keeps_identity(&self) -> bool {
        false
    }
    /// How the fields of a document are read; `None` for a kind whose documents have none.
    fn fields(&self) -> Option<fn(&[u8]) -> Fields> {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Claim, Kind, Refusal};
    use crate::fake::Suffix;

    #[test]
    fn a_plain_claim_is_kept_under_the_file_it_reads() {
        let claim = Claim::file(PathBuf::from("/t/a.md"));
        assert_eq!(claim.label(), Path::new("/t/a.md"));
        assert_eq!(claim.files(), [PathBuf::from("/t/a.md")]);
    }

    #[test]
    fn a_claim_says_which_label_its_entry_belongs_to() {
        let plain = Claim::file(PathBuf::from("/t/a.md"));
        assert_eq!(plain.belongs_to(), None);
        assert_eq!(plain.clone().or(PathBuf::from("/t/a.z")).belongs_to(), None);
        let given = plain.belonging_to(PathBuf::from("/t/main.jsonl"));
        assert_eq!(given.belongs_to(), Some(Path::new("/t/main.jsonl")));
        assert_eq!(given.label(), Path::new("/t/a.md"));
        assert_eq!(given.files(), [PathBuf::from("/t/a.md")]);
    }

    #[test]
    fn a_claim_tries_its_own_file_first_and_then_each_one_added() {
        let claim = Claim::file(PathBuf::from("/t/a"))
            .or(PathBuf::from("/t/a.z"))
            .or(PathBuf::from("/t/a.y"));
        assert_eq!(claim.label(), Path::new("/t/a"));
        assert_eq!(
            claim.files(),
            [
                PathBuf::from("/t/a"),
                PathBuf::from("/t/a.z"),
                PathBuf::from("/t/a.y")
            ]
        );
    }

    #[test]
    fn a_kind_that_packs_nothing_hands_the_bytes_on_as_read() {
        let bytes = b"as read".to_vec();
        let kind = Suffix::new("one", ".one");
        assert_eq!(kind.unpack(Path::new("/t/a"), bytes.clone()), Ok(bytes));
    }

    #[test]
    fn a_kind_keeps_the_entry_of_a_gone_file_unless_it_says_otherwise() {
        assert!(!Suffix::new("one", ".one").withdraws_gone());
    }

    #[test]
    fn a_path_takes_another_identity_unless_its_kind_says_otherwise() {
        assert!(!Suffix::new("one", ".one").keeps_identity());
    }

    #[test]
    fn a_refusal_is_an_error_that_displays_its_reason() {
        let refusal = Refusal("not UTF-8 (byte 3)".to_owned());
        assert_eq!(refusal.to_string(), "not UTF-8 (byte 3)");
        let error: &dyn std::error::Error = &refusal;
        assert_eq!(error.to_string(), "not UTF-8 (byte 3)");
    }
}
