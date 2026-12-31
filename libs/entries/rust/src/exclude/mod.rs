//! What bilbo never keeps and never sends. The only code that judges with the rules.

use std::io;
use std::path::{Component, Path, PathBuf};

use bilbo_settings::fault;
use bilbo_store::entries::{Entries, Generation, RecordRange, StoreError};
use bilbo_store::id::Id;
use bilbo_store::labels::CaptureLabel;

use crate::files::{At, Files, at};
use crate::forget::Forgotten;
use crate::kind::{Claim, Fields, Kind, Refusal};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    Path(PathBuf),
    Field { name: String, values: Vec<String> },
}

#[derive(Debug, Default)]
pub struct Rules {
    paths: Vec<PathRule>,
    fields: Vec<FieldRule>,
}

#[derive(Debug)]
struct PathRule {
    written: PathBuf,
    resolved: PathBuf,
    unfound: Option<String>,
}

#[derive(Debug)]
struct FieldRule {
    name: String,
    folded: String,
    /// Each as folded and as written.
    values: Vec<(String, String)>,
}

/// For a caller with no rule. A static, since a temporary would not outlive a `Plan`.
pub static NONE: Rules = Rules {
    paths: Vec::new(),
    fields: Vec::new(),
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Clear,
    /// The words that name the rule.
    Excluded(String),
    /// Why nobody can say.
    Untold(String),
}

fn fold(text: &str) -> String {
    text.trim().to_lowercase()
}

impl Rules {
    #[must_use]
    pub fn new(rules: &[Rule], files: &dyn Files) -> Rules {
        let mut made = Rules::default();
        for rule in rules {
            match rule {
                Rule::Path(written) => {
                    let (resolved, unfound) = resolve(written, files);
                    made.paths.push(PathRule {
                        written: written.clone(),
                        resolved,
                        unfound,
                    });
                }
                Rule::Field { name, values } => made.fields.push(FieldRule {
                    folded: fold(name),
                    name: name.clone(),
                    values: values
                        .iter()
                        .map(|value| (fold(value), value.clone()))
                        .collect(),
                }),
            }
        }
        made
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.fields.is_empty()
    }

    pub(crate) fn has_fields(&self) -> bool {
        !self.fields.is_empty()
    }

    pub fn unfound(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.paths.iter().filter_map(|rule| {
            rule.unfound
                .as_deref()
                .map(|why| (rule.written.as_path(), why))
        })
    }

    /// The path of the first rule that names `path` or a folder above it, as written.
    #[must_use]
    pub fn over(&self, path: &Path) -> Option<&Path> {
        self.paths
            .iter()
            .find(|rule| path.starts_with(&rule.written) || path.starts_with(&rule.resolved))
            .map(|rule| rule.written.as_path())
    }

    #[must_use]
    pub fn path(&self, path: &Path) -> Verdict {
        self.over(path).map_or(Verdict::Clear, |rule| {
            Verdict::Excluded(format!("exclude names the path {}", rule.display()))
        })
    }

    #[must_use]
    pub fn claim(&self, claim: &Claim) -> Verdict {
        std::iter::once(claim.label())
            .chain(claim.files().iter().map(PathBuf::as_path))
            .chain(claim.belongs_to())
            .chain(claim.owner_files().iter().map(PathBuf::as_path))
            .map(|path| self.path(path))
            .find(|verdict| *verdict != Verdict::Clear)
            .unwrap_or(Verdict::Clear)
    }

    #[must_use]
    pub fn reads(&self, kind: &dyn Kind) -> bool {
        !self.fields.is_empty() && kind.fields().is_some()
    }

    #[must_use]
    pub fn document(&self, kind: &dyn Kind, bytes: &[u8]) -> Verdict {
        let Some(read) = kind.fields().filter(|_| !self.fields.is_empty()) else {
            return Verdict::Clear;
        };
        match read(bytes) {
            Fields::Told(told) => {
                for rule in &self.fields {
                    let held = told
                        .iter()
                        .filter(|field| fold(&field.name) == rule.folded)
                        .flat_map(|field| &field.values)
                        .find_map(|value| {
                            let value = fold(value);
                            rule.values.iter().find(|(folded, _)| *folded == value)
                        });
                    if let Some((_, value)) = held {
                        return Verdict::Excluded(format!(
                            "exclude names the field {} with the value {value}",
                            rule.name
                        ));
                    }
                }
                Verdict::Clear
            }
            Fields::Untold { reason, text } => {
                let text = text.to_lowercase();
                if self
                    .fields
                    .iter()
                    .any(|rule| is_written(&text, &rule.folded))
                {
                    Verdict::Untold(reason)
                } else {
                    Verdict::Clear
                }
            }
        }
    }

