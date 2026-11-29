use std::path::{Path, PathBuf};

pub trait Listed {
    fn phrase(&self) -> &str;
    fn folders(&self) -> Vec<PathBuf>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub given: PathBuf,
    pub canonical: PathBuf,
    pub app: Option<String>,
}

pub fn folders(
    apps: &[&dyn Listed],
    usual: &[PathBuf],
    taken: &[PathBuf],
    look: &dyn Fn(&Path) -> Option<PathBuf>,
) -> Vec<Suggestion> {
    let mut seen = taken.to_vec();
    let listed = apps.iter().flat_map(|app| {
        app.folders()
            .into_iter()
            .map(|path| (path, Some(app.phrase().to_owned())))
    });
    let usual = usual.iter().map(|path| (path.clone(), None));
    let mut found = Vec::new();
    for (given, app) in listed.chain(usual) {
        let Some(canonical) = look(&given) else {
            continue;
        };
        if seen.contains(&canonical) {
            continue;
        }
        seen.push(canonical.clone());
        found.push(Suggestion {
            given,
            canonical,
            app,
        });
    }
    found
}
