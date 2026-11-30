use std::collections::BTreeMap;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use super::screen::{Linked, Looks, Now, Probed, State, Table};
use super::texts;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal(pub String, pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub canonical: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    pub names: Vec<Entry>,
    pub stopped: bool,
}

impl Listing {
    pub fn under(base: &Path, names: &[&str], stopped: bool) -> Listing {
        Listing {
            names: names
                .iter()
                .map(|name| Entry {
                    name: (*name).to_owned(),
                    canonical: base.join(name),
                })
                .collect(),
            stopped,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Admit {
    Fits,
    Guarded(String),
    Refused(Refusal),
}

pub fn resolve(path: &Path) -> PathBuf {
    let mut parts: Vec<&std::ffi::OsStr> = Vec::new();
    for part in path.components() {
        match part {
            std::path::Component::Normal(name) => parts.push(name),
            std::path::Component::ParentDir => {
                parts.pop();
            }
            _ => {}
        }
    }
    let mut out = PathBuf::from("/");
    out.extend(parts);
    out
}

pub fn expand(home: &Path, text: &str) -> PathBuf {
    let path = if text == "~" {
        home.to_path_buf()
    } else if let Some(rest) = text.strip_prefix("~/") {
        home.join(rest.trim_start_matches('/'))
    } else {
        PathBuf::from(text)
    };
    let bytes = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str());
    if bytes.len() > 1 && bytes.ends_with(b"/") {
        PathBuf::from(std::ffi::OsStr::from_bytes(&bytes[..bytes.len() - 1]))
    } else {
        path
    }
}

pub fn shown(home: &Path, path: &Path) -> String {
    if path == home {
        return "~".to_owned();
    }
    if home == Path::new("/") {
        return path.to_string_lossy().into_owned();
    }
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.to_string_lossy()),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

pub fn guarded_by_text(looks: &dyn Looks, path: &Path) -> Option<String> {
    looks.kept_out(&resolve(path))
}

pub fn leads_into_guard(
    kept_out: &dyn Fn(&Path) -> Option<String>,
    resolved: &Path,
    target: &Path,
) -> Option<String> {
    let leads = if target.is_absolute() {
        resolve(target)
    } else {
        resolve(&resolved.parent().unwrap_or(Path::new("/")).join(target))
    };
    kept_out(&leads)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Guard {
    Free,
    Place(String),
    Unknown,
}

pub fn guarded_with_link(looks: &dyn Looks, path: &Path) -> Guard {
    if let Some(place) = guarded_by_text(looks, path) {
        return Guard::Place(place);
    }
    let resolved = resolve(path);
    match looks.link(&resolved) {
        Linked::No => Guard::Free,
        Linked::Unknown => Guard::Unknown,
        Linked::To(target) => leads_into_guard(&|at| looks.kept_out(at), &resolved, &target)
            .map_or(Guard::Free, Guard::Place),
    }
}

fn pair((first, second): (String, String)) -> Refusal {
    Refusal(first, second)
}

fn has_control(path: &Path) -> bool {
    path.to_string_lossy().chars().any(char::is_control)
}

pub fn tables(looks: &dyn Looks, follows: &[bilbo_entries::follows::Follow]) -> Vec<Table> {
    follows
        .iter()
        .map(|follow| {
            let kind = follow.kind.clone();
            let spelled = resolve(&follow.path);
            let left = |path: PathBuf| Table {
                path,
                kind: kind.clone(),
                folder: false,
                guarded: true,
            };
            match guarded_with_link(looks, &follow.path) {
                Guard::Place(_) | Guard::Unknown => return left(spelled),
                Guard::Free => {}
            }
            match looks.probe(&spelled) {
                Probed::Folder(found) if guarded_by_text(looks, &found).is_some() => left(found),
                Probed::Folder(found) => Table {
                    path: found,
                    kind,
                    folder: true,
                    guarded: false,
                },
                _ => Table {
                    path: looks.canonical(&follow.path),
                    kind,
                    folder: false,
                    guarded: false,
                },
            }
        })
        .collect()
}

pub fn admit(looks: &dyn Looks, now: &Now, tables: &[Table], canonical: &Path) -> Admit {
    if canonical == now.home {
        return Admit::Refused(pair(texts::refuse_home()));
    }
    if let Some(place) = looks.kept_out(canonical) {
        return Admit::Guarded(place);
    }
    if canonical.to_str().is_none() || has_control(canonical) {
        return Admit::Refused(pair(texts::refuse_control()));
    }
    if canonical.starts_with(&now.root_id) {
        return Admit::Refused(pair(texts::refuse_root(&shown(&now.home, &now.root))));
    }
    if let Some(notes) = &now.notes
        && (canonical.starts_with(notes) || notes.starts_with(canonical))
    {
        return Admit::Refused(pair(texts::refuse_notes(&shown(&now.home, notes))));
    }
    for table in tables {
        if table.path == canonical && table.kind.as_deref() != Some(now.markdown.as_str()) {
            let kind = match &table.kind {
                Some(kind) if *kind == now.session => texts::Used::Sessions,
                Some(kind) => texts::Used::Kind(kind.clone()),
                None => texts::Used::Other,
            };
            return Admit::Refused(pair(texts::refuse_kind(&kind)));
        }
    }
    Admit::Fits
}

pub fn start_path(looks: &dyn Looks, now: &Now, text: &str) -> Result<PathBuf, Refusal> {
    let path = expand(&now.home, text);
    if !path.is_absolute() {
        return Err(pair(texts::refuse_start()));
    }
    if path == now.home {
        return Err(pair(texts::refuse_home()));
    }
    if let Some(place) = guarded_by_text(looks, &path) {
        return Err(pair(texts::refuse_outside(&place)));
    }
    Ok(resolve(&path))
}

pub fn after_probe(
    looks: &dyn Looks,
    now: &Now,
    tables: &[Table],
    probed: Probed,
    held: &[PathBuf],
    checked: &[PathBuf],
) -> Result<PathBuf, Refusal> {
    match probed {
        Probed::Nothing => Err(pair(texts::refuse_missing())),
        Probed::Unreadable => Err(pair(texts::refuse_unreadable())),
        Probed::Guarded(place) => Err(pair(texts::refuse_outside(&place))),
        Probed::File(folder) => {
            let name = shown(&now.home, &folder);
            let place = if checked.contains(&folder) {
                texts::FileAt::Checked
            } else if held.contains(&folder) {
                texts::FileAt::Listed
            } else {
                texts::FileAt::Free
            };
            Err(pair(texts::refuse_file(place, &name)))
        }
        Probed::Folder(canonical) => match admit(looks, now, tables, &canonical) {
            Admit::Fits => Ok(canonical),
            Admit::Guarded(place) => Err(pair(texts::refuse_outside(&place))),
            Admit::Refused(refusal) => Err(refusal),
        },
    }
}

pub fn folder_of(now: &Now, text: &str) -> Option<PathBuf> {
    if text.is_empty() || (!text.contains('/') && text.starts_with('~')) {
        return None;
    }
    match text.rsplit_once('/') {
        None => Some(now.home.clone()),
        Some(("", _)) => Some(PathBuf::from("/")),
        Some((here, _)) => {
            if !(here.starts_with('/') || here == "~" || here.starts_with("~/")) {
                return None;
            }
            Some(resolve(&expand(&now.home, &format!("{here}/"))))
        }
    }
}

fn prefix_of(text: &str) -> &str {
    text.rsplit_once('/').map_or(text, |(_, prefix)| prefix)
}

pub struct Hit {
    pub name: String,
    pub path: PathBuf,
}

pub fn matches(
    now: &Now,
    listings: &BTreeMap<PathBuf, Listing>,
    text: &str,
    held: &[PathBuf],
) -> Vec<Hit> {
    let Some(base) = folder_of(now, text) else {
        return Vec::new();
    };
    let Some(listing) = listings.get(&base) else {
        return Vec::new();
    };
    let prefix = prefix_of(text);
    let low = prefix.to_lowercase();
    let mut hits: Vec<(u8, String, String, PathBuf)> = Vec::new();
    for entry in &listing.names {
        let name = &entry.name;
        let path = base.join(name);
        if name.is_empty()
            || name.contains('/')
            || name.chars().any(char::is_control)
            || held.contains(&path)
            || held.contains(&entry.canonical)
        {
            continue;
        }
        if name.starts_with('.') && !prefix.starts_with('.') {
            continue;
        }
        let lower = name.to_lowercase();
        let mut letters = lower.chars();
        if !low
            .chars()
            .all(|wanted| letters.any(|found| found == wanted))
        {
            continue;
        }
        let words_start = lower
            .split([' ', '_', '-'])
            .any(|word| word.starts_with(&low));
        let rank = if lower.starts_with(&low) {
            0
        } else if words_start {
            1
        } else {
            2
        };
        hits.push((rank, lower, name.clone(), path));
    }
    hits.sort();
    hits.into_iter()
        .map(|(_, _, name, path)| Hit { name, path })
        .collect()
}

pub fn shown_hits(hits: &[Hit], most: usize, refused: bool, text: &str) -> usize {
    if text.is_empty() || refused {
        0
    } else {
        hits.len().min(most)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Ghost {
    None,
    Rest(String),
    Arrow(String),
}

pub fn completion(now: &Now, text: &str, hit: Option<&Hit>) -> Ghost {
    let prefix = prefix_of(text);
    let Some(hit) = hit else {
        return Ghost::None;
    };
    if prefix.is_empty() {
        return Ghost::None;
    }
    if (text.starts_with("~/") || text.starts_with('/')) && hit.name.starts_with(prefix) {
        return Ghost::Rest(format!("{}/", &hit.name[prefix.len()..]));
    }
    Ghost::Arrow(format!("{}/", shown(&now.home, &hit.path)))
}

pub fn state_hits(s: &State) -> Vec<Hit> {
    let held: Vec<PathBuf> = s.rows.iter().filter_map(|row| row.path.clone()).collect();
    matches(&s.now, &s.listings, &s.text, &held)
}

pub fn wanted(s: &State, looks: &dyn Looks) -> Option<PathBuf> {
    let base = folder_of(&s.now, &s.text)?;
    if s.listings.contains_key(&base) || s.asked.contains(&base) {
        return None;
    }
    if guarded_by_text(looks, &base).is_some() {
        return None;
    }
    Some(base)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Listing, Refusal};
    use crate::console::keys::Key;
    use crate::setup::draw::render;
    use crate::setup::machine::{Flags, Machine, go, opened, plain_view};
    use crate::setup::screen::{Input, Probed, State, step};

    fn world() -> Machine {
        Machine::new(Flags::default())
    }

    fn refused(m: &Machine, text: &str) -> Option<Refusal> {
        refused_in(m, m.now(false), text)
    }

    fn refused_in(m: &Machine, now: crate::setup::screen::Now, text: &str) -> Option<Refusal> {
        go(m, now, &["enter", "y", "down", "down", text, "enter"]).err
    }

    fn pair(first: &str, second: &str) -> Option<Refusal> {
        Some(Refusal(first.to_owned(), second.to_owned()))
    }

    fn at(path: &str) -> PathBuf {
        PathBuf::from(path)
    }

    fn typing(m: &Machine, s: State, text: &str) -> State {
        text.chars().fold(s, |s, c| {
            crate::setup::machine::settle(step(s, m, Input::Key(Key::Char(c))).0, m, None)
        })
    }

    #[test]
    fn a_listing_that_stopped_at_its_bound_says_so() {
        let m = world();
        let mut s = m.to_add(&[]);
        s.listings.insert(
            at("/Users/you"),
            Listing::under(&at("/Users/you"), &["Music", "Pictures"], true),
        );
        let s = typing(&m, s, "~/");
        let rows = opened(&s);
        assert!(rows.contains(
            &"│      the list may be incomplete · type the full path and press Enter".to_owned()
        ));
        assert!(!rows.iter().any(|row| row.contains("more: type to narrow")));
        let ascii = render(&s, &crate::console::view::View::PLAIN);
        assert!(
            ascii
                .open
                .iter()
                .any(|row| row.contains("incomplete | type the full path"))
        );

        let mut s = m.to_add(&[]);
        s.listings.insert(
            at("/Users/you"),
            Listing::under(&at("/Users/you"), &["Music"], true),
        );
        let s = typing(&m, s, "~/zz");
        assert!(opened(&s).contains(
            &"│      the list may be incomplete · type the full path and press Enter".to_owned()
        ));
    }

    #[test]
    fn the_home_itself_is_a_tilde_also_when_the_home_is_the_root() {
        assert_eq!(super::shown(Path::new("/"), Path::new("/")), "~");
        assert_eq!(
            super::shown(Path::new("/"), Path::new("/a-file")),
            "/a-file"
        );
        assert_eq!(
            super::shown(Path::new("/home/me"), Path::new("/home/me")),
            "~"
        );
        assert_eq!(
            super::shown(Path::new("/home/me"), Path::new("/home/me/x")),
            "~/x"
        );
    }

    #[test]
    fn the_most_matches_shown_is_the_key() {
        use std::os::unix::ffi::OsStringExt;
        let m = world();
        let mut now = m.now(false);
        now.most = 3;
        let s = go(&m, now, &["enter", "y", "down", "down", "~/"]);
        let rows = opened(&s);
        let shown = rows
            .iter()
            .filter(|row| row.starts_with("│      ") && row.ends_with('/') || row.ends_with("/  ‹"))
            .count();
        assert_eq!(shown, 3);
        assert!(rows.contains(&"│      4 more: type to narrow the list".to_owned()));
        let home = PathBuf::from("/Users/you");
        assert_eq!(super::expand(&home, "~//tmp"), at("/Users/you/tmp"));
        assert_eq!(super::expand(&home, "~///"), at("/Users/you"));
        let odd = PathBuf::from(std::ffi::OsString::from_vec(b"/Users/yo\xff".to_vec()));
        let lookalike = PathBuf::from("/Users/yo\u{fffd}/x");
        assert_eq!(super::shown(&odd, &lookalike), "/Users/yo\u{fffd}/x");
        assert_eq!(super::shown(&odd, &odd.join("x")), "~/x");
        assert_eq!(
            super::shown(&home, &at("/Users/younger/x")),
            "/Users/younger/x"
        );
        assert_eq!(super::shown(&home, &home), "~");
    }

    #[test]
    fn each_row_of_enter_in_its_order() {
        let m = world();
        *m.suggestions.borrow_mut() = Some(Vec::new());
        m.probes.borrow_mut().extend([
            (at("/Users/you/locked"), Probed::Unreadable),
            (at("/Users/you/linkhome"), Probed::Folder(at("/Users/you"))),
            (
                at("/Users/you/sneaky"),
                Probed::Folder(at("/Users/you/Documents/vault")),
            ),
            (at("/Users/you/ctl"), Probed::Folder(at("/Users/you/ct\tl"))),
            (
                at("/Users/you/store"),
                Probed::Folder(at("/Users/you/.local/share/bilbo/x")),
            ),
            (
                at("/Users/you/agents"),
                Probed::Folder(at("/Users/you/agents/sub")),
            ),
            (at("/Users/you/seen"), Probed::Folder(at("/Users/you/work"))),
            (
                at("/Users/you/sessionsroot"),
                Probed::Folder(at("/Users/you/.claude/projects")),
            ),
            (
                at("/Users/you/othertable"),
                Probed::Folder(at("/Users/you/other")),
            ),
            (
                at("/Users/you/nokind"),
                Probed::Folder(at("/Users/you/loose")),
            ),
        ]);
        let mut now = m.now(false);
        now.notes = Some(at("/Users/you/agents"));
        now.ask = true;
        now.declares = true;
        now.tables = vec![
            crate::setup::screen::Table {
                path: at("/Users/you/.claude/projects"),
                kind: Some("session".to_owned()),
                folder: true,
                guarded: false,
            },
            crate::setup::screen::Table {
                path: at("/Users/you/other"),
                kind: Some("pdf".to_owned()),
                folder: true,
                guarded: false,
            },
            crate::setup::screen::Table {
                path: at("/Users/you/loose"),
                kind: None,
                folder: true,
                guarded: false,
            },
        ];
        let by = |text: &str| refused_in(&m, now.clone(), text);
        assert_eq!(
            by("notes"),
            pair(
                "Start the full path with / or ~/",
                "For example, ~/Field Notes"
            )
        );
        assert_eq!(
            by("~"),
            pair(
                "Choose a folder inside your home folder.",
                "Type a folder name after ~/ and press Enter."
            )
        );
        assert_eq!(
            by("~/Documents/x"),
            pair(
                "Choose a folder outside ~/Documents.",
                "macOS can block background access there."
            )
        );
        assert_eq!(
            by("~/nope"),
            pair(
                "There's no folder at that path.",
                "Check the spelling and try again."
            )
        );
        assert_eq!(
            by("~/Notes/todo.md"),
            pair("That's a file.", "To search its folder, enter ~/Notes")
        );
        assert_eq!(
            by("~/locked"),
            pair(
                "bilbo can't read that folder.",
                "Check its permissions and try again."
            )
        );
        assert_eq!(
            by("~/linkhome"),
            pair(
                "Choose a folder inside your home folder.",
                "Type a folder name after ~/ and press Enter."
            )
        );
        assert_eq!(
            by("~/sneaky"),
            pair(
                "Choose a folder outside ~/Documents.",
                "macOS can block background access there."
            )
        );
        assert_eq!(
            by("~/ctl"),
            pair(
                "That path holds a character bilbo can't keep in its settings.",
                "Rename the part that contains it, or choose another folder."
            )
        );
        assert_eq!(
            by("~/store"),
            pair(
                "Choose a folder outside ~/.local/share/bilbo.",
                "bilbo keeps its own files there."
            )
        );
        m.probes.borrow_mut().insert(
            at("/Users/you/storeinner"),
            Probed::Folder(at("/Users/you/private/store/inner")),
        );
        let mut aliased = now.clone();
        aliased.root_id = at("/Users/you/private/store");
        assert_eq!(
            refused_in(&m, aliased, "~/storeinner"),
            pair(
                "Choose a folder outside ~/.local/share/bilbo.",
                "bilbo keeps its own files there."
            )
        );
        assert_eq!(
            by("~/agents"),
            pair(
                "That folder overlaps your agents' notes.",
                "They are in ~/agents, and bilbo searches them already."
            )
        );
        assert_eq!(
            by("~/sessionsroot"),
            pair(
                "bilbo already uses that folder for sessions.",
                "Choose another folder for your Markdown notes."
            )
        );
        assert_eq!(
            by("~/othertable"),
            pair(
                "bilbo already uses that folder for pdf files.",
                "Choose another folder for your Markdown notes."
            )
        );
        assert_eq!(
            by("~/nokind"),
            pair(
                "bilbo already uses that folder for other files.",
                "Choose another folder for your Markdown notes."
            )
        );
        let ok = go(
            &m,
            now.clone(),
            &["enter", "y", "down", "down", "~/Music", "enter"],
        );
        assert!(ok.err.is_none());
        assert_eq!(
            ok.rows.last().and_then(|row| row.path.clone()),
            Some(at("/Users/you/Music"))
        );
        let again = go(&m, now, &["enter", "y", "down", "down", "~/seen", "enter"]);
        assert!(again.err.is_none());
        assert_eq!(
            again.rows.last().and_then(|row| row.path.clone()),
            Some(at("/Users/you/work"))
        );

        {
            use std::os::unix::ffi::OsStringExt;
            let odd = std::path::PathBuf::from(std::ffi::OsString::from_vec(
                b"/Users/you/caf\xff".to_vec(),
            ));
            let m = world();
            *m.suggestions.borrow_mut() = Some(Vec::new());
            m.probes
                .borrow_mut()
                .insert(at("/Users/you/odd"), Probed::Folder(odd));
            let said = pair(
                "That path holds a character bilbo can't keep in its settings.",
                "Rename the part that contains it, or choose another folder.",
            );
            let s = go(&m, m.now(false), &["enter", "y", "down", "~/odd", "enter"]);
            assert_eq!(s.err, said);
            assert!(s.rows.is_empty());
        }
    }

    #[test]
    fn a_guarded_path_is_refused_with_no_look_at_the_disk() {
        let m = world();
        let s = m.to_add(&[]);
        m.strict.set(true);
        m.links
            .borrow_mut()
            .insert(at("/Users/you/shortcut"), at("/Users/you/Documents/x"));
        for text in ["~/Documents/x", "~/documents/x", "/Volumes/z", "~/shortcut"] {
            let s = typing(&m, s.clone(), text);
            let s = crate::setup::machine::settle(step(s, &m, Input::Key(Key::Enter)).0, &m, None);
            assert!(s.err.is_some(), "{text}");
        }

        let m = world();
        let s = m.to_add(&[]);
        m.probed.borrow_mut().clear();
        m.strict.set(true);
        m.links
            .borrow_mut()
            .insert(at("/Users/you/shortcut"), at("Documents/private"));
        let s = typing(&m, s, "~/shortcut");
        let s = crate::setup::machine::settle(step(s, &m, Input::Key(Key::Enter)).0, &m, None);
        assert_eq!(
            s.err,
            pair(
                "Choose a folder outside ~/Documents.",
                "macOS can block background access there."
            )
        );
        assert!(m.probed.borrow().is_empty());

        let m = world();
        let s = m.to_add(&[]);
        m.links_log.borrow_mut().clear();
        m.links
            .borrow_mut()
            .insert(at("/Users/you/shortcut"), at("Documents/private"));
        let refused = typing(&m, s.clone(), "~/Documents/x");
        let refused =
            crate::setup::machine::settle(step(refused, &m, Input::Key(Key::Enter)).0, &m, None);
        assert!(refused.err.is_some());
        assert!(
            m.links_log.borrow().is_empty(),
            "{:?}",
            m.links_log.borrow()
        );
        let relative = typing(&m, s, "~/shortcut");
        let relative =
            crate::setup::machine::settle(step(relative, &m, Input::Key(Key::Enter)).0, &m, None);
        assert!(relative.err.is_some());
        assert_eq!(*m.links_log.borrow(), [at("/Users/you/shortcut")]);
    }

    #[test]
    fn a_link_into_a_guarded_place_is_refused_by_where_it_leads() {
        let m = world();
        m.probes.borrow_mut().insert(
            at("/Users/you/shortcut"),
            Probed::Folder(at("/Users/you/Documents/vault")),
        );
        assert_eq!(
            refused(&m, "~/shortcut"),
            pair(
                "Choose a folder outside ~/Documents.",
                "macOS can block background access there."
            )
        );
        let follow = |path: &str| bilbo_entries::follows::Follow {
            path: at(path),
            kind: Some("markdown".to_owned()),
        };
        let strict = world();
        strict.strict.set(true);
        strict
            .links
            .borrow_mut()
            .insert(at("/Users/you/shortcut"), at("Documents/private"));
        strict.links_failed.borrow_mut().push(at("/Users/you/lost"));
        let left = super::tables(
            &strict,
            &[
                follow("/Users/you/Documents/vault"),
                follow("/Users/you/shortcut"),
                follow("/Users/you/lost"),
            ],
        );
        assert_eq!(
            left.iter()
                .map(|table| (table.folder, table.guarded))
                .collect::<Vec<_>>(),
            [(false, true); 3]
        );
        assert_eq!(
            left.iter()
                .map(|table| table.path.clone())
                .collect::<Vec<_>>(),
            [
                at("/Users/you/Documents/vault"),
                at("/Users/you/shortcut"),
                at("/Users/you/lost"),
            ]
        );
        let through = world();
        through.probes.borrow_mut().insert(
            at("/Users/you/via"),
            Probed::Folder(at("/Users/you/Documents/vault")),
        );
        let found = super::tables(
            &through,
            &[follow("/Users/you/via"), follow("/Users/you/work")],
        );
        assert_eq!(
            found
                .iter()
                .map(|table| (table.folder, table.guarded))
                .collect::<Vec<_>>(),
            [(false, true), (true, false)]
        );
    }

    #[test]
    fn the_disk_is_asked_only_about_the_path_as_the_text_resolves_it() {
        let m = world();
        let s = m.to_add(&[]);
        m.probed.borrow_mut().clear();
        let s = typing(&m, s, "~/a/../Music");
        let s = crate::setup::machine::settle(step(s, &m, Input::Key(Key::Enter)).0, &m, None);
        assert!(s.err.is_none());
        assert_eq!(*m.probed.borrow(), vec![at("/Users/you/Music")]);
    }

    #[test]
    fn what_is_dim_after_the_cursor() {
        let m = world();
        let ghost = |text: &str| {
            let s = m.to_add(&[text]);
            let rows = opened(&s);
            let add = rows
                .iter()
                .find(|row| row.starts_with("│  + "))
                .cloned()
                .unwrap_or_default();
            add.replace('▏', "")
        };
        assert_eq!(ghost("~/Fi"), "│  + ~/Field Notes/");
        assert_eq!(ghost("Fi"), "│  + Fi → ~/Field Notes/");
        assert_eq!(ghost("~/fi"), "│  + ~/fi → ~/Field Notes/");
        assert_eq!(ghost("~/fn"), "│  + ~/fn → ~/Field Notes/");
        assert_eq!(ghost("~/Developer/"), "│  + ~/Developer/");
        let mut s = m.to_add(&[]);
        s.listings.insert(
            at("/"),
            Listing::under(&at("/"), &["Developer", "Users"], false),
        );
        let s = typing(&m, s, "/De");
        let rows = crate::setup::machine::whole(&s);
        assert!(rows.contains(&"│  + /De▏veloper/".to_owned()));
        let m = world();
        *m.suggestions.borrow_mut() = Some(Vec::new());
        let mut s = m.to_add(&[]);
        s.listings.insert(
            at("/Users/you"),
            Listing::under(&at("/Users/you"), &["notes", "Notes2", "Notes"], false),
        );
        let s = typing(&m, s, "~/no");
        let names: Vec<String> = super::state_hits(&s)
            .into_iter()
            .map(|hit| hit.name)
            .collect();
        assert_eq!(names, ["Notes", "notes", "Notes2"]);
        let _ = plain_view();
    }
}