    /// A file kept as a page: any text can open with frontmatter, whatever its format, and a PDF
    /// cannot.
    #[must_use]
    pub fn page(&self, kinds: &[Box<dyn Kind>], bytes: &[u8]) -> Verdict {
        if bytes.starts_with(b"%PDF-") {
            return Verdict::Clear;
        }
        kinds
            .iter()
            .map(|kind| self.document(&**kind, bytes))
            .find(|verdict| *verdict != Verdict::Clear)
            .unwrap_or(Verdict::Clear)
    }
}

pub(crate) fn path_of(id: Id, label: &CaptureLabel) -> Option<PathBuf> {
    match Forgotten::read(id, label) {
        Some(forgotten) => forgotten.had.path().map(Path::to_path_buf),
        None => label.path().map(Path::to_path_buf),
    }
}

fn kind_of<'k>(kinds: &'k [Box<dyn Kind>], name: &str) -> Option<&'k dyn Kind> {
    kinds
        .iter()
        .find(|kind| kind.name() == name)
        .map(|kind| &**kind)
}

/// The file's content as the walk reads it; `None` when no file of that path can be read.
pub(crate) fn content(
    kind: &dyn Kind,
    files: &dyn Files,
    path: &Path,
) -> Option<Result<Vec<u8>, Refusal>> {
    if at(files, path) != At::File {
        return None;
    }
    let bytes = files.read(path).ok()?;
    Some(kind.unpack(path, bytes))
}

fn on_disk(rules: &Rules, kind: &dyn Kind, files: &dyn Files, path: &Path) -> Option<Verdict> {
    Some(match content(kind, files, path)? {
        Ok(bytes) => rules.document(kind, &bytes),
        Err(refusal) => Verdict::Untold(refusal.to_string()),
    })
}

/// The `id` a file of this path would give with these bytes.
pub(crate) fn proposed(kind: &dyn Kind, path: &Path, bytes: &[u8]) -> Option<Id> {
    kind.propose(&Claim::file(path.to_path_buf()), bytes, &|_| None)
        .id
}

/// The text of the newest generation that holds records.
pub(crate) fn last_text(entries: &dyn Entries, id: Id) -> Result<Option<Vec<u8>>, StoreError> {
    let Some((mut generation, mut count)) = entries.extent(id, None)? else {
        return Ok(None);
    };
    while count == 0 && generation.0 > 1 {
        let Some(before) = entries.extent(id, Some(Generation(generation.0 - 1)))? else {
            break;
        };
        (generation, count) = before;
    }
    if count == 0 {
        return Ok(None);
    }
    let records = entries.read(id, generation, RecordRange { first: 1, count })?;
    Ok(Some(records.concat()))
}

/// What the newest generation that holds records says.
fn kept(
    rules: &Rules,
    kind: &dyn Kind,
    entries: &dyn Entries,
    id: Id,
) -> Result<Verdict, StoreError> {
    Ok(last_text(entries, id)?.map_or(Verdict::Clear, |text| rules.document(kind, &text)))
}

