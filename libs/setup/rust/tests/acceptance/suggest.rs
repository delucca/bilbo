use std::cell::RefCell;
use std::path::{Path, PathBuf};

use bilbo_setup::suggest::{Listed, Suggestion, folders};

struct App(Vec<&'static str>);

impl Listed for App {
    fn phrase(&self) -> &str {
        "an Obsidian vault"
    }

    fn folders(&self) -> Vec<PathBuf> {
        self.0.iter().map(PathBuf::from).collect()
    }
}

fn looks(path: &Path) -> Option<PathBuf> {
    match path.to_str()? {
        "/home/me/vault" => Some(PathBuf::from("/home/me/vault")),
        "/home/me/link" => Some(PathBuf::from("/home/me/target")),
        "/home/me/notes" | "/home/me/Notes" => Some(PathBuf::from("/home/me/Notes")),
        "/home/me/shed" => Some(PathBuf::from("/home/me/shed")),
        "/home/me/bilbo" => Some(PathBuf::from("/home/me/bilbo")),
        _ => None,
    }
}

fn paths(texts: &[&str]) -> Vec<PathBuf> {
    texts.iter().map(PathBuf::from).collect()
}

#[test]
fn the_suggestions_are_each_apps_folders_then_the_usual_ones_that_are_there() {
    let app = App(vec!["/home/me/link", "/home/me/vault", "/home/me/missing"]);
    let found = folders(
        &[&app],
        &paths(&["/home/me/shed", "/home/me/absent"]),
        &[],
        &looks,
    );
    let said = Some("an Obsidian vault".to_owned());
    assert_eq!(
        found,
        [
            Suggestion {
                given: PathBuf::from("/home/me/link"),
                canonical: PathBuf::from("/home/me/target"),
                app: said.clone(),
            },
            Suggestion {
                given: PathBuf::from("/home/me/vault"),
                canonical: PathBuf::from("/home/me/vault"),
                app: said,
            },
            Suggestion {
                given: PathBuf::from("/home/me/shed"),
                canonical: PathBuf::from("/home/me/shed"),
                app: None,
            },
        ]
    );
    let usual = folders(&[], &paths(&["/home/me/notes"]), &[], &looks);
    assert_eq!(usual[0].given, PathBuf::from("/home/me/notes"));
    assert_eq!(usual[0].canonical, PathBuf::from("/home/me/Notes"));
}

#[test]
fn a_look_is_made_for_each_candidate_and_for_nothing_else() {
    let asked = RefCell::new(Vec::new());
    let look = |path: &Path| {
        asked.borrow_mut().push(path.to_path_buf());
        looks(path)
    };
    let found = folders(
        &[],
        &[],
        &paths(&["/home/me/Notes", "/home/me/bilbo"]),
        &look,
    );
    assert!(found.is_empty());
    assert!(asked.borrow().is_empty());
    let app = App(vec!["/home/me/vault"]);
    folders(
        &[&app],
        &paths(&["/home/me/notes", "/home/me/shed"]),
        &paths(&["/home/me/Notes", "/home/me/vault", "/home/me/bilbo"]),
        &look,
    );
    assert_eq!(
        *asked.borrow(),
        paths(&["/home/me/vault", "/home/me/notes", "/home/me/shed"])
    );
}

#[test]
fn a_folder_taken_already_or_given_twice_is_suggested_once_or_not_at_all() {
    let found = folders(
        &[],
        &paths(&["/home/me/notes", "/home/me/Notes", "/home/me/shed"]),
        &[],
        &looks,
    );
    let given: Vec<_> = found.iter().map(|one| one.given.clone()).collect();
    assert_eq!(given, paths(&["/home/me/notes", "/home/me/shed"]));

    let app = App(vec!["/home/me/vault", "/home/me/vault"]);
    let found = folders(
        &[&app],
        &paths(&["/home/me/notes", "/home/me/shed", "/home/me/bilbo"]),
        &paths(&["/home/me/Notes", "/home/me/vault", "/home/me/bilbo"]),
        &looks,
    );
    let given: Vec<_> = found.iter().map(|one| one.given.clone()).collect();
    assert_eq!(given, paths(&["/home/me/shed"]));
}