/// A kept entry as a pass judges it: by its path, else by its file as it is now, else by the text it
/// kept last. A doubt is never a reason to forget, so `Untold` stays `Untold`.
pub fn entry(
    rules: &Rules,
    kinds: &[Box<dyn Kind>],
    files: &dyn Files,
    entries: &dyn Entries,
    id: Id,
    label: &CaptureLabel,
) -> Result<Verdict, StoreError> {
    let Some(path) = path_of(id, label) else {
        return Ok(Verdict::Clear);
    };
    let named = rules.path(&path);
    if named != Verdict::Clear || rules.fields.is_empty() {
        return Ok(named);
    }
    let Some(meta) = entries.meta(id)? else {
        return Ok(Verdict::Clear);
    };
    let Some(kind) = kind_of(kinds, &meta.kind).filter(|kind| rules.reads(*kind)) else {
        return Ok(Verdict::Clear);
    };
    Ok(match on_disk(rules, kind, files, &path) {
        Some(Verdict::Untold(why)) => match kept(rules, kind, entries, id)? {
            excluded @ Verdict::Excluded(_) => excluded,
            _ => Verdict::Untold(why),
        },
        Some(judged) => judged,
        None => kept(rules, kind, entries, id)?,
    })
}

/// Why nothing of a kept entry may be sent to a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsent {
    /// A rule names it, or nobody can say that none does.
    LeftOut,
    /// The file the rules would be asked about is gone or cannot be read.
    NoFile,
}

impl Unsent {
    #[must_use]
    pub fn words(self) -> &'static str {
        match self {
            Unsent::LeftOut => "exclude leaves it out",
            Unsent::NoFile => "exclude cannot be asked, since its file is gone or cannot be read",
        }
    }
}

/// `None` when the entry may be sent. A doubt is reason enough not to, and so is a file that is gone
/// for a kind whose gone file is a gone document, since it may have moved under a rule.
pub fn unsendable(
    rules: &Rules,
    kinds: &[Box<dyn Kind>],
    files: &dyn Files,
    entries: &dyn Entries,
    id: Id,
) -> Result<Option<Unsent>, StoreError> {
    if rules.is_empty() {
        return Ok(None);
    }
    // A withdrawn entry has nothing to send, and its summary is still to be retired.
    if entries
        .extent(id, None)?
        .is_some_and(|(_, records)| records == 0)
    {
        return Ok(None);
    }
    let Some(meta) = entries.meta(id)? else {
        return Ok(None);
    };
    let Some(path) = meta
        .labels
        .capture
        .as_ref()
        .and_then(|label| path_of(id, label))
    else {
        return Ok(None);
    };
    if rules.path(&path) != Verdict::Clear {
        return Ok(Some(Unsent::LeftOut));
    }
    let Some(kind) = kind_of(kinds, &meta.kind) else {
        return Ok(None);
    };
    if kind.withdraws_gone() && at(files, &path) != At::File {
        return Ok(Some(Unsent::NoFile));
    }
    // A note's file is asked whose it is under any rule: its own may have moved under a path rule.
    if !rules.reads(kind) && !kind.withdraws_gone() {
        return Ok(None);
    }
    let file = content(kind, files, &path);
    let clear = match &file {
        Some(Ok(bytes)) => rules.document(kind, bytes) == Verdict::Clear,
        Some(Err(_)) => false,
        None if kind.withdraws_gone() => return Ok(Some(Unsent::NoFile)),
        None => true,
    };
    let text = last_text(entries, id)?;
    let kept = text
        .as_ref()
        .is_none_or(|text| rules.document(kind, text) == Verdict::Clear);
    // The path can come to hold another note's file, which says nothing about this entry's own.
    let others = text.is_some_and(|text| proposed(kind, &path, &text) == Some(id))
        && matches!(&file, Some(Ok(bytes)) if proposed(kind, &path, bytes) != Some(id));
    Ok((!clear || !kept || others).then_some(Unsent::LeftOut))
}

/// Whether `text` holds the name as a key, with `:` or `=` since it may be no YAML. The bare word is
/// not enough: a `---` can be a rule across a page.
fn is_written(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(at, _)| {
        let rest = &text[at + name.len()..];
        rest.strip_prefix(['"', '\''])
            .unwrap_or(rest)
            .trim_start()
            .starts_with([':', '='])
    })
}

/// The path as the disk spells it, which is how a label spells it. What is not there stands on its
/// nearest folder that is, so a rule can name a folder before it is made or mounted.
fn resolve(path: &Path, files: &dyn Files) -> (PathBuf, Option<String>) {
    for above in path.ancestors() {
        match files.canonical(above) {
            Ok(mut resolved) => {
                let rest = path.strip_prefix(above).unwrap_or(Path::new(""));
                let missing = !rest.as_os_str().is_empty();
                for component in rest.components() {
                    match component {
                        Component::ParentDir => {
                            resolved.pop();
                        }
                        Component::CurDir => {}
                        other => resolved.push(other),
                    }
                }
                return (resolved, missing.then(|| NOT_THERE.to_owned()));
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) => {}
            Err(error) => return (path.to_path_buf(), Some(fault::words(&error))),
        }
    }
    (path.to_path_buf(), Some(NOT_THERE.to_owned()))
}

const NOT_THERE: &str = "no such file or folder";

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{NONE, Rule, Rules, Verdict};
    use crate::files::{Files, Memory};
    use crate::kind::{Claim, Claims, Field, Fields, Kind, Proposal, Refusal};
    use bilbo_store::id::Id;

    /// A document of one `name=value` a line, or `?` and what could not be told.
    struct Lines;

    fn lines(bytes: &[u8]) -> Fields {
        let text = String::from_utf8_lossy(bytes).into_owned();
        if let Some(text) = text.strip_prefix('?') {
            return Fields::Untold {
                reason: "it cannot be told".into(),
                text: text.into(),
            };
        }
        Fields::Told(
            text.lines()
                .filter_map(|line| line.split_once('='))
                .map(|(name, value)| Field {
                    name: name.into(),
                    values: vec![value.into()],
                })
                .collect(),
        )
    }

    impl Kind for Lines {
        fn name(&self) -> &'static str {
            "lines"
        }

        fn claims(&self, _: &dyn Files, _: &Path) -> Claims {
            Claims::default()
        }

        fn split(&self, bytes: &[u8]) -> Result<Vec<usize>, Refusal> {
            Ok(vec![bytes.len()])
        }

        fn propose(&self, _: &Claim, _: &[u8], _: &dyn Fn(&Path) -> Option<Id>) -> Proposal {
            Proposal::default()
        }

        fn fields(&self) -> Option<fn(&[u8]) -> Fields> {
            Some(lines)
        }
    }

    fn paths(rules: &[&str], files: &Memory) -> Rules {
        let rules: Vec<Rule> = rules.iter().map(|path| Rule::Path(path.into())).collect();
        Rules::new(&rules, files)
    }

    fn field(name: &str, values: &[&str]) -> Rule {
        Rule::Field {
            name: name.into(),
            values: values.iter().map(|&value| value.to_owned()).collect(),
        }
    }

    fn excluded(rules: &Rules, path: &str) -> bool {
        matches!(rules.path(Path::new(path)), Verdict::Excluded(_))
    }

    #[test]
    fn a_path_rule_covers_whole_components_alone() {
        let files = Memory::new().folder("/v/private").folder("/v/private-old");
        let rules = paths(&["/v/private"], &files);
        assert!(excluded(&rules, "/v/private"));
        assert!(excluded(&rules, "/v/private/a.md"));
        assert!(excluded(&rules, "/v/private/deep/a.md"));
        assert!(!excluded(&rules, "/v/private-old/a.md"));
        assert!(!excluded(&rules, "/v/a.md"));
        assert_eq!(
            rules.path(Path::new("/v/private/a.md")),
            Verdict::Excluded("exclude names the path /v/private".into())
        );
        assert_eq!(rules.unfound().count(), 0);
    }

    #[test]
    fn a_rule_through_a_link_covers_what_the_link_names() {
        let files = Memory::new()
            .folder("/disk/private")
            .alias("/home/link", "/disk/private");
        let rules = paths(&["/home/link"], &files);
        assert!(excluded(&rules, "/disk/private/a.md"));
        assert!(excluded(&rules, "/home/link/a.md"));
        assert_eq!(
            rules.path(Path::new("/disk/private/a.md")),
            Verdict::Excluded("exclude names the path /home/link".into())
        );
    }

    #[test]
    fn a_rule_for_a_folder_that_is_not_there_still_covers_its_labels() {
        let files = Memory::new().folder("/disk/v").alias("/home/v", "/disk/v");
        let rules = paths(&["/home/v/later/private"], &files);
        assert!(excluded(&rules, "/disk/v/later/private/a.md"));
        assert_eq!(
            rules.unfound().collect::<Vec<_>>(),
            [(Path::new("/home/v/later/private"), "no such file or folder")]
        );
        let up = paths(&["/home/v/later/../private"], &files);
        assert!(excluded(&up, "/disk/v/private/a.md"));
    }

    #[test]
    fn a_rule_path_that_cannot_be_looked_at_is_kept_as_spelt_and_said() {
        let files = Memory::new().denied("/locked/private");
        let rules = paths(&["/locked/private"], &files);
        assert!(excluded(&rules, "/locked/private/a.md"));
        let said: Vec<(&Path, &str)> = rules.unfound().collect();
        assert_eq!(said.len(), 1);
        assert_ne!(said[0].1, "no such file or folder");
    }

    #[test]
    fn a_rule_through_a_link_to_nothing_is_kept_as_spelt_and_said() {
        let files = Memory::new()
            .folder("/home")
            .alias("/home/link", "/disk/gone");
        let rules = paths(&["/home/link"], &files);
        assert!(excluded(&rules, "/home/link/a.md"));
        assert_eq!(rules.unfound().count(), 1);
    }

    #[test]
    fn no_rule_asks_the_disk_nothing_and_judges_everything_clear() {
        let rules = Rules::new(&[], &Memory::new().denied("/"));
        assert!(rules.is_empty());
        assert!(NONE.is_empty());
        assert!(!rules.reads(&Lines));
        assert_eq!(rules.path(Path::new("/v/a")), Verdict::Clear);
        assert_eq!(
            rules.document(&Lines, b"sensitivity=restricted"),
            Verdict::Clear
        );
    }

    #[test]
    fn a_claim_is_judged_by_its_label_its_files_and_what_it_belongs_to() {
        let files = Memory::new();
        let claim = Claim::file(PathBuf::from("/t/a"))
            .or(PathBuf::from("/t/packed/a.z"))
            .belonging_to(PathBuf::from("/t/parent/main"));
        for rule in ["/t/a", "/t/packed/a.z", "/t/packed", "/t/parent"] {
            assert!(
                matches!(paths(&[rule], &files).claim(&claim), Verdict::Excluded(_)),
                "{rule}"
            );
        }
        assert_eq!(paths(&["/t/b"], &files).claim(&claim), Verdict::Clear);
    }

    #[test]
    fn names_and_values_compare_without_case_or_space_and_are_said_as_written() {
        let rules = Rules::new(
            &[field("Sensitivity", &["secret", "Restricted"])],
            &Memory::new(),
        );
        assert_eq!(
            rules.document(&Lines, b" SENSITIVITY = rEstricted "),
            Verdict::Excluded(
                "exclude names the field Sensitivity with the value Restricted".into()
            )
        );
        for clear in [
            &b"sensitivity=public"[..],
            b"other=restricted",
            b"sensitivity=restricted data",
        ] {
            assert_eq!(rules.document(&Lines, clear), Verdict::Clear);
        }
    }

    #[test]
    fn a_document_that_cannot_be_told_is_doubted_only_when_it_writes_a_ruled_name() {
        let rules = Rules::new(&[field("status", &["private"])], &Memory::new());
        for doubted in [
            "?status: x",
            "?\"Status\" : x",
            "?'status':",
            "?a\nstatus\n: x",
            "?status = 1",
            "?\"status\"\n=1",
        ] {
            assert_eq!(
                rules.document(&Lines, doubted.as_bytes()),
                Verdict::Untold("it cannot be told".into()),
                "{doubted}"
            );
        }
        for clear in [
            "?the prototype status of it",
            "?statuses: 1",
            "?status, x",
            "?",
        ] {
            assert_eq!(
                rules.document(&Lines, clear.as_bytes()),
                Verdict::Clear,
                "{clear}"
            );
        }
    }

    #[test]
    fn only_a_field_rule_reads_a_document() {
        let files = Memory::new().folder("/v");
        assert!(!paths(&["/v"], &files).reads(&Lines));
        assert!(Rules::new(&[field("a", &["b"])], &files).reads(&Lines));
        assert!(
            !Rules::new(&[field("a", &["b"])], &files)
                .reads(&crate::fake::Suffix::new("one", ".one"))
        );
    }
}
