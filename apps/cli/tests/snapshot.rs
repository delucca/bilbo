use std::ffi::OsString;
use std::path::PathBuf;

mod look;
mod outside;
mod rounds;

use bilbo_cli::console::env::Env;
use bilbo_cli::console::outcome::Failure;
use bilbo_cli::console::settings::{self, Settings};
use bilbo_cli::console::view::View;
use bilbo_cli::recall::view::Asked;
use bilbo_cli::remember::follows::{Kept, Pass, Round};
use bilbo_cli::remember::view;
use bilbo_cli::{kinds, readers, run};
use bilbo_entries::files::Memory;
use bilbo_entries::read::refs::Ref;
use bilbo_entries::read::{self, Fetched};
use bilbo_entries::remember::{self, Item, Outcome, Output, Request, Tagging};
use bilbo_store::entries::{Entries, Generation, Meta, RecordRange};
use bilbo_store::id::Id;
use bilbo_store::labels::{By, CaptureLabel, Standing, StoredLabels, Tag, Tags};
use bilbo_store::layout::Layout;
use bilbo_store::segments::{Options, Store};
use rounds::round;

fn args(list: &[&str]) -> Vec<OsString> {
    std::iter::once("bilbo")
        .chain(list.iter().copied())
        .map(OsString::from)
        .collect()
}

fn unread() -> Result<Settings, Failure> {
    Err(Failure::Config(
        "these tests never read a setting".to_owned(),
    ))
}

fn defaults() -> Settings {
    settings::load(
        &|name| (name == "HOME").then(|| "/home/u".into()),
        &|_| Err(std::io::ErrorKind::NotFound.into()),
        &bilbo_cli::kind_keys(),
        &bilbo_cli::provider_keys(),
    )
    .expect("the defaults")
}

fn stdout(list: &[&str], view: &View) -> String {
    let outcome = run(&args(list), &mut Env::quiet(), unread()).expect("a result");
    assert_eq!(outcome.exit_code(), 0, "{list:?}");
    assert!(outcome.stderr_lines(view).is_empty(), "{list:?}");
    outcome.stdout(view)
}

fn stderr_with(list: &[&str], view: &View, settings: Result<Settings, Failure>) -> String {
    let failure = run(&args(list), &mut Env::quiet(), settings).expect_err("a failure");
    assert_eq!(failure.exit_code(), 2, "{list:?}");
    let mut text = failure.stderr_lines(view).join("\n");
    text.push('\n');
    text
}

fn stderr(list: &[&str], view: &View) -> String {
    stderr_with(list, view, unread())
}

fn unpainted() -> View {
    View {
        paint: false,
        ..View::HUMAN
    }
}

#[test]
fn the_overview_is_the_same_from_every_help_form() {
    let overview = include_str!("snapshots/overview.txt");
    for form in [
        &["--help"][..],
        &["-h"],
        &["help"],
        &["help", "help"],
        &["help", "--help"],
        &["--help", "--frobnicate"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), overview, "{form:?}");
    }
}

#[test]
fn the_overview_on_a_terminal() {
    assert_eq!(
        stdout(&["--help"], &View::HUMAN),
        include_str!("snapshots/overview.human.ansi")
    );
    assert_eq!(
        stdout(&["--help"], &unpainted()),
        include_str!("snapshots/overview.txt")
    );
}

#[test]
fn the_remember_page_on_a_terminal() {
    assert_eq!(
        stdout(&["remember", "--help"], &View::HUMAN),
        include_str!("snapshots/remember-help.human.ansi")
    );
    assert_eq!(
        stdout(&["remember", "--help"], &unpainted()),
        include_str!("snapshots/remember-help.txt")
    );
}

#[test]
fn the_config_page_on_a_terminal() {
    assert_eq!(
        stdout(&["config", "--help"], &View::HUMAN),
        include_str!("snapshots/config-help.human.ansi")
    );
    assert_eq!(
        stdout(&["config", "--help"], &unpainted()),
        include_str!("snapshots/config-help.txt")
    );
}

#[test]
fn the_version_is_bilbo_and_the_build_version() {
    let expected = format!("bilbo {}\n", env!("CARGO_PKG_VERSION"));
    for form in [&["--version"][..], &["-V"]] {
        assert_eq!(stdout(form, &View::PLAIN), expected);
        assert_eq!(stdout(form, &View::HUMAN), expected);
    }
}

#[test]
fn a_top_level_usage_error_in_the_plain_view_is_the_reason_and_the_page() {
    assert_eq!(
        stderr(&[], &View::PLAIN),
        include_str!("snapshots/usage-missing-verb.txt")
    );
    assert_eq!(
        stderr(&["--frobnicate"], &View::PLAIN),
        include_str!("snapshots/usage-unknown-option.txt")
    );
    for form in [&["frob"][..], &["help", "frob"], &["frob", "--help"]] {
        assert_eq!(
            stderr(form, &View::PLAIN),
            include_str!("snapshots/usage-unknown-verb.txt"),
            "{form:?}"
        );
    }
}

#[test]
fn a_usage_error_on_a_terminal_is_a_marked_message() {
    assert_eq!(
        stderr(&["frob"], &View::HUMAN),
        include_str!("snapshots/usage-unknown-verb.human.ansi")
    );
    assert_eq!(
        stderr(&["frob"], &unpainted()),
        "■  unknown verb 'frob'; the verbs are remember, refresh, recall, digest, read,\n   cite, tag, forget, reindex, derive, config, setup\n   see bilbo --help\n"
    );
}

fn stderr_of_a_verb(list: &[&str], view: &View) -> String {
    stderr_with(list, view, Ok(defaults()))
}

#[test]
fn a_bare_remember_in_both_views() {
    assert_eq!(
        stderr_of_a_verb(&["remember"], &View::PLAIN),
        include_str!("snapshots/usage-remember-bare.txt")
    );
    assert_eq!(
        stderr_of_a_verb(&["remember"], &View::HUMAN),
        include_str!("snapshots/usage-remember-bare.human.ansi")
    );
}

#[test]
fn ask_as_a_usage_error_in_both_views() {
    let both = |view: &View| {
        format!(
            "{}{}",
            stderr_of_a_verb(&["setup", "--ask", "--remove"], view),
            stderr_of_a_verb(&["setup", "--ask"], view)
        )
    };
    assert_eq!(
        both(&View::PLAIN),
        include_str!("snapshots/usage-setup-ask.txt")
    );
    assert_eq!(
        both(&View::HUMAN),
        include_str!("snapshots/usage-setup-ask.human.ansi")
    );
}

struct Watching {
    inside: Memory,
    asked: std::cell::RefCell<Vec<PathBuf>>,
}

impl Watching {
    fn of(inside: Memory) -> Watching {
        Watching {
            inside,
            asked: std::cell::RefCell::default(),
        }
    }

    fn asked(&self) -> Vec<PathBuf> {
        self.asked.borrow().clone()
    }

    fn note(&self, path: &std::path::Path) {
        self.asked.borrow_mut().push(path.to_path_buf());
    }
}

impl bilbo_entries::files::Files for Watching {
    fn canonical(&self, path: &std::path::Path) -> std::io::Result<PathBuf> {
        self.note(path);
        self.inside.canonical(path)
    }
    fn node(&self, path: &std::path::Path) -> std::io::Result<bilbo_entries::files::Node> {
        self.note(path);
        self.inside.node(path)
    }
    fn list(&self, folder: &std::path::Path) -> std::io::Result<Vec<OsString>> {
        self.note(folder);
        self.inside.list(folder)
    }
    fn read(&self, path: &std::path::Path) -> std::io::Result<Vec<u8>> {
        self.note(path);
        self.inside.read(path)
    }
    fn stamp(&self, path: &std::path::Path) -> std::io::Result<bilbo_store::entries::Stamp> {
        self.note(path);
        self.inside.stamp(path)
    }
}

fn prompt_screen(
    keys: &[bilbo_cli::console::keys::Key],
    view: &View,
    home: Option<&str>,
) -> String {
    use bilbo_cli::remember::prompt::{end_line, render, start, step};
    let home = |name: &str| {
        (name == "HOME")
            .then(|| home.map(std::ffi::OsString::from))
            .flatten()
    };
    let state = keys
        .iter()
        .fold(start(), |state, key| step(state, *key, &home));
    let frame = render(&state, view);
    let mut lines: Vec<String> = frame.history.into_iter().flatten().collect();
    lines.extend(frame.open);
    if let Some(end) = &state.end {
        lines.extend(end_line(view, end, &state.text));
    }
    format!("{}\n", lines.join("\n"))
}

#[test]
fn the_prompt_of_a_bare_remember_in_both_views() {
    use bilbo_cli::console::keys::Key;
    let typed = |text: &str| text.chars().map(Key::Char).collect::<Vec<_>>();
    let to_the_path = [Key::Down, Key::Down, Key::Enter];
    let held = [&to_the_path[..], &typed("~/garden.md")].concat();
    let done = [&held[..], &[Key::Enter]].concat();
    let painted = View {
        columns: 80,
        home: None,
        ..View::HUMAN
    };
    let ascii = View {
        paint: false,
        unicode: false,
        ..painted
    };
    for (name, keys, home, human, plain) in [
        (
            "remember-prompt",
            Vec::new(),
            Some("/home/me"),
            include_str!("snapshots/remember-prompt.human.ansi"),
            include_str!("snapshots/remember-prompt.txt"),
        ),
        (
            "remember-prompt-path",
            held.clone(),
            Some("/home/me"),
            include_str!("snapshots/remember-prompt-path.human.ansi"),
            include_str!("snapshots/remember-prompt-path.txt"),
        ),
        (
            "remember-prompt-refused",
            [&to_the_path[..], &typed("~/x"), &[Key::Enter]].concat(),
            None,
            include_str!("snapshots/remember-prompt-refused.human.ansi"),
            include_str!("snapshots/remember-prompt-refused.txt"),
        ),
        (
            "remember-prompt-done",
            done.clone(),
            Some("/home/me"),
            include_str!("snapshots/remember-prompt-done.human.ansi"),
            include_str!("snapshots/remember-prompt-done.txt"),
        ),
    ] {
        assert_eq!(
            prompt_screen(&keys, &painted, home),
            human,
            "{name}, painted"
        );
        assert_eq!(prompt_screen(&keys, &ascii, home), plain, "{name}, ascii");
    }
}

fn remembered() -> Output {
    let item = |name: &str, outcome| Item {
        path: PathBuf::from(name),
        outcome,
        moved: None,
        carried: None,
        withdrew: None,
        forgotten: None,
        held_by: None,
        tagged: false,
        recorded: false,
    };
    let id = |byte: u8| Id::from_bytes([byte; 16]);
    Output {
        target: PathBuf::from("/notes"),
        kind: Some("markdown".to_owned()),
        claimed: 8,
        items: vec![
            item("/notes/bad.md", Outcome::Refused("not UTF-8".to_owned())),
            item("/notes/a.md", Outcome::New(id(1))),
            item("/notes/b.md", Outcome::New(id(2))),
            item("/notes/c.md", Outcome::Appended(id(3))),
            item("/notes/d.md", Outcome::NewGeneration(id(4))),
            item("/notes/e.md", Outcome::Unchanged(id(5))),
            item("/notes/f.md", Outcome::Unchanged(id(6))),
            item("/notes/g.md", Outcome::Unchanged(id(7))),
        ],
        records: 1234,
        raw_bytes: 56789,
        stored_bytes: 12345,
        tagged: 0,
        left_in_recall: 0,
    }
}

#[test]
fn the_remember_output_in_the_plain_view() {
    assert_eq!(
        view::plain(&remembered()),
        include_str!("snapshots/remember-output.txt")
    );
}

#[test]
fn the_remember_output_on_a_terminal() {
    assert_eq!(
        view::human(
            &remembered(),
            &view::Run {
                by_hand: true,
                trouble: true,
            },
            &View::HUMAN
        ),
        include_str!("snapshots/remember-output.human.ansi")
    );
}

#[test]
fn the_remember_page_is_the_same_from_every_help_form() {
    let page = include_str!("snapshots/remember-help.txt");
    for form in [
        &["remember", "--help"][..],
        &["remember", "-h"],
        &["help", "remember"],
        &["help", "remember", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
}

#[test]
fn the_tag_page_is_the_same_from_every_help_form_and_on_a_terminal() {
    let page = include_str!("snapshots/tag-help.txt");
    for form in [
        &["tag", "--help"][..],
        &["tag", "-h"],
        &["help", "tag"],
        &["help", "tag", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
    assert_eq!(
        stdout(&["tag", "--help"], &View::HUMAN),
        include_str!("snapshots/tag-help.human.ansi")
    );
    assert_eq!(stdout(&["tag", "--help"], &unpainted()), page);
}

#[test]
fn the_cite_page_is_the_same_from_every_help_form_and_on_a_terminal() {
    let page = include_str!("snapshots/cite-help.txt");
    for form in [
        &["cite", "--help"][..],
        &["cite", "-h"],
        &["help", "cite"],
        &["help", "cite", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
    assert_eq!(
        stdout(&["cite", "--help"], &View::HUMAN),
        include_str!("snapshots/cite-help.human.ansi")
    );
    assert_eq!(stdout(&["cite", "--help"], &unpainted()), page);
}

#[test]
fn the_forget_page_is_the_same_from_every_help_form_and_on_a_terminal() {
    let page = include_str!("snapshots/forget-help.txt");
    for form in [
        &["forget", "--help"][..],
        &["forget", "-h"],
        &["help", "forget"],
        &["help", "forget", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
    assert_eq!(
        stdout(&["forget", "--help"], &View::HUMAN),
        include_str!("snapshots/forget-help.human.ansi")
    );
    assert_eq!(stdout(&["forget", "--help"], &unpainted()), page);
}

#[test]
fn the_setup_page_is_the_same_from_every_help_form_and_on_a_terminal() {
    let page = include_str!("snapshots/setup-help.txt");
    for form in [
        &["setup", "--help"][..],
        &["setup", "-h"],
        &["help", "setup"],
        &["help", "setup", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
    assert_eq!(
        stdout(&["setup", "--help"], &View::HUMAN),
        include_str!("snapshots/setup-help.human.ansi")
    );
    assert_eq!(stdout(&["setup", "--help"], &unpainted()), page);
}

#[test]
fn a_report_as_setup_prints_it() {
    use bilbo_cli::setup::view as setup_view;
    use bilbo_setup::report::{Report, Status};
    let mut report = Report::default();
    for (step, status, detail) in [
        (
            "notes",
            Status::Installed,
            "made /home/me/.local/share/bilbo/notes and followed it in /home/me/.config/bilbo/config.toml, after the default follows it would replace",
        ),
        (
            "claude",
            Status::Installed,
            "bilbo@bilbo from /home/me/.local/state/bilbo/plugin/claude/6c296ac01b6fcd16",
        ),
        (
            "codex",
            Status::Installed,
            "bilbo@bilbo from /home/me/.local/state/bilbo/plugin/codex/6c296ac01b6fcd16",
        ),
        (
            "codex-hooks",
            Status::Installed,
            "Codex trusts 2 hooks of bilbo@bilbo",
        ),
        (
            "agy",
            Status::Installed,
            "bilbo from /home/me/.local/state/bilbo/plugin/agy/6c296ac01b6fcd16",
        ),
        (
            "refresh-timer",
            Status::Installed,
            "every 10m, log /home/me/.local/state/bilbo/timer/refresh.log",
        ),
        (
            "derive-timer",
            Status::Installed,
            "every 30m, log /home/me/.local/state/bilbo/timer/derive.log; derive.enabled is false in the config and the unit",
        ),
    ] {
        report.push(step, status, detail.to_owned());
    }
    assert_eq!(
        setup_view::rows(&report, &View::PLAIN),
        include_str!("snapshots/setup-output.txt")
    );
}

#[test]
fn a_removals_rows_as_setup_prints_them() {
    use bilbo_cli::setup::view as setup_view;
    use bilbo_setup::report::{Report, Status};
    let mut report = Report::default();
    for (step, detail) in [
        ("claude", "bilbo@bilbo and the marketplace bilbo"),
        ("codex-hooks", "2 trust entries of bilbo@bilbo"),
        ("codex", "bilbo@bilbo and the marketplace bilbo"),
        ("agy", "bilbo"),
        ("refresh-timer", "bilbo-refresh.timer"),
        ("derive-timer", "bilbo-derive.timer"),
        ("api-key", "anthropic, openai"),
    ] {
        report.push(step, Status::Removed, detail.to_owned());
    }
    assert_eq!(
        setup_view::rows(&report, &View::PLAIN),
        include_str!("snapshots/setup-remove.txt")
    );
    assert_eq!(
        setup_view::rows(&report, &View::HUMAN),
        include_str!("snapshots/setup-remove.human.ansi")
    );
}

fn streams(outcome: &bilbo_cli::console::outcome::Outcome, view: &View) -> String {
    bilbo_cli::console::streams::plan_outcome(outcome, view, view)
        .writes
        .into_iter()
        .map(|emit| match emit {
            bilbo_cli::console::streams::Emit::Stdout(text) => text,
            bilbo_cli::console::streams::Emit::Stderr(line) => format!("{line}\n"),
        })
        .collect()
}

fn tag_carriers() -> Vec<bilbo_entries::tag::Carrier> {
    use bilbo_entries::tag::Carrier;
    use bilbo_store::labels::By;
    let carrier = |id: &str, kind: &str, capture: Option<&str>, by| Carrier {
        id: Id::parse(id).expect("an id"),
        kind: kind.to_owned(),
        capture: capture.and_then(|text| CaptureLabel::new(text.to_owned())),
        by,
    };
    let [first, second, third, session, notes] = outside::of("tag-entries") else {
        panic!("the five values of the fixture");
    };
    vec![
        carrier(first, "session", Some(session), By::Person),
        carrier(second, "markdown", Some(notes), By::Model),
        carrier(third, "markdown", None, By::Person),
    ]
}

#[test]
fn the_tag_listings_in_the_plain_view() {
    use bilbo_store::labels::Tagged;
    let tagged = |name: &str, kind: &str, entries: u64| Tagged {
        tag: Tag::new(name).expect("a tag"),
        kind: kind.to_owned(),
        entries,
    };
    let list = bilbo_cli::tag::view::tags(
        &[
            tagged("carpentry-docs", "markdown", 40),
            tagged("garden", "markdown", 4),
            tagged("garden", "session", 209),
            tagged("rust", "markdown", 117),
        ],
        &View::PLAIN,
    );
    assert_eq!(list, include_str!("snapshots/tag-list.txt"));
    let entries = bilbo_cli::tag::view::entries(&tag_carriers(), &View::PLAIN);
    assert_eq!(entries, include_str!("snapshots/tag-entries.txt"));
}

#[test]
fn the_tag_tables_and_summaries_on_a_terminal() {
    use bilbo_cli::console::closing::Closing;
    use bilbo_entries::tag::Output;
    use bilbo_store::labels::Tagged;
    let tagged = |name: &str, kind: &str, entries: u64| Tagged {
        tag: Tag::new(name).expect("a tag"),
        kind: kind.to_owned(),
        entries,
    };
    let list = [
        tagged("carpentry-docs", "markdown", 40),
        tagged("garden", "markdown", 4),
        tagged("garden", "session", 209),
        tagged("rust", "markdown", 117),
    ];
    assert_eq!(
        bilbo_cli::tag::view::tags(&list, &View::HUMAN),
        include_str!("snapshots/tag-list.human.ansi")
    );
    assert_eq!(
        bilbo_cli::tag::view::tags(&[tagged("shed", "markdown", 1)], &View::HUMAN),
        include_str!("snapshots/tag-list-one.human.ansi")
    );
    assert_eq!(
        bilbo_cli::tag::view::tags(&[tagged("shed", "markdown", 1)], &View::PLAIN),
        include_str!("snapshots/tag-list-one.txt")
    );
    assert_eq!(
        bilbo_cli::tag::view::entries(&tag_carriers(), &View::HUMAN),
        include_str!("snapshots/tag-entries.human.ansi")
    );
    let changed = |changed, unchanged, closing: Closing| {
        bilbo_cli::tag::change_outcome(
            Output {
                changed,
                unchanged,
                new: Vec::new(),
            },
            closing,
        )
    };
    let failed = || Closing {
        failed: true,
        messages: vec![bilbo_cli::console::message::Message::error(
            "the close failed",
        )],
        ..Closing::default()
    };
    for (name, human, plain, outcome) in [
        (
            "tag-changed",
            include_str!("snapshots/tag-changed.human.ansi"),
            include_str!("snapshots/tag-changed.txt"),
            changed(1, 0, Closing::default()),
        ),
        (
            "tag-unchanged",
            include_str!("snapshots/tag-unchanged.human.ansi"),
            include_str!("snapshots/tag-unchanged.txt"),
            changed(0, 1, Closing::default()),
        ),
        (
            "tag-close-failed",
            include_str!("snapshots/tag-close-failed.human.ansi"),
            include_str!("snapshots/tag-close-failed.txt"),
            changed(1, 0, failed()),
        ),
    ] {
        assert_eq!(streams(&outcome, &View::HUMAN), human, "{name}");
        assert_eq!(streams(&outcome, &View::PLAIN), plain, "{name}");
    }
    let refused = changed(
        1,
        0,
        Closing {
            refused: true,
            ..Closing::default()
        },
    );
    assert_eq!(
        refused.stdout(&View::HUMAN),
        "\x1b[33m▲\x1b[39m  changed the tags of 1 entry\n"
    );
    assert_eq!(refused.exit_code(), 1);
}

#[test]
fn the_forget_summaries_on_a_terminal() {
    use bilbo_cli::console::closing::Closing;
    use bilbo_entries::forget::{Gone, Named, Output};
    use bilbo_store::entries::Generation;
    let gone = |id: &str, forgot, held: Option<u32>, kind: &str, had: &str| Gone {
        id: Id::parse(id).expect("an id"),
        forgot,
        held: held.map(Generation),
        kind: kind.to_owned(),
        had: CaptureLabel::new(had.to_owned()).expect("a label"),
    };
    let a = "01M8PBGSNP1V5M2XH197XRVRJ6";
    let b = "01M8PBGSNP1V5M2XH197XRVRJ7";
    let c = "01M8PBGSNP1V5M2XH197XRVRJ8";
    let d = "01M8PBGSNP1V5M2XH197XRVRJ9";
    let reads = |kind: &str| kind != "summary";
    let one = || Output {
        named: vec![Named {
            gone: gone(
                a,
                true,
                Some(1),
                "markdown",
                "file:/home/me/notes/garden.md",
            ),
            with: vec![
                gone(b, true, Some(1), "session", "file:/home/me/a.jsonl"),
                gone(c, true, None, "markdown", "file:/home/me/b.md"),
                gone(d, true, Some(1), "summary", "summary:x"),
            ],
        }],
    };
    let nothing = || Output {
        named: vec![Named {
            gone: gone(
                a,
                false,
                Some(1),
                "markdown",
                "file:/home/me/notes/garden.md",
            ),
            with: Vec::new(),
        }],
    };
    let single = || Output {
        named: vec![Named {
            gone: gone(
                a,
                true,
                Some(1),
                "markdown",
                "file:/home/me/notes/garden.md",
            ),
            with: Vec::new(),
        }],
    };
    let failed = Closing {
        failed: true,
        messages: vec![bilbo_cli::console::message::Message::error(
            "the close failed",
        )],
        ..Closing::default()
    };
    for (name, human, plain, outcome) in [
        (
            "forget-output",
            include_str!("snapshots/forget-output.human.ansi"),
            include_str!("snapshots/forget-output.txt"),
            bilbo_cli::forget::outcome(one(), Closing::default(), &reads),
        ),
        (
            "forget-nothing",
            include_str!("snapshots/forget-nothing.human.ansi"),
            include_str!("snapshots/forget-nothing.txt"),
            bilbo_cli::forget::outcome(nothing(), Closing::default(), &reads),
        ),
        (
            "forget-close-failed",
            include_str!("snapshots/forget-close-failed.human.ansi"),
            include_str!("snapshots/forget-close-failed.txt"),
            bilbo_cli::forget::outcome(single(), failed, &reads),
        ),
    ] {
        assert_eq!(streams(&outcome, &View::HUMAN), human, "{name}");
        assert_eq!(streams(&outcome, &View::PLAIN), plain, "{name}");
    }
    let refused = bilbo_cli::forget::outcome(
        single(),
        Closing {
            refused: true,
            ..Closing::default()
        },
        &reads,
    );
    assert_eq!(
        refused.stdout(&View::HUMAN),
        "\x1b[33m▲\x1b[39m  forgot 1 entry\n"
    );
    assert_eq!(refused.exit_code(), 1);
}

fn configured(list: &[&str], view: &View) -> String {
    let outcome = run(&args(list), &mut Env::quiet(), Ok(defaults())).expect("a result");
    assert_eq!(outcome.exit_code(), 0, "{list:?}");
    outcome.stdout(view)
}

#[test]
fn the_config_listing_in_the_plain_view() {
    assert_eq!(
        configured(&["config"], &View::PLAIN),
        include_str!("snapshots/config-output.txt")
    );
}

#[test]
fn the_config_listing_on_a_terminal() {
    assert_eq!(
        configured(&["config"], &View::HUMAN),
        include_str!("snapshots/config-output.human.ansi")
    );
}

#[test]
fn the_config_page_is_the_same_from_every_help_form() {
    let page = include_str!("snapshots/config-help.txt");
    for form in [
        &["config", "--help"][..],
        &["config", "-h"],
        &["help", "config"],
        &["help", "config", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
}

#[test]
fn the_output_of_a_pass_adds_up_every_follow() {
    let mut sessions = remembered();
    sessions.target = PathBuf::from("/h/.claude/projects");
    sessions.kind = Some("session".to_owned());
    assert_eq!(
        view::plain_totals(&view::Totals::of(&[remembered(), sessions])),
        include_str!("snapshots/remember-follows.txt")
    );
}

#[expect(
    clippy::disallowed_methods,
    reason = "Bazel gives each test its scratch folder in TEST_TMPDIR"
)]
fn scratch(name: &str) -> PathBuf {
    std::env::var_os("TEST_TMPDIR")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join(format!("{name}-{}", std::process::id()))
}

#[test]
fn a_codex_session_as_the_store_keeps_it() {
    const ROLLOUT: &[u8] = include_bytes!(
        "../../../libs/entries/rust/fixtures/session/rollout-2026-11-06T09-10-00-019a4f2e-7c1d-7b3a-9e55-2d8c41f0a6b7.jsonl"
    );
    let path =
        "/s/2026/11/06/rollout-2026-11-06T09-10-00-019a4f2e-7c1d-7b3a-9e55-2d8c41f0a6b7.jsonl";
    let dir = scratch("stored_session");
    let layout = Layout {
        root: dir.join("store"),
        state: dir.join("state"),
        cache: dir.join("cache"),
    };
    let files = Memory::new().file(path, ROLLOUT);
    let kinds = kinds(&defaults()).expect("the kinds");
    let request = Request {
        target: PathBuf::from(path),
        kind: None,
        tags: Tagging::default(),
        run: bilbo_entries::remember::Run::ByHand,
    };
    let plan =
        remember::plan(&request, &kinds, &bilbo_entries::exclude::NONE, &files).expect("plan");
    let mut store = Store::open(&layout, Options::default(), &mut |_| {}).expect("open");
    remember::keep(&plan, &files, &mut store).expect("keep");
    let head = store
        .by_capture(&CaptureLabel::new(format!("file:{path}")).expect("capture label"))
        .expect("head")
        .expect("an entry");
    let records = store
        .read(
            head.id,
            head.generation,
            RecordRange {
                first: 1,
                count: head.records,
            },
        )
        .expect("read");
    let stored = String::from_utf8(records.concat()).expect("UTF-8");
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        stored,
        include_str!("snapshots/session-rollout.stored.jsonl")
    );
}

#[test]
fn the_read_page_on_a_terminal() {
    assert_eq!(
        stdout(&["read", "--help"], &View::HUMAN),
        include_str!("snapshots/read-help.human.ansi")
    );
    assert_eq!(
        stdout(&["read", "--help"], &unpainted()),
        include_str!("snapshots/read-help.txt")
    );
}

#[test]
fn the_read_page_is_the_same_from_every_help_form() {
    let page = include_str!("snapshots/read-help.txt");
    for form in [
        &["read", "--help"][..],
        &["read", "-h"],
        &["help", "read"],
        &["help", "read", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
}

const READ_ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DG";
const CLAUDE_SESSION: &[u8] = include_bytes!(
    "../../../libs/entries/rust/fixtures/session/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl"
);
const CODEX_SESSION: &[u8] = include_bytes!(
    "../../../libs/entries/rust/fixtures/session/rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl"
);
const NOTE: &[u8] = include_bytes!("../../../libs/entries/rust/fixtures/markdown/sections.md");

fn read_output(
    kind: &str,
    label: &str,
    file: &[u8],
    locator: &str,
    budget: usize,
) -> (String, String) {
    read_tagged(kind, label, file, locator, budget, Tags::default(), None)
}

fn read_tagged(
    kind: &str,
    label: &str,
    file: &[u8],
    locator: &str,
    budget: usize,
    tags: Tags,
    summary: Option<&str>,
) -> (String, String) {
    let fetched = Fetched {
        meta: Meta {
            id: Id::parse(READ_ID).expect("id"),
            kind: kind.to_owned(),
            labels: StoredLabels {
                capture: CaptureLabel::new(format!("file:{label}")),
                id: Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DF").filter(|_| kind == "session"),
                tags,
            },
            captured: std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_794_193_920),
        },
        generation: Generation(1),
        current: Generation(1),
        records: file
            .split_inclusive(|byte| *byte == b'\n')
            .map(<[u8]>::to_vec)
            .collect(),
    };
    let budget = read::Budget::try_from(budget).expect("a budget the key accepts");
    let request = read::Request {
        reference: Ref::parse(&format!("{READ_ID}{locator}")).expect("a ref"),
        outline: false,
        budget,
        outline_width: 100,
        matches_listed: 5,
    };
    let given = (budget.tokens() != 7000).then_some(budget);
    let output = bilbo_cli::read::rendered(
        &fetched,
        &request,
        &readers(&defaults()).expect("the readers"),
        given,
        summary,
    )
    .expect("an output");
    (
        bilbo_cli::read::view::plain(&output, given),
        bilbo_cli::read::view::shown(&output, given, &View::HUMAN),
    )
}

fn claude(locator: &str, budget: usize) -> (String, String) {
    let label =
        "/home/me/.claude/projects/-home-me-src-garden/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl";
    read_output("session", label, CLAUDE_SESSION, locator, budget)
}

fn codex(locator: &str) -> (String, String) {
    let label = "/home/me/.codex/sessions/2026/11/07/rollout-2026-11-07T08-00-00-019a5b3c-2d4e-7f60-8a1b-3c5d7e9f0a2b.jsonl";
    read_output("session", label, CODEX_SESSION, locator, 7000)
}

fn note(locator: &str, budget: usize) -> (String, String) {
    read_output(
        "markdown",
        "/home/me/notes/garden-log.md",
        NOTE,
        locator,
        budget,
    )
}

#[test]
fn an_outline_with_tags_as_read_prints_it() {
    let mut tags = Tags::default();
    tags.set(
        Tag::new("garden").expect("a tag"),
        Some(Standing::Carried(By::Person)),
    );
    tags.set(
        Tag::new("rust").expect("a tag"),
        Some(Standing::Carried(By::Model)),
    );
    tags.set(Tag::new("shed").expect("a tag"), Some(Standing::Removed));
    let label =
        "/home/me/.claude/projects/-home-me-src-garden/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl";
    let (plain, _) = read_tagged("session", label, CLAUDE_SESSION, "", 7000, tags, None);
    assert_eq!(plain, include_str!("snapshots/read-tagged-outline.txt"));
}

#[test]
fn a_claude_code_session_as_read_prints_it() {
    let (plain, human) = claude("", 7000);
    assert_eq!(plain, include_str!("snapshots/read-claude-outline.txt"));
    assert_eq!(
        human,
        include_str!("snapshots/read-claude-outline.human.ansi")
    );
    let (plain, human) = claude("#r1-19", 7000);
    assert_eq!(plain, include_str!("snapshots/read-claude-page.txt"));
    assert_eq!(human, include_str!("snapshots/read-claude-page.human.ansi"));
}

#[test]
fn a_page_that_ends_at_the_budget_and_a_record_cut_to_it() {
    let (plain, _) = claude("#r1-23", 256);
    assert_eq!(plain, include_str!("snapshots/read-claude-more.txt"));
    let (plain, human) = claude("#r21-23", 256);
    assert_eq!(plain, include_str!("snapshots/read-claude-cut.txt"));
    assert_eq!(human, include_str!("snapshots/read-claude-cut.human.ansi"));
}

#[test]
fn a_codex_session_as_read_prints_it() {
    let (plain, _) = codex("");
    assert_eq!(plain, include_str!("snapshots/read-codex-outline.txt"));
    let (plain, human) = codex("#r1-25");
    assert_eq!(plain, include_str!("snapshots/read-codex-page.txt"));
    assert_eq!(human, include_str!("snapshots/read-codex-page.human.ansi"));
}

#[test]
fn an_outline_with_a_summary_as_read_prints_it() {
    let (plain, _) = read_tagged(
        "markdown",
        "/home/me/notes/garden-log.md",
        NOTE,
        "",
        7000,
        Tags::default(),
        Some(
            "The vegetable beds since March: what was sown in each, the thinning dates of the carrots, and the drainage of the north bed, which is still open.",
        ),
    );
    assert_eq!(plain, include_str!("snapshots/read-summary-outline.txt"));
}

#[test]
fn a_note_as_read_prints_it() {
    let (plain, human) = note("", 7000);
    assert_eq!(plain, include_str!("snapshots/read-note-outline.txt"));
    assert_eq!(
        human,
        include_str!("snapshots/read-note-outline.human.ansi")
    );
    let (plain, human) = note("#r8-27", 300);
    assert_eq!(plain, include_str!("snapshots/read-note-page.txt"));
    assert_eq!(human, include_str!("snapshots/read-note-page.human.ansi"));
}

#[test]
fn the_refresh_page_on_a_terminal() {
    assert_eq!(
        stdout(&["refresh", "--help"], &View::HUMAN),
        include_str!("snapshots/refresh-help.human.ansi")
    );
    assert_eq!(
        stdout(&["refresh", "--help"], &unpainted()),
        include_str!("snapshots/refresh-help.txt")
    );
}

#[test]
fn the_refresh_page_is_the_same_from_every_help_form() {
    let page = include_str!("snapshots/refresh-help.txt");
    for form in [
        &["refresh", "--help"][..],
        &["refresh", "-h"],
        &["help", "refresh"],
        &["help", "refresh", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
}

#[test]
fn the_reindex_page_on_a_terminal() {
    assert_eq!(
        stdout(&["reindex", "--help"], &View::HUMAN),
        include_str!("snapshots/reindex-help.human.ansi")
    );
    assert_eq!(
        stdout(&["reindex", "--help"], &unpainted()),
        include_str!("snapshots/reindex-help.txt")
    );
}

#[test]
fn the_reindex_page_is_the_same_from_every_help_form() {
    let page = include_str!("snapshots/reindex-help.txt");
    for form in [
        &["reindex", "--help"][..],
        &["reindex", "-h"],
        &["help", "reindex"],
        &["help", "reindex", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
}

fn reindexed() -> bilbo_search::work::Output {
    bilbo_search::work::Output {
        entries: 5335,
        chunks: 1_042_276,
        unread: [("pdf".to_owned(), 2), ("audio".to_owned(), 1)].into(),
        failed: vec![(
            Id::from_bytes([7; 16]),
            "/s/a.seg is damaged at byte 12: checksum mismatch".to_owned(),
        )],
        index_bytes: 198_424_967,
    }
}

#[test]
fn the_reindex_output_in_the_plain_view() {
    assert_eq!(
        bilbo_cli::reindex::view::plain(&reindexed(), 811_190),
        include_str!("snapshots/reindex-output.txt")
    );
}

#[test]
fn the_reindex_output_on_a_terminal() {
    assert_eq!(
        bilbo_cli::reindex::view::human_with(&reindexed(), 811_190, false, false, &View::HUMAN),
        include_str!("snapshots/reindex-output.human.ansi")
    );
}

#[test]
fn the_reindex_lines_for_what_was_left_out() {
    let mut lines: Vec<String> = bilbo_cli::reindex::view::left_out(&reindexed())
        .iter()
        .flat_map(bilbo_cli::console::message::Message::plain_lines)
        .collect();
    lines.push(String::new());
    assert_eq!(
        lines.join("\n"),
        include_str!("snapshots/reindex-left-out.txt")
    );
}

fn recalled() -> bilbo_search::recall::Output {
    use bilbo_search::index::Extent;
    use bilbo_search::lookup::Found;
    use bilbo_search::recall::hit::Hit;
    let hit = |entry: &str,
               kind: &str,
               first,
               count,
               part,
               preface: Option<&str>,
               text: &str,
               cut,
               shared_short| Hit {
        found: Found {
            entry: Id::parse(entry).expect("an id"),
            kind: kind.to_owned(),
            extent: Extent {
                generation: Generation(1),
                records: RecordRange { first, count },
                part,
                date: 1_794_069_552_000,
            },
            digest: 0,
        },
        capture: (kind == "markdown")
            .then(|| "file:/home/me/notes/garden.md".to_owned())
            .and_then(CaptureLabel::new),
        preface: preface.map(str::to_owned),
        text: text.to_owned(),
        cut,
        apart: false,
        headed: false,
        shared_short,
    };
    bilbo_search::recall::Output {
        hits: vec![
            hit(
                "01JC5Q3V7XKM4P8R2T6W9YB0DE",
                "session",
                3,
                5,
                None,
                Some("Session started 2026-11-07 08:01 UTC:"),
                "user: Thin the carrot rows.\nassistant: Done.\n=== 2T6W9YB0DF#r1\t1 line",
                false,
                false,
            ),
            hit(
                "01JC5Q3V7XKM4P8R2T6W9YB0DG",
                "markdown",
                8,
                1,
                Some((1, 3)),
                None,
                "## Beds\n\nThe north bed holds the carrots.\n",
                false,
                true,
            ),
            hit(
                "01JC5Q3V7XKM4P8R2T6W9YB0DH",
                "session",
                2,
                1,
                None,
                Some("Session date unknown:"),
                "user: and the last one, cut at the budget",
                true,
                false,
            ),
        ],
        searched: 1412,
        stand: bilbo_search::recall::Stand::Current,
        left_out: 0,
        skipped: bilbo_search::recall::select::Skipped::default(),
        scope: None,
        apart: Vec::new(),
        expanded: Vec::new(),
        corrected: None,
        more: false,
        ended: None,
    }
}

#[test]
fn the_recall_output_in_the_plain_view_and_on_a_terminal() {
    assert_eq!(
        bilbo_cli::recall::view::plain(&recalled(), &Asked::default()),
        include_str!("snapshots/recall-output.txt")
    );
    assert_eq!(
        bilbo_cli::recall::view::human(&recalled(), &View::HUMAN, &Asked::default()),
        include_str!("snapshots/recall-output.human.ansi")
    );
}

#[test]
fn the_more_line_in_both_views() {
    let mut output = recalled();
    output.more = true;
    let asked = Asked {
        page: 2,
        scope: vec!["garden".to_owned(), "tag:beds".to_owned()],
        kinds: vec!["session".to_owned()],
        budget: Some("1500".to_owned()),
        query: vec![
            "thin".to_owned(),
            "the".to_owned(),
            "carrot".to_owned(),
            "rows".to_owned(),
        ],
    };
    assert_eq!(
        bilbo_cli::recall::view::plain(&output, &asked),
        include_str!("snapshots/recall-more.txt")
    );
    assert_eq!(
        bilbo_cli::recall::view::human(&output, &View::HUMAN, &asked),
        include_str!("snapshots/recall-more.human.ansi")
    );
}

fn recalled_with_notes() -> bilbo_search::recall::Output {
    use bilbo_search::index::Extent;
    use bilbo_search::lookup::Found;
    use bilbo_search::recall::hit::Hit;
    let mut output = recalled();
    output.hits.truncate(2);
    let note = |entry: &str, first, text: &str, cut| Hit {
        found: Found {
            entry: Id::parse(entry).expect("an id"),
            kind: "note".to_owned(),
            extent: Extent {
                generation: Generation(1),
                records: RecordRange { first, count: 1 },
                part: None,
                date: 1_794_069_552_000,
            },
            digest: 0,
        },
        capture: None,
        preface: None,
        text: text.to_owned(),
        cut,
        apart: true,
        headed: false,
        shared_short: false,
    };
    output.apart = vec![
        note(
            "01M6ZGE4KTBYYH07AS2KVMSCAF",
            3,
            "01JC5Q3V7XKM4P8R2T6W9YB0DE#g1:r3-19 2026-11-07\nThe user asked to thin the carrot rows.",
            false,
        ),
        note(
            "01M6ZGE4KTBYYH07AS2KVMSCAG",
            1,
            "01JC5Q3V7XKM4P8R2T6W9YB0DE#g1:r20-31 01JC5Q3V7XKM4P8R2T6W9YB0DE#g1:r40 2026-11-08\nThe beans were sown along the south fence, and the",
            true,
        ),
    ];
    output
}

#[test]
fn the_recall_output_with_notes_in_the_plain_view_and_on_a_terminal() {
    assert_eq!(
        bilbo_cli::recall::view::plain(&recalled_with_notes(), &Asked::default()),
        include_str!("snapshots/recall-notes.txt")
    );
    assert_eq!(
        bilbo_cli::recall::view::human(&recalled_with_notes(), &View::HUMAN, &Asked::default()),
        include_str!("snapshots/recall-notes.human.ansi")
    );
}

#[test]
fn a_note_entry_as_read_prints_it() {
    let derived = include_bytes!("../../../libs/entries/rust/fixtures/note/derived.jsonl");
    let (plain, _) = read_output("note", "/derive/parent", derived, "#r1-7", 7000);
    assert_eq!(plain, include_str!("snapshots/read-notes-page.txt"));
}

#[test]
fn the_recall_page_is_the_same_from_every_help_form_and_on_a_terminal() {
    let page = include_str!("snapshots/recall-help.txt");
    for form in [
        &["recall", "--help"][..],
        &["recall", "-h"],
        &["help", "recall"],
        &["help", "recall", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
    assert_eq!(
        stdout(&["recall", "--help"], &View::HUMAN),
        include_str!("snapshots/recall-help.human.ansi")
    );
    assert_eq!(stdout(&["recall", "--help"], &unpainted()), page);
}

#[test]
fn recall_says_what_was_searched_and_that_nothing_matched_on_stderr() {
    let nothing = bilbo_search::recall::Output {
        hits: Vec::new(),
        searched: 1412,
        stand: bilbo_search::recall::Stand::Current,
        left_out: 0,
        skipped: bilbo_search::recall::select::Skipped::default(),
        scope: None,
        apart: Vec::new(),
        expanded: Vec::new(),
        corrected: None,
        more: false,
        ended: None,
    };
    let finished = bilbo_search::recall::Finished {
        result: Ok(nothing),
        unlogged: None,
    };
    let outcome = bilbo_cli::recall::outcome(
        finished,
        &bilbo_store::segments::Cache::Absent,
        &Asked::default(),
    )
    .expect("an outcome");
    assert_eq!(outcome.exit_code(), 1);
    let mut text = outcome.stderr_lines(&View::PLAIN).join("\n");
    text.push('\n');
    assert_eq!(text, include_str!("snapshots/recall-nothing.txt"));
}

#[test]
fn the_typos_line_in_the_plain_view() {
    use bilbo_search::rank::Expanded;
    let expanded = |term: &str, near: &[&str]| Expanded {
        term: term.to_owned(),
        near: near.iter().map(|word| (*word).to_owned()).collect(),
    };
    let mut output = recalled();
    output.expanded = vec![
        expanded("carot", &["carrot"]),
        expanded("setin", &["set", "setton"]),
    ];
    let finished = bilbo_search::recall::Finished {
        result: Ok(output),
        unlogged: None,
    };
    let outcome = bilbo_cli::recall::outcome(
        finished,
        &bilbo_store::segments::Cache::Absent,
        &Asked::default(),
    )
    .expect("an outcome");
    assert_eq!(outcome.exit_code(), 0);
    let mut text = outcome.stderr_lines(&View::PLAIN).join("\n");
    text.push('\n');
    assert_eq!(text, include_str!("snapshots/recall-typos.txt"));
}

#[test]
fn recall_says_what_it_passed_over_on_stderr() {
    let mut output = recalled();
    output.skipped = bilbo_search::recall::select::Skipped {
        copies: 3,
        parts: 1,
        capped: 0,
    };
    let finished = bilbo_search::recall::Finished {
        result: Ok(output),
        unlogged: None,
    };
    let outcome = bilbo_cli::recall::outcome(
        finished,
        &bilbo_store::segments::Cache::Absent,
        &Asked::default(),
    )
    .expect("an outcome");
    assert_eq!(outcome.exit_code(), 0);
    let mut text = outcome.stderr_lines(&View::PLAIN).join("\n");
    text.push('\n');
    assert_eq!(text, include_str!("snapshots/recall-passed-over.txt"));
}

#[test]
fn an_unknown_kind_of_recall_is_a_usage_error_naming_the_kinds() {
    let failure = run(
        &args(&["recall", "--kind", "nope", "carrots"]),
        &mut Env::quiet(),
        Ok(defaults()),
    )
    .expect_err("a usage error");
    assert_eq!(failure.exit_code(), 2);
    let mut text = failure.stderr_lines(&View::PLAIN).join("\n");
    text.push('\n');
    assert_eq!(text, include_str!("snapshots/recall-usage-kind.txt"));
}

#[test]
fn recall_says_what_a_scope_named_kept_and_left_out_on_stderr() {
    use bilbo_search::recall::Scoped;
    use bilbo_search::recall::scope::Unnamed;
    let mut output = recalled();
    output.skipped = bilbo_search::recall::select::Skipped {
        copies: 3,
        parts: 1,
        capped: 0,
    };
    output.scope = Some(Scoped {
        kept: 1203,
        unnamed: vec![
            ("shd".to_owned(), Unnamed::Nothing),
            (
                "2T6W9YB0DE".to_owned(),
                Unnamed::Several(vec![
                    Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DE").expect("an id"),
                    Id::parse("01JC5Q3V7XKM4P8S2T6W9YB0DE").expect("an id"),
                ]),
            ),
        ],
        worded: true,
        best: 400,
        outside: [("markdown".to_owned(), 7), ("session".to_owned(), 24)].into(),
    });
    let finished = bilbo_search::recall::Finished {
        result: Ok(output),
        unlogged: None,
    };
    let outcome = bilbo_cli::recall::outcome(
        finished,
        &bilbo_store::segments::Cache::Absent,
        &Asked::default(),
    )
    .expect("an outcome");
    assert_eq!(outcome.exit_code(), 0);
    let mut text = outcome.stderr_lines(&View::PLAIN).join("\n");
    text.push('\n');
    assert_eq!(text, include_str!("snapshots/recall-scope.txt"));
}

#[test]
fn a_tag_scheme_with_no_tags_name_is_a_usage_error_with_the_usage_on_two_lines() {
    let failure = run(
        &args(&["recall", "--in", "tag:Rust", "carrots"]),
        &mut Env::quiet(),
        Ok(defaults()),
    )
    .expect_err("a usage error");
    assert_eq!(failure.exit_code(), 2);
    let mut text = failure.stderr_lines(&View::PLAIN).join("\n");
    text.push('\n');
    assert_eq!(text, include_str!("snapshots/recall-usage-tag.txt"));
}

#[test]
fn a_value_with_no_letter_or_digit_is_a_usage_error_with_the_usage_on_two_lines() {
    let failure = run(
        &args(&["recall", "--in", ".", "carrots"]),
        &mut Env::quiet(),
        Ok(defaults()),
    )
    .expect_err("a usage error");
    assert_eq!(failure.exit_code(), 2);
    let mut text = failure.stderr_lines(&View::PLAIN).join("\n");
    text.push('\n');
    assert_eq!(text, include_str!("snapshots/recall-usage-in.txt"));
}

#[test]
fn the_derive_page_is_the_same_from_every_help_form_and_on_a_terminal() {
    let page = include_str!("snapshots/derive-help.txt");
    for form in [
        &["derive", "--help"][..],
        &["derive", "-h"],
        &["help", "derive"],
        &["help", "derive", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
    assert_eq!(
        stdout(&["derive", "--help"], &View::HUMAN),
        include_str!("snapshots/derive-help.human.ansi")
    );
    assert_eq!(stdout(&["derive", "--help"], &unpainted()), page);
}

fn derived() -> bilbo_derive::run::Counts {
    bilbo_derive::run::Counts {
        entries: 3,
        calls: 4,
        notes: 31,
        dropped: 2,
        refused: 0,
        failed: 0,
        passed: 1,
        tokens_in: 91_806,
        tokens_out: 7_340,
    }
}

#[test]
fn the_derive_output_in_the_plain_view_and_on_a_terminal() {
    assert_eq!(
        bilbo_cli::derive::view::plain(&derived(), 48),
        include_str!("snapshots/derive-output.txt")
    );
    assert_eq!(
        bilbo_cli::derive::view::human(
            &bilbo_cli::derive::view::Ran {
                totals: &derived(),
                millis: 48_000,
                committed: &bilbo_cli::derive::view::Committed {
                    notes: 31,
                    ..Default::default()
                },
                trouble: false,
            },
            &View::HUMAN
        ),
        include_str!("snapshots/derive-output.human.ansi")
    );
}

#[test]
fn the_dry_run_in_the_plain_view() {
    use bilbo_cli::derive::view::{Dry, EntryRow, KindRow, NotDue, lines};
    use bilbo_derive::instruction::Origin;
    let dry = Dry {
        by_scope: false,
        tags: None,
        summaries: None,
        off: vec!["derive.enabled is false".to_owned()],
        kinds: vec![
            KindRow {
                kind: "session".to_owned(),
                origin: Origin::Shipped,
                instruction: "9f86d081884c7d65".to_owned(),
            },
            KindRow {
                kind: "markdown".to_owned(),
                origin: Origin::File(PathBuf::from("/home/me/notes/markdown.txt")),
                instruction: "4c1a70b9e2d355f0".to_owned(),
            },
        ],
        named: 412,
        left_out: 14,
        due: 37,
        not_due: NotDue {
            growing: 12,
            covered: 340,
            belongs: 9,
            passed: 2,
            labels: 1,
        },
        calls: 20,
        entries: 14,
        tokens: 380_122,
        limit: 20,
        provider: vec![
            "provider: anthropic, via api, model claude-haiku-5-5, at https://api.anthropic.com/v1/messages"
                .to_owned(),
            "version: 2026-10-21".to_owned(),
            "key: the variable ANTHROPIC_API_KEY, which is set".to_owned(),
        ],
        entry_rows: vec![
            EntryRow {
                entry: Id::parse("01M6ZGE4KTBYYH07AS2KVMSCAF").expect("an id"),
                state: "covered".to_owned(),
                holder: Some(Id::parse("01M7Q9TDMQ9SBDXT8T7VKDGZVH").expect("an id")),
                notes: 12,
            },
            EntryRow {
                entry: Id::parse("01M6ZGF2D0XH5T0S4B7W1N9RQK").expect("an id"),
                state: "left out: derive.not_in".to_owned(),
                holder: None,
                notes: 0,
            },
        ],
    };
    let mut text = lines(&dry).join("\n");
    text.push('\n');
    assert_eq!(text, include_str!("snapshots/derive-dry-run.txt"));
    assert_eq!(
        dry_human_text(&dry),
        include_str!("snapshots/derive-dry-run.human.ansi")
    );
}

fn dry_human_text(dry: &bilbo_cli::derive::view::Dry) -> String {
    let view = View {
        home: Some("/home/me"),
        ..View::HUMAN
    };
    let mut text =
        bilbo_cli::derive::view::dry_human(dry, &view, bilbo_cli::derive::view::Lines::Whole)
            .join("\n");
    text.push('\n');
    text
}

#[test]
fn the_dry_run_with_the_tags_on_in_the_plain_view() {
    use bilbo_cli::derive::view::{Dry, KindRow, NotDue, TagsDry, lines};
    use bilbo_derive::instruction::Origin;
    let dry = Dry {
        by_scope: false,
        summaries: None,
        tags: Some(TagsDry {
            due: 37,
            calls: 16,
            tokens: 17212,
            pick: 5,
            model: None,
            instruction: Some((Origin::Shipped, "a5d31572b3105b1b".to_owned())),
            rows: Vec::new(),
        }),
        off: Vec::new(),
        kinds: vec![
            KindRow {
                kind: "session".to_owned(),
                origin: Origin::Shipped,
                instruction: "9f86d081884c7d65".to_owned(),
            },
            KindRow {
                kind: "markdown".to_owned(),
                origin: Origin::File(PathBuf::from("/home/me/notes/markdown.txt")),
                instruction: "4c1a70b9e2d355f0".to_owned(),
            },
        ],
        named: 405,
        left_out: 14,
        due: 37,
        not_due: NotDue {
            growing: 12,
            covered: 340,
            belongs: 9,
            passed: 2,
            labels: 1,
        },
        calls: 4,
        entries: 4,
        tokens: 61_200,
        limit: 20,
        provider: vec![
            "provider: anthropic, via api, model claude-haiku-5-5, at https://api.anthropic.com/v1/messages"
                .to_owned(),
            "version: 2026-10-21".to_owned(),
            "key: the variable ANTHROPIC_API_KEY, which is set".to_owned(),
        ],
        entry_rows: Vec::new(),
    };
    let mut text = lines(&dry).join("\n");
    text.push('\n');
    assert_eq!(text, include_str!("snapshots/derive-dry-run-tags.txt"));
    assert_eq!(
        dry_human_text(&dry),
        include_str!("snapshots/derive-dry-run-tags.human.ansi")
    );
}

#[test]
fn the_dry_run_with_the_summary_on_in_the_plain_view() {
    use bilbo_cli::derive::view::{
        Dry, EntryRow, KindRow, NotDue, SummariesDry, SummaryRow, TagsDry, TagsRow, lines,
    };
    use bilbo_derive::instruction::Origin;
    let dry = Dry {
        by_scope: false,
        off: Vec::new(),
        kinds: vec![KindRow {
            kind: "session".to_owned(),
            origin: Origin::Shipped,
            instruction: "9f86d081884c7d65".to_owned(),
        }],
        named: 412,
        left_out: 14,
        due: 37,
        not_due: NotDue {
            growing: 12,
            covered: 340,
            belongs: 9,
            passed: 2,
            labels: 1,
        },
        calls: 12,
        entries: 8,
        tokens: 228_300,
        limit: 20,
        provider: vec![
            "provider: anthropic, via api, model claude-haiku-5-5, at https://api.anthropic.com/v1/messages"
                .to_owned(),
            "version: 2026-10-21".to_owned(),
            "key: the variable ANTHROPIC_API_KEY, which is set".to_owned(),
        ],
        entry_rows: vec![
            EntryRow {
                entry: Id::parse("01M6ZGE4KTBYYH07AS2KVMSCAF").expect("an id"),
                state: "covered".to_owned(),
                holder: Some(Id::parse("01M7Q9TDMQ9SBDXT8T7VKDGZVH").expect("an id")),
                notes: 12,
            },
            EntryRow {
                entry: Id::parse("01M6ZGF2D0XH5T0S4B7W1N9RQK").expect("an id"),
                state: "left out: no instruction".to_owned(),
                holder: None,
                notes: 0,
            },
        ],
        tags: Some(TagsDry {
            due: 37,
            calls: 2,
            tokens: 2140,
            pick: 5,
            model: None,
            instruction: Some((Origin::Shipped, "a5d31572b3105b1b".to_owned())),
            rows: vec![
                TagsRow {
                    entry: Id::parse("01M6ZGE4KTBYYH07AS2KVMSCAF").expect("an id"),
                    state: "asked".to_owned(),
                    held: vec!["garden".to_owned()],
                },
                TagsRow {
                    entry: Id::parse("01M6ZGF2D0XH5T0S4B7W1N9RQK").expect("an id"),
                    state: "not due: left out: no instruction".to_owned(),
                    held: Vec::new(),
                },
            ],
        }),
        summaries: Some(SummariesDry {
            due: 731,
            calls: 6,
            tokens: 14_210,
            instruction: (Origin::Shipped, "7fdf9f0d93f443e3".to_owned()),
            rows: vec![
                SummaryRow {
                    entry: Id::parse("01M6ZGE4KTBYYH07AS2KVMSCAF").expect("an id"),
                    state: "written".to_owned(),
                },
                SummaryRow {
                    entry: Id::parse("01M6ZGF2D0XH5T0S4B7W1N9RQK").expect("an id"),
                    state: "due".to_owned(),
                },
            ],
        }),
    };
    let mut text = lines(&dry).join("\n");
    text.push('\n');
    assert_eq!(text, include_str!("snapshots/derive-dry-run-summaries.txt"));
    assert_eq!(
        dry_human_text(&dry),
        include_str!("snapshots/derive-dry-run-summaries.human.ansi")
    );
}

#[test]
fn the_dry_run_with_a_row_of_each_kind_and_a_scope_that_cannot_be_trusted() {
    use bilbo_cli::derive::view::{
        Dry, EntryRow, KindRow, NotDue, SummariesDry, SummaryRow, TagsDry, TagsRow,
    };
    use bilbo_derive::instruction::Origin;
    let dry = Dry {
        by_scope: false,
        off: Vec::new(),
        kinds: vec![KindRow {
            kind: "session".to_owned(),
            origin: Origin::Shipped,
            instruction: "9f86d081884c7d65".to_owned(),
        }],
        named: 1,
        left_out: 0,
        due: 1,
        not_due: NotDue::default(),
        calls: 1,
        entries: 1,
        tokens: 1,
        limit: 20,
        provider: Vec::new(),
        entry_rows: vec![EntryRow {
            entry: Id::parse("01M6ZGE4KTBYYH07AS2KVMSCAF").expect("an id"),
            state: "due".to_owned(),
            holder: None,
            notes: 0,
        }],
        tags: Some(TagsDry {
            due: 1,
            calls: 1,
            tokens: 1,
            pick: 5,
            model: None,
            instruction: Some((Origin::Shipped, "a5d31572b3105b1b".to_owned())),
            rows: vec![TagsRow {
                entry: Id::parse("01M6ZGE4KTBYYH07AS2KVMSCAF").expect("an id"),
                state: "due".to_owned(),
                held: Vec::new(),
            }],
        }),
        summaries: Some(SummariesDry {
            due: 1,
            calls: 1,
            tokens: 1,
            instruction: (Origin::Shipped, "7fdf9f0d93f443e3".to_owned()),
            rows: vec![SummaryRow {
                entry: Id::parse("01M6ZGE4KTBYYH07AS2KVMSCAF").expect("an id"),
                state: "due".to_owned(),
            }],
        }),
    };
    assert_eq!(
        dry_human_text(&dry),
        include_str!("snapshots/derive-dry-run-rows.human.ansi")
    );
    assert_eq!(
        bilbo_cli::derive::dry_outcome(dry.clone(), bilbo_cli::derive::view::Lines::Whole)
            .stdout(&View::PLAIN),
        include_str!("snapshots/derive-dry-run-rows.txt")
    );
    let untrusted =
        bilbo_cli::derive::dry_outcome(dry.clone(), bilbo_cli::derive::view::Lines::OffOnly);
    assert_eq!(
        untrusted.stdout(&View::HUMAN),
        include_str!("snapshots/derive-dry-run-untrusted.human.ansi")
    );
    assert_eq!(
        untrusted.stdout(&View::PLAIN),
        include_str!("snapshots/derive-dry-run-untrusted.txt")
    );
    let off = Dry {
        off: vec!["derive.enabled is false".to_owned()],
        ..dry
    };
    let untrusted = bilbo_cli::derive::dry_outcome(off, bilbo_cli::derive::view::Lines::OffOnly);
    assert_eq!(
        untrusted.stdout(&View::HUMAN),
        include_str!("snapshots/derive-dry-run-untrusted-off.human.ansi")
    );
    assert_eq!(
        untrusted.stdout(&View::PLAIN),
        include_str!("snapshots/derive-dry-run-untrusted-off.txt")
    );
}

#[test]
fn the_digest_page_is_the_same_from_every_help_form_and_on_a_terminal() {
    let page = include_str!("snapshots/digest-help.txt");
    for form in [
        &["digest", "--help"][..],
        &["digest", "-h"],
        &["help", "digest"],
        &["help", "digest", "--help"],
    ] {
        assert_eq!(stdout(form, &View::PLAIN), page, "{form:?}");
    }
    assert_eq!(
        stdout(&["digest", "--help"], &View::HUMAN),
        include_str!("snapshots/digest-help.human.ansi")
    );
    assert_eq!(stdout(&["digest", "--help"], &unpainted()), page);
}

const SUMMARY: &str = "The user asked the assistant to thin the carrot rows in the north bed of /home/me/src/garden and to count the seedlings that were left. The assistant counted 142 seedlings in four rows and told the user to wait for the second leaves before thinning again, because the first leaves tear when the soil dries out.";

fn row(
    entry: &str,
    capture: Option<&str>,
    shared_short: bool,
    said: bilbo_search::digest::Said,
) -> bilbo_search::digest::Row {
    bilbo_search::digest::Row {
        entry: Id::parse(entry).expect("an id"),
        capture: capture.and_then(|text| CaptureLabel::new(text.to_owned())),
        score: 1.0,
        shared_short,
        said,
    }
}

fn passage(
    first: u64,
    count: u64,
    day: &str,
    folder: Option<&str>,
    line: Option<&str>,
    written: Option<&str>,
) -> bilbo_search::digest::Said {
    bilbo_search::digest::Said::Passage {
        records: RecordRange { first, count },
        day: day.to_owned(),
        folder: folder.map(str::to_owned),
        line: line.map(str::to_owned),
        written: written.map(str::to_owned),
        summary: None,
    }
}

fn digested() -> Vec<(&'static str, Vec<bilbo_search::digest::Row>)> {
    let cut: String = SUMMARY
        .chars()
        .take(299)
        .chain(std::iter::once('\u{2026}'))
        .collect();
    assert_eq!(cut.chars().count(), 300);
    let title = |text: &str| bilbo_search::digest::Said::Entry {
        title: Some(text.to_owned()),
        summary: None,
    };
    vec![
        (
            "files",
            vec![
                row(
                    "01JC5Q3V7XKM4P8R2T6W9YB0DG",
                    Some("file:/home/me/notes/garden-log.md"),
                    true,
                    title("The garden log"),
                ),
                row(
                    "01JC5Q3V7XKM4P8R2T6W9YB0DH",
                    Some("file:/home/me/notes/shed-roof.md"),
                    false,
                    bilbo_search::digest::Said::Entry {
                        title: None,
                        summary: None,
                    },
                ),
            ],
        ),
        (
            "sessions",
            vec![
                row(
                    "01M6ZGE4KTBYYH07AS2KVMSCAF",
                    None,
                    false,
                    passage(
                        3,
                        5,
                        "2026-11-07",
                        Some("/home/me/src/garden"),
                        Some(
                            "user: Thin the carrot rows, then tell me how many seedlings are left.",
                        ),
                        Some(&cut),
                    ),
                ),
                row(
                    "01M6ZFZ0V5T2K1X8Q4W7N9R3HB",
                    None,
                    false,
                    passage(18, 4, "2026-11-02", None, None, None),
                ),
            ],
        ),
        (
            "notes",
            vec![row(
                "01M7A2C4E6G8J0K2M4P6R8T0V2",
                None,
                false,
                passage(
                    1,
                    1,
                    "2026-11-06",
                    None,
                    Some("The beet seeds are in the drawer by the door."),
                    None,
                ),
            )],
        ),
    ]
}

#[test]
fn the_digest_rows_in_both_views() {
    let owned = digested();
    let shown: Vec<bilbo_cli::digest::view::Shown<'_>> = owned
        .iter()
        .map(|(word, rows)| bilbo_cli::digest::view::Shown { word, rows })
        .collect();
    assert_eq!(
        bilbo_cli::digest::view::lists(&shown, &View::PLAIN),
        include_str!("snapshots/digest-output.txt")
    );
    assert_eq!(
        bilbo_cli::digest::view::lists(&shown, &View::HUMAN),
        include_str!("snapshots/digest-output.human.ansi")
    );
}

fn with_summary(
    rows: &mut [(&'static str, Vec<bilbo_search::digest::Row>)],
    word: &str,
    at: usize,
    text: &str,
) {
    let list = rows
        .iter_mut()
        .find(|(held, _)| *held == word)
        .expect("a list");
    match &mut list.1[at].said {
        bilbo_search::digest::Said::Entry { summary, .. }
        | bilbo_search::digest::Said::Passage { summary, .. } => *summary = Some(text.to_owned()),
    }
}

#[test]
fn the_digest_rows_with_summaries_in_both_views() {
    let mut owned = digested();
    with_summary(
        &mut owned,
        "files",
        0,
        "The vegetable beds since March: what was sown in each, the thinning dates of the carrots, and the drainage of the north bed, which is still open.",
    );
    with_summary(
        &mut owned,
        "sessions",
        0,
        "Thinning the carrots of the north bed: 142 seedlings counted in four rows, and a second thinning planned once the second leaves show.",
    );
    with_summary(
        &mut owned,
        "sessions",
        1,
        "The weed in the corner of the bed, which was not identified.",
    );
    with_summary(&mut owned, "notes", 0, "Where the seeds are kept.");
    let shown: Vec<bilbo_cli::digest::view::Shown<'_>> = owned
        .iter()
        .map(|(word, rows)| bilbo_cli::digest::view::Shown { word, rows })
        .collect();
    assert_eq!(
        bilbo_cli::digest::view::lists(&shown, &View::PLAIN),
        include_str!("snapshots/digest-summaries.txt")
    );
    assert_eq!(
        bilbo_cli::digest::view::lists(&shown, &View::HUMAN),
        include_str!("snapshots/digest-summaries.human.ansi")
    );
}

const HOME: &str = "/Users/you";
const DIRS: [&str; 15] = [
    "Desktop",
    "Developer",
    "Developer/garden",
    "Developer/shed",
    "Developer/website",
    "Downloads",
    "Field Trips",
    "Library",
    "Library/Mobile Documents",
    "Music",
    "Pictures",
    "work",
    "work/notes",
    "work/site",
    "Documents/other",
];

fn outside_home(name: &str, at: usize) -> String {
    let value = outside::of(name)[at];
    value
        .strip_prefix("~/")
        .unwrap_or_else(|| panic!("{value} is under the home"))
        .to_owned()
}

fn dirs() -> Vec<String> {
    let mut dirs: Vec<String> = DIRS.iter().map(|dir| (*dir).to_owned()).collect();
    dirs.extend([
        outside_home("setup-walk", 0),
        outside_home("setup-walk", 1),
        outside_home("setup-walk", 2),
        outside_home("setup-walk", 3),
        outside_home("setup-folders", 3),
    ]);
    dirs
}

struct Disk;

impl bilbo_cli::setup::screen::Looks for Disk {
    fn kept_out(&self, path: &std::path::Path) -> Option<String> {
        let path = path.to_string_lossy().to_lowercase();
        [
            ("/users/you/documents", "~/Documents"),
            ("/users/you/desktop", "~/Desktop"),
            ("/users/you/downloads", "~/Downloads"),
            ("/users/you/library/mobile documents", "iCloud Drive"),
            ("/volumes", "/Volumes"),
        ]
        .iter()
        .find_map(|(place, name)| {
            (path == *place || path.starts_with(&format!("{place}/"))).then(|| (*name).to_owned())
        })
    }

    fn link(&self, _: &std::path::Path) -> bilbo_cli::setup::screen::Linked {
        bilbo_cli::setup::screen::Linked::No
    }

    fn canonical(&self, path: &std::path::Path) -> std::path::PathBuf {
        path.to_path_buf()
    }

    fn probe(&self, path: &std::path::Path) -> bilbo_cli::setup::screen::Probed {
        if dirs()
            .iter()
            .any(|dir| path == std::path::Path::new(&format!("{HOME}/{dir}")))
        {
            bilbo_cli::setup::screen::Probed::Folder(path.to_path_buf())
        } else {
            bilbo_cli::setup::screen::Probed::Nothing
        }
    }

    fn found(&self) -> Vec<bilbo_cli::setup::screen::Suggested> {
        [
            (outside_home("setup-walk", 0), Some("Obsidian vault")),
            (outside_home("setup-walk", 2), Some("Obsidian vault")),
            (outside_home("setup-folders", 3), None),
        ]
        .into_iter()
        .map(|(name, hint)| bilbo_cli::setup::screen::Suggested {
            path: std::path::PathBuf::from(format!("{HOME}/{name}")),
            hint: hint.map(str::to_owned),
        })
        .collect()
    }
}

const WALK: [&str; 14] = [
    "down", " ", "enter", "y", "down", " ", "down", "{field}", "tab", "enter", "enter", "y",
    "enter", "enter",
];

fn walked() -> bilbo_cli::setup::screen::State {
    let mut state = walking(&WALK);
    finish_walk(&mut state);
    state
}

fn typed(part: &str) -> String {
    match part {
        "{refused}" => outside::of("setup-folders-refused")[4].to_owned(),
        "{field}" => outside::of("setup-walk")[3].chars().take(4).collect(),
        other => other.to_owned(),
    }
}

fn walking(parts: &[&str]) -> bilbo_cli::setup::screen::State {
    use bilbo_cli::console::keys::Key;
    use bilbo_cli::setup::folders::Listing;
    use bilbo_cli::setup::screen::{
        Command, Decided, InForce, Input, ModelNow, Now, Place, Provider, Scheduler, ToolNow,
        start, step,
    };
    let home = std::path::PathBuf::from(HOME);
    let tool = |word: &'static str, sessions: Option<&str>| ToolNow {
        word,
        found: true,
        enabled: true,
        switch: Decided::Undecided,
        sessions: sessions.map(std::path::PathBuf::from),
    };
    let provider = |word: &'static str, model: &str| Provider {
        word,
        model: model.to_owned(),
        command: Command::Empty,
        place: Place::Keychain,
    };
    let now = Now {
        ask: false,
        home: home.clone(),
        config: home.join(outside_home("setup-walk", 5)),
        root: home.join(".local/share/bilbo"),
        root_id: home.join(".local/share/bilbo"),
        default_notes: home.join(outside_home("setup-walk", 4)),
        notes: Some(home.join(outside_home("setup-walk", 4))),
        session: "session".to_owned(),
        markdown: "markdown".to_owned(),
        tools: vec![
            tool("claude", Some("/Users/you/.claude/projects")),
            tool("codex", Some("/Users/you/.codex/sessions")),
            tool("agy", Some("/Users/you/.gemini/antigravity-cli/brain")),
        ],
        declares: false,
        tables: Vec::new(),
        model: ModelNow {
            undecided: true,
            variable: None,
            enabled: false,
            provider: None,
            all: Vec::new(),
            names: Vec::new(),
            not_in: Vec::new(),
            login_found: true,
            in_force: InForce::Nothing,
            providers: vec![
                provider("anthropic", "claude-sonnet-5-5"),
                provider("openai", "gpt-6.1-sol"),
            ],
        },
        refresh: 10,
        derive: 30,
        scheduler: Scheduler::Found,
        most: 5,
        names: 2000,
        suggested: true,
    };
    let mut state = start(std::sync::Arc::new(now), &Disk);
    for part in parts {
        let part = typed(part);
        let keys: Vec<Key> = match part.as_str() {
            "down" => vec![Key::Down],
            "enter" => vec![Key::Enter],
            "tab" => vec![Key::Tab],
            text => text.chars().map(Key::Char).collect(),
        };
        for key in keys {
            let (next, request) = step(state, &Disk, Input::Key(key));
            state = next;
            if let Some(folder) = request {
                let mut names: Vec<String> = dirs()
                    .iter()
                    .map(|dir| std::path::PathBuf::from(format!("{HOME}/{dir}")))
                    .filter(|dir| dir.parent() == Some(folder.as_path()))
                    .filter(|dir| bilbo_cli::setup::screen::Looks::kept_out(&Disk, dir).is_none())
                    .filter_map(|dir| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
                    .collect();
                names.sort();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                state = step(
                    state,
                    &Disk,
                    Input::Listing(folder.clone(), Listing::under(&folder, &names, false)),
                )
                .0;
            }
            if let Some(bilbo_cli::setup::screen::Job::Probe(id, path)) = state.job.take() {
                let answer = bilbo_cli::setup::screen::Looks::probe(&Disk, &path);
                state = step(state, &Disk, Input::Probed(id, path, answer)).0;
            }
        }
    }
    state
}

fn finish_walk(state: &mut bilbo_cli::setup::screen::State) {
    let landed = bilbo_cli::setup::landing::Landing::Written {
        made: bilbo_cli::setup::landing::Made::Untyped,
        saved: bilbo_cli::setup::landing::Saved::Written {
            config: state.now.config.clone(),
            bytes: Vec::new(),
            unsynced: None,
            followed: None,
        },
    };
    let said = bilbo_cli::setup::plan::after_yes(state, &landed);
    state.hist.extend(said.blocks);
    state.hist.push(bilbo_cli::setup::plan::finish(
        false,
        &["Claude Code".to_owned(), "Antigravity".to_owned()],
    ));
}

fn asked_after(parts: &[&str], view: &View) -> String {
    let frame = bilbo_cli::setup::draw::render(&walking(parts), view);
    format!("{}\n", frame.open.join("\n"))
}

const OPEN_SCREENS: [(&str, &[&str], &str, &str); 11] = [
    (
        "setup-tools",
        &["down", " "],
        include_str!("snapshots/setup-tools.human.ansi"),
        include_str!("snapshots/setup-tools.txt"),
    ),
    (
        "setup-notes",
        &["down", " ", "enter"],
        include_str!("snapshots/setup-notes.human.ansi"),
        include_str!("snapshots/setup-notes.txt"),
    ),
    (
        "setup-folders",
        &["down", " ", "enter", "y", "down", " "],
        include_str!("snapshots/setup-folders.human.ansi"),
        include_str!("snapshots/setup-folders.txt"),
    ),
    (
        "setup-folders-add",
        &["down", " ", "enter", "y", "down", " ", "down"],
        include_str!("snapshots/setup-folders-add.human.ansi"),
        include_str!("snapshots/setup-folders-add.txt"),
    ),
    (
        "setup-folders-typing",
        &["down", " ", "enter", "y", "down", " ", "down", "{field}"],
        include_str!("snapshots/setup-folders-typing.human.ansi"),
        include_str!("snapshots/setup-folders-typing.txt"),
    ),
    (
        "setup-folders-typed",
        &[
            "down", " ", "enter", "y", "down", " ", "down", "{field}", "tab",
        ],
        include_str!("snapshots/setup-folders-typed.human.ansi"),
        include_str!("snapshots/setup-folders-typed.txt"),
    ),
    (
        "setup-folders-typed-add-words",
        &[
            "down",
            " ",
            "enter",
            "y",
            "down",
            " ",
            "down",
            "Add a folder",
        ],
        include_str!("snapshots/setup-folders-typed-add-words.human.ansi"),
        include_str!("snapshots/setup-folders-typed-add-words.txt"),
    ),
    (
        "setup-folders-refused",
        &[
            "down",
            " ",
            "enter",
            "y",
            "down",
            " ",
            "down",
            "{refused}",
            "enter",
        ],
        include_str!("snapshots/setup-folders-refused.human.ansi"),
        include_str!("snapshots/setup-folders-refused.txt"),
    ),
    (
        "setup-model",
        &[
            "down", " ", "enter", "y", "down", " ", "down", "{field}", "tab", "enter", "enter",
        ],
        include_str!("snapshots/setup-model.human.ansi"),
        include_str!("snapshots/setup-model.txt"),
    ),
    (
        "setup-way",
        &[
            "down", " ", "enter", "y", "down", " ", "down", "{field}", "tab", "enter", "enter", "y",
        ],
        include_str!("snapshots/setup-way.human.ansi"),
        include_str!("snapshots/setup-way.txt"),
    ),
    (
        "setup-apply",
        &[
            "down", " ", "enter", "y", "down", " ", "down", "{field}", "tab", "enter", "enter",
            "y", "enter",
        ],
        include_str!("snapshots/setup-apply.human.ansi"),
        include_str!("snapshots/setup-apply.txt"),
    ),
];

#[test]
fn the_open_screens_of_setup() {
    let painted = View {
        columns: 80,
        home: None,
        ..View::HUMAN
    };
    let ascii = View {
        paint: false,
        unicode: false,
        ..painted
    };
    for (name, parts, human, plain) in OPEN_SCREENS {
        assert_eq!(asked_after(parts, &painted), human, "{name}, painted");
        assert_eq!(asked_after(parts, &ascii), plain, "{name}, ascii");
    }
}

fn screen_of(view: &View) -> String {
    let frame = bilbo_cli::setup::draw::render(&walked(), view);
    let mut lines: Vec<String> = frame.history.into_iter().flatten().collect();
    lines.extend(frame.open);
    format!("{}\n", lines.join("\n"))
}

#[test]
fn the_setup_walk_in_three_views() {
    let painted = View {
        columns: 80,
        home: None,
        ..View::HUMAN
    };
    let unpainted = View {
        paint: false,
        ..painted
    };
    let ascii = View {
        paint: false,
        unicode: false,
        ..painted
    };
    assert_eq!(
        screen_of(&painted),
        include_str!("snapshots/setup-walk.human.ansi")
    );
    assert_eq!(
        screen_of(&unpainted),
        include_str!("snapshots/setup-walk.plain.txt")
    );
    assert_eq!(screen_of(&ascii), include_str!("snapshots/setup-walk.txt"));
}

#[test]
fn the_setup_report_in_two_views() {
    use bilbo_cli::setup::plan::Case;
    use bilbo_cli::setup::screen::{Place, Scheduler};
    use bilbo_cli::setup::view::{KeyLine, Person, sentences};
    use bilbo_setup::report::{Report, Status};
    let mut report = Report::default();
    for (step, status, detail) in [
        ("notes", Status::Installed, "made /home/me/notes"),
        ("claude", Status::Installed, "bilbo@bilbo"),
        ("codex", Status::Skipped, "setup.codex.enabled is false"),
        ("codex-hooks", Status::Skipped, "the codex step was skipped"),
        ("agy", Status::Skipped, "agy is not on PATH"),
        ("refresh-timer", Status::Installed, "every 10m"),
        ("derive-timer", Status::Installed, "every 30m"),
    ] {
        report.push(step, status, detail.to_owned());
    }
    let person = Person {
        notes: "~/notes".to_owned(),
        notes_made: true,
        notes_followed: false,
        refresh: 10,
        derive: 30,
        scheduler: Scheduler::Found,
        home: std::path::PathBuf::from("/home/me"),
        model: Case::Sends,
        key: Some(KeyLine::Saved(Place::Keychain)),
        found: vec!["claude"],
    };
    let painted = View {
        columns: 80,
        home: None,
        ..View::HUMAN
    };
    let plain = View {
        paint: false,
        ..painted
    };
    let text = |view: &View| format!("{}\n", sentences(&report, &person, view).join("\n"));
    assert_eq!(
        text(&painted),
        include_str!("snapshots/setup-report.human.ansi")
    );
    assert_eq!(text(&plain), include_str!("snapshots/setup-report.txt"));
}

fn both(lines: &[String]) -> String {
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

#[test]
fn the_refusal_of_a_follow_in_both_views() {
    use bilbo_cli::remember::save::{Refusal, Remedy};
    let at = bilbo_entries::follows::Follow {
        path: PathBuf::from("/home/me/notes/garden"),
        kind: Some("markdown".to_owned()),
    };
    let tables = Refusal {
        config: PathBuf::from("/home/me/.config/bilbo/config.toml"),
        reason: "it is a symbolic link".to_owned(),
        remedy: Remedy::Tables(bilbo_cli::remember::save::table(&at)),
    }
    .message();
    assert_eq!(
        both(&tables.lines(&View::PLAIN)),
        include_str!("snapshots/remember-follow-refused.txt")
    );
    assert_eq!(
        both(&tables.lines(&View::HUMAN)),
        include_str!("snapshots/remember-follow-refused.human.ansi")
    );
    let long = bilbo_entries::follows::Follow {
        path: PathBuf::from(
            "/home/me/notes/garden/beds/2026-11/what-grows-in-the-south-bed-from-the-first-spring-on",
        ),
        kind: Some("markdown".to_owned()),
    };
    let inline = Refusal {
        config: PathBuf::from("/home/me/.config/bilbo/config.toml"),
        reason: "it declares follow as an inline array".to_owned(),
        remedy: Remedy::ArrayItem(bilbo_cli::console::settings::inline_follow(&long)),
    }
    .message();
    assert_eq!(
        both(&inline.lines(&View::PLAIN)),
        include_str!("snapshots/remember-follow-refused-inline.txt")
    );
    assert_eq!(
        both(&inline.lines(&View::HUMAN)),
        include_str!("snapshots/remember-follow-refused-inline.human.ansi")
    );
}

#[test]
fn a_refusal_for_a_held_id_in_both_views() {
    let [path, id, held] = outside::of("remember-refused-held") else {
        panic!("the three values of the fixture");
    };
    let item = Item {
        path: PathBuf::from(path),
        outcome: Outcome::Refused(format!("its id {id} is held by {held}")),
        moved: None,
        carried: None,
        withdrew: None,
        forgotten: None,
        held_by: Some(bilbo_store::labels::CaptureLabel::new((*held).to_owned()).expect("a label")),
        tagged: false,
        recorded: false,
    };
    let output = Output {
        target: PathBuf::from("/notes"),
        kind: Some("markdown".to_owned()),
        claimed: 1,
        items: vec![item],
        records: 0,
        raw_bytes: 0,
        stored_bytes: 0,
        tagged: 0,
        left_in_recall: 0,
    };
    let said = bilbo_cli::remember::messages::refusals(&[output]);
    let lines = |view: &View| both(&said.iter().flat_map(|m| m.lines(view)).collect::<Vec<_>>());
    assert_eq!(
        lines(&View::PLAIN),
        include_str!("snapshots/remember-refused-held.txt")
    );
    assert_eq!(
        lines(&View::HUMAN),
        include_str!("snapshots/remember-refused-held.human.ansi")
    );
}

fn recall_diagnostics(stand: bilbo_search::recall::Stand, view: &View) -> String {
    let mut output = recalled();
    output.hits = Vec::new();
    output.apart = Vec::new();
    output.stand = stand;
    output.searched = 1412;
    let finished = bilbo_search::recall::Finished {
        result: Ok(output),
        unlogged: None,
    };
    let outcome = bilbo_cli::recall::outcome(
        finished,
        &bilbo_store::segments::Cache::Absent,
        &Asked::default(),
    )
    .expect("an outcome");
    both(&outcome.stderr_lines(view))
}

#[test]
fn recall_says_the_index_is_behind_in_both_views() {
    let stand = bilbo_search::recall::Stand::Behind(3);
    assert_eq!(
        recall_diagnostics(stand, &View::PLAIN),
        include_str!("snapshots/recall-behind.txt")
    );
    assert_eq!(
        recall_diagnostics(stand, &View::HUMAN),
        include_str!("snapshots/recall-behind.human.ansi")
    );
}

#[test]
fn recall_says_nothing_is_kept_yet_in_both_views() {
    use bilbo_store::segments::{Cache, Holding};
    let mut output = recalled();
    output.hits = Vec::new();
    output.apart = Vec::new();
    output.stand = bilbo_search::recall::Stand::Withheld;
    let outcome = bilbo_cli::recall::outcome_holding(
        bilbo_search::recall::Finished {
            result: Ok(output),
            unlogged: Some("this store has no state folder that bilbo checked".to_owned()),
        },
        &Cache::Unlocked,
        &Asked::default(),
        Holding::Nothing,
    )
    .expect("an outcome");
    assert_eq!(outcome.exit_code(), 1);
    assert_eq!(
        both(&outcome.stderr_lines(&View::PLAIN)),
        include_str!("snapshots/recall-empty-store.txt")
    );
    assert_eq!(
        both(&outcome.stderr_lines(&View::HUMAN)),
        include_str!("snapshots/recall-empty-store.human.ansi")
    );
}

#[test]
fn reindex_says_nothing_is_kept_yet_to_a_person_only() {
    use bilbo_cli::console::closing::Closing;
    use bilbo_store::segments::Holding;
    let outcome = bilbo_cli::reindex::outcome(
        bilbo_search::work::Output {
            index_bytes: 4710,
            ..Default::default()
        },
        Closing::default(),
        794,
        Holding::Nothing,
    );
    assert_eq!(
        outcome.stdout(&View::HUMAN),
        include_str!("snapshots/reindex-empty.human.ansi")
    );
    assert_eq!(
        outcome.stdout(&View::PLAIN),
        include_str!("snapshots/reindex-empty.txt")
    );
}

#[test]
fn recall_says_no_search_ran_in_both_views() {
    let stand = bilbo_search::recall::Stand::NoIndex;
    assert_eq!(
        recall_diagnostics(stand, &View::PLAIN),
        include_str!("snapshots/recall-no-index.txt")
    );
    assert_eq!(
        recall_diagnostics(stand, &View::HUMAN),
        include_str!("snapshots/recall-no-index.human.ansi")
    );
}

#[test]
fn what_exclude_left_out_and_forgot_in_both_views() {
    use bilbo_cli::remember::excluded;
    use bilbo_entries::exclude::sweep::{Left, Swept};

    let [path, folder] = outside::of("refresh-excluded") else {
        panic!("the two values of the fixture");
    };
    let why = &format!("exclude names the path {folder}");
    let mut by_hand = summary_output(
        vec![summary_item(path, Outcome::Excluded(why.to_owned()))],
        0,
        (0, 0, 0),
    );
    by_hand.target = PathBuf::from(path);
    let said = bilbo_cli::remember::outcome(
        by_hand,
        Vec::new(),
        bilbo_cli::console::closing::Closing::default(),
        false,
        true,
    );
    assert_eq!(said.exit_code(), 1);
    assert_eq!(
        streams(&said, &View::PLAIN),
        include_str!("snapshots/remember-excluded.txt")
    );
    assert_eq!(
        streams(&said, &View::HUMAN),
        include_str!("snapshots/remember-excluded.human.ansi")
    );

    let kept = Kept {
        outputs: vec![summary_output(
            vec![
                summary_item(
                    "/home/me/notes/beds.md",
                    Outcome::Unchanged(Id::from_bytes([1; 16])),
                ),
                summary_item(path, Outcome::Excluded(why.to_owned())),
            ],
            1,
            (0, 0, 0),
        )],
        swept: Swept {
            left: vec![Left {
                path: PathBuf::from(path),
                why: why.to_owned(),
                id: Id::from_bytes([2; 16]),
                held: Some(Generation(1)),
                with: 1,
                file: true,
            }],
            unread: Vec::new(),
        },
    };
    let mut lines = excluded::excluded(&kept.outputs);
    lines.extend(excluded::forgot(&kept.swept.left));
    let passed = bilbo_cli::remember::follows::outcome(&kept, lines, false);
    assert_eq!(passed.exit_code(), 0);
    assert_eq!(
        streams(&passed, &View::PLAIN),
        include_str!("snapshots/refresh-excluded.txt")
    );
    assert_eq!(
        streams(&passed, &View::HUMAN),
        include_str!("snapshots/refresh-excluded.human.ansi")
    );
}

fn summary_item(name: &str, outcome: Outcome) -> Item {
    Item {
        path: PathBuf::from(name),
        outcome,
        moved: None,
        carried: None,
        withdrew: None,
        forgotten: None,
        held_by: None,
        tagged: false,
        recorded: false,
    }
}

fn summary_output(items: Vec<Item>, claimed: u64, sizes: (u64, u64, u64)) -> Output {
    Output {
        target: PathBuf::from("/notes"),
        kind: Some("markdown".to_owned()),
        claimed,
        items,
        records: sizes.0,
        raw_bytes: sizes.1,
        stored_bytes: sizes.2,
        tagged: 0,
        left_in_recall: 0,
    }
}

fn remembered_as(outputs: &[Output], by_hand: bool, trouble: bool) -> String {
    view::human_totals(
        &view::Totals::of(outputs),
        &view::Run { by_hand, trouble },
        &View::HUMAN,
    )
}

#[test]
fn the_summaries_of_remember_and_refresh_on_a_terminal() {
    let id = |byte: u8| Id::from_bytes([byte; 16]);
    let done = summary_output(
        vec![
            summary_item("/notes/a.md", Outcome::New(id(1))),
            summary_item("/notes/b.md", Outcome::New(id(2))),
        ],
        2,
        (12, 205, 812),
    );
    assert_eq!(
        remembered_as(std::slice::from_ref(&done), true, false),
        include_str!("snapshots/remember-done.human.ansi")
    );
    let plain_as = |outputs: &[Output]| view::plain_totals(&view::Totals::of(outputs));
    assert_eq!(
        plain_as(std::slice::from_ref(&done)),
        include_str!("snapshots/remember-done.txt")
    );
    let unchanged = summary_output(
        vec![
            summary_item("/notes/a.md", Outcome::Unchanged(id(1))),
            summary_item("/notes/b.md", Outcome::Unchanged(id(2))),
        ],
        2,
        (0, 0, 0),
    );
    assert_eq!(
        remembered_as(std::slice::from_ref(&unchanged), true, false),
        include_str!("snapshots/remember-nothing-new.human.ansi")
    );
    assert_eq!(
        plain_as(std::slice::from_ref(&unchanged)),
        include_str!("snapshots/remember-nothing-new.txt")
    );
    let mut tagged = unchanged.clone();
    for item in &mut tagged.items {
        item.tagged = true;
    }
    assert_eq!(
        remembered_as(std::slice::from_ref(&tagged), true, false),
        include_str!("snapshots/remember-tagged-only.human.ansi")
    );
    assert_eq!(
        plain_as(std::slice::from_ref(&tagged)),
        include_str!("snapshots/remember-tagged-only.txt")
    );
    assert_eq!(
        remembered_as(std::slice::from_ref(&done), false, false),
        include_str!("snapshots/refresh-done.human.ansi")
    );
    assert_eq!(
        plain_as(std::slice::from_ref(&done)),
        include_str!("snapshots/refresh-done.txt")
    );
    let nothing = summary_output(Vec::new(), 0, (0, 0, 0));
    let settings = defaults();
    let kinds = bilbo_cli::kinds(&settings).expect("the kinds");
    let files = Watching::of(Memory::new().folder("/"));
    let second = Watching::of(Memory::new().folder("/"));
    let follow = |path: &str, kind: Option<&str>| bilbo_entries::follows::Follow {
        path: PathBuf::from(path),
        kind: kind.map(str::to_owned),
    };
    let missing = [
        follow("/bilbo-no-such-folder/notes", None),
        follow("/bilbo-no-such-folder/vault", None),
    ];
    let gone = Pass::plan_in(
        Round {
            follows: &missing,
            ..round(&settings, &kinds)
        },
        &files,
    );
    let quiet =
        bilbo_cli::remember::follows::outcome(&Kept::default(), gone.messages.clone(), gone.failed);
    assert_eq!(
        streams(&quiet, &View::HUMAN),
        include_str!("snapshots/refresh-nothing.human.ansi")
    );
    assert_eq!(
        streams(&quiet, &View::PLAIN),
        include_str!("snapshots/refresh-nothing.txt")
    );
    assert_eq!(quiet.exit_code(), 0);
    for path in ["/bilbo-no-such-folder/notes", "/bilbo-no-such-folder/vault"] {
        assert!(
            files.asked().contains(&PathBuf::from(path)),
            "the planner asked the given files for {path}: {:?}",
            files.asked()
        );
    }
    let mut notes = nothing.clone();
    notes.target = PathBuf::from("/bilbo-no-such-folder/notes");
    notes.left_in_recall = 1240;
    let mut vault = nothing.clone();
    vault.target = PathBuf::from("/bilbo-no-such-folder/vault");
    vault.left_in_recall = 1;
    let left = [notes, vault];
    let mut said = gone.messages.clone();
    said.extend(bilbo_cli::remember::messages::left(&left));
    let stale = bilbo_cli::remember::follows::outcome(
        &Kept {
            outputs: left.to_vec(),
            ..Kept::default()
        },
        said,
        gone.failed,
    );
    assert_eq!(
        streams(&stale, &View::HUMAN),
        include_str!("snapshots/refresh-left.human.ansi")
    );
    assert_eq!(
        streams(&stale, &View::PLAIN),
        include_str!("snapshots/refresh-left.txt")
    );
    assert_eq!(stale.exit_code(), 0);
    let unknown = [
        follow("/bilbo-no-such-folder/notes", None),
        follow("/", Some("pdf")),
    ];
    let odd = Pass::plan_in(
        Round {
            follows: &unknown,
            ..round(&settings, &kinds)
        },
        &second,
    );
    assert!(
        second
            .asked()
            .contains(&PathBuf::from("/bilbo-no-such-folder/notes")),
        "the second planning asked its own files for the missing path: {:?}",
        second.asked()
    );
    let troubled =
        bilbo_cli::remember::follows::outcome(&Kept::default(), odd.messages.clone(), odd.failed);
    assert_eq!(
        streams(&troubled, &View::HUMAN),
        include_str!("snapshots/refresh-trouble.human.ansi")
    );
    assert_eq!(
        streams(&troubled, &View::PLAIN),
        include_str!("snapshots/refresh-trouble.txt")
    );
    assert_eq!(troubled.exit_code(), 1);
    assert_eq!(troubled.stdout(&View::PLAIN), quiet.stdout(&View::PLAIN));
    assert_eq!(
        remembered_as(std::slice::from_ref(&nothing), true, true),
        ""
    );
}

#[test]
fn the_summaries_of_reindex_on_a_terminal() {
    let done = bilbo_search::work::Output {
        entries: 2,
        chunks: 1,
        unread: Default::default(),
        failed: Vec::new(),
        index_bytes: 4710,
    };
    assert_eq!(
        bilbo_cli::reindex::view::human_with(&done, 794, false, false, &View::HUMAN),
        include_str!("snapshots/reindex-done.human.ansi")
    );
    assert_eq!(
        bilbo_cli::reindex::view::plain(&done, 794),
        include_str!("snapshots/reindex-done.txt")
    );
    let unread = bilbo_search::work::Output {
        entries: 0,
        chunks: 0,
        unread: [("pdf".to_owned(), 2)].into(),
        failed: Vec::new(),
        index_bytes: 4710,
    };
    assert_eq!(
        bilbo_cli::reindex::view::human_with(&unread, 794, false, false, &View::HUMAN),
        include_str!("snapshots/reindex-unread-only.human.ansi")
    );
    assert_eq!(
        bilbo_cli::reindex::view::plain(&unread, 794),
        include_str!("snapshots/reindex-unread-only.txt")
    );
    let left: Vec<String> = bilbo_cli::reindex::view::left_out(&reindexed())
        .iter()
        .flat_map(|message| message.lines(&View::HUMAN))
        .collect();
    assert_eq!(
        format!("{}\n", left.join("\n")),
        include_str!("snapshots/reindex-left-out.human.ansi")
    );
}

#[test]
fn the_summaries_of_derive_on_a_terminal() {
    use bilbo_cli::derive::view::{Committed, Ran, human};
    let counts = |entries, calls, notes, dropped, failed| bilbo_derive::run::Counts {
        entries,
        calls,
        notes,
        dropped,
        refused: 0,
        failed,
        passed: 0,
        tokens_in: 91_806,
        tokens_out: 7_340,
    };
    let none = Committed::default();
    let ran = |totals: &bilbo_derive::run::Counts, millis, committed: &Committed, trouble| {
        human(
            &Ran {
                totals,
                millis,
                committed,
                trouble,
            },
            &View::HUMAN,
        )
    };
    let plain_of = |totals: &bilbo_derive::run::Counts, millis: u64| {
        bilbo_cli::derive::view::plain(totals, millis / 1000)
    };
    let quiet = bilbo_derive::run::Counts::default();
    assert_eq!(
        ran(&quiet, 0, &none, false),
        include_str!("snapshots/derive-nothing.human.ansi")
    );
    assert_eq!(
        plain_of(&quiet, 0),
        include_str!("snapshots/derive-nothing.txt")
    );
    let failed = counts(1, 1, 0, 0, 1);
    assert_eq!(
        ran(&failed, 125_000, &none, true),
        include_str!("snapshots/derive-failed.human.ansi")
    );
    assert_eq!(
        plain_of(&failed, 125_000),
        include_str!("snapshots/derive-failed.txt")
    );
    let one_summary = Committed {
        summaries: 1,
        ..Committed::default()
    };
    assert_eq!(
        ran(&counts(1, 1, 0, 0, 0), 800, &one_summary, false),
        include_str!("snapshots/derive-summary-only.human.ansi")
    );
    assert_eq!(
        plain_of(&counts(1, 1, 0, 0, 0), 800),
        include_str!("snapshots/derive-summary-only.txt")
    );
    let wrote = Committed {
        notes: 2,
        ..Committed::default()
    };
    assert_eq!(
        ran(&counts(1, 1, 2, 0, 0), 5_000, &wrote, true),
        include_str!("snapshots/derive-ended-early.human.ansi")
    );
    assert_eq!(
        plain_of(&counts(1, 1, 2, 0, 0), 5_000),
        include_str!("snapshots/derive-ended-early.txt")
    );
    assert_eq!(
        bilbo_cli::derive::view::committed_only(&wrote, &View::HUMAN),
        "\x1b[33m▲\x1b[39m  wrote 2 notes\n"
    );
}

#[test]
fn a_message_wraps_to_the_narrow_window() {
    let totals = view::Totals::of(&[remembered()]);
    let outcome = bilbo_cli::console::outcome::Outcome::new(view::plain_totals(&totals))
        .with_human(move |narrow| {
            view::human_totals(
                &totals,
                &view::Run {
                    by_hand: true,
                    trouble: true,
                },
                narrow,
            )
        })
        .with_diagnostics(vec![bilbo_cli::console::message::Message::error(
            "cannot read /notes/garden/nothere.md: no such file or folder",
        )]);
    let narrow = View {
        columns: 40,
        ..View::HUMAN
    };
    assert_eq!(
        streams(&outcome, &narrow),
        include_str!("snapshots/message-narrow.human.ansi")
    );
    assert_eq!(
        streams(&outcome, &View::PLAIN),
        include_str!("snapshots/message-narrow.txt")
    );
}

#[test]
fn an_error_of_the_system_is_said_in_words_in_both_views() {
    use bilbo_settings::fault::Fault;
    let target = bilbo_entries::remember::Error::Target {
        path: std::path::PathBuf::from("/home/me/notes/nothere.md"),
        fault: Fault::new(std::io::Error::from_raw_os_error(2)),
    };
    let outcome = bilbo_cli::console::outcome::Outcome::new("").with_diagnostics(vec![
        bilbo_cli::console::message::Message::error(target.to_string()),
    ]);
    let person = View {
        home: Some("/home/me"),
        ..View::HUMAN
    };
    assert_eq!(
        streams(&outcome, &person),
        include_str!("snapshots/message-os-error.human.ansi")
    );
    assert_eq!(
        streams(&outcome, &View::PLAIN),
        include_str!("snapshots/message-os-error.txt")
    );
}

#[test]
fn recall_says_nothing_matched_in_both_views() {
    let nothing = bilbo_search::recall::Output {
        hits: Vec::new(),
        searched: 1412,
        stand: bilbo_search::recall::Stand::Current,
        left_out: 0,
        skipped: bilbo_search::recall::select::Skipped::default(),
        scope: None,
        apart: Vec::new(),
        expanded: Vec::new(),
        corrected: None,
        more: false,
        ended: None,
    };
    let finished = bilbo_search::recall::Finished {
        result: Ok(nothing),
        unlogged: None,
    };
    let outcome = bilbo_cli::recall::outcome(
        finished,
        &bilbo_store::segments::Cache::Absent,
        &Asked::default(),
    )
    .expect("an outcome");
    assert_eq!(
        both(&outcome.stderr_lines(&View::HUMAN)),
        include_str!("snapshots/recall-nothing.human.ansi")
    );
}

fn lines_of(outcome: &bilbo_cli::console::outcome::Outcome, view: &View) -> String {
    both(&outcome.stderr_lines(view))
}

#[test]
fn the_empty_note_says_only_its_diagnostic() {
    let outcome = bilbo_cli::remember::note::nothing_to_keep(None);
    assert_eq!(outcome.stdout(&View::HUMAN), "");
    assert_eq!(outcome.exit_code(), 1);
    assert_eq!(
        lines_of(&outcome, &View::PLAIN),
        include_str!("snapshots/remember-empty-note.txt")
    );
    assert_eq!(
        lines_of(&outcome, &View::HUMAN),
        include_str!("snapshots/remember-empty-note.human.ansi")
    );
}

#[test]
fn no_tag_says_nothing_there() {
    let outcome =
        bilbo_cli::tag::tags_outcome_holding(Vec::new(), bilbo_store::segments::Holding::Unknown);
    assert_eq!(outcome.exit_code(), 0);
    assert_eq!(
        lines_of(&outcome, &View::PLAIN),
        include_str!("snapshots/tag-none.txt")
    );
    assert_eq!(
        lines_of(&outcome, &View::HUMAN),
        include_str!("snapshots/tag-none.human.ansi")
    );
}

#[test]
fn derive_off_says_why_in_both_views() {
    let outcome = bilbo_cli::derive::off("derive.enabled is false");
    assert_eq!(outcome.exit_code(), 0);
    assert_eq!(
        lines_of(&outcome, &View::PLAIN),
        include_str!("snapshots/derive-off.txt")
    );
    assert_eq!(
        lines_of(&outcome, &View::HUMAN),
        include_str!("snapshots/derive-off.human.ansi")
    );
}

#[test]
fn a_set_key_says_done() {
    let lines = bilbo_cli::config::set::set_lines(
        "derive.enabled",
        "/home/me/.config/bilbo/config.toml",
        None,
    );
    let both_views = |view: &View| {
        both(
            &lines
                .iter()
                .flat_map(|line| line.lines(view))
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        both_views(&View::PLAIN),
        include_str!("snapshots/config-set.txt")
    );
    assert_eq!(
        both_views(&View::HUMAN),
        include_str!("snapshots/config-set.human.ansi")
    );
}

mod cite_checks {
    use std::rc::Rc;

    use std::path::PathBuf;

    use bilbo_cli::cite::Place;
    use bilbo_entries::cite::draft::{Citation, Mention};
    use bilbo_entries::cite::{Detail, Nearest, Outcome as Checked, Reason};
    use bilbo_entries::read::Error;
    use bilbo_entries::read::refs::{Locator, Ref, Target};
    use bilbo_store::entries::RecordRange;
    use bilbo_store::id::Id;
    use bilbo_store::labels::CaptureLabel;
    use bilbo_store::segments::Holding;

    use super::outside;

    pub const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DG";

    fn at(first: u64, count: u64) -> Locator {
        Locator {
            generation: None,
            records: Some(RecordRange { first, count }),
        }
    }

    fn checked(line: usize, entry: &str, anchor: Option<&str>, detail: Detail) -> Checked {
        Checked {
            citation: Citation {
                entry: entry.to_owned(),
                anchor: anchor.map(str::to_owned),
                quote: "a quote".to_owned(),
                line,
            },
            detail,
        }
    }

    pub fn mention(line: usize) -> Mention {
        Mention {
            entry: ID.to_owned(),
            line,
        }
    }

    pub fn every_verdict() -> bilbo_cli::console::outcome::Outcome {
        let [
            entry,
            elsewhere,
            moved,
            short,
            uuid,
            missing,
            twin,
            twin_a,
            garden,
            twin_b,
            shed,
            summary,
            heading,
            past,
            hint,
            bare,
            file,
        ] = outside::of("cite-output")
        else {
            panic!("the seventeen values of the fixture");
        };
        let split = |text: &str| {
            let (entry, anchor) = text.split_once('#').expect("a ref");
            (entry.to_owned(), anchor.to_owned())
        };
        let (short_entry, elsewhere_anchor) = split(elsewhere);
        let (_, moved_anchor) = split(moved);
        let (_, short_anchor) = split(short);
        let (_, heading_anchor) = split(heading);
        let (_, past_anchor) = split(past);
        let parsed = Ref::parse(&format!("{entry}#{heading_anchor}")).expect_err("no locator");
        let id = |text: &str| Id::parse(text).expect("an id");
        let label = |text: &str| CaptureLabel::new(text.to_owned());
        let rows = [
            checked(3, entry, None, Detail::Found(at(10, 1))),
            checked(
                5,
                &short_entry,
                Some(&elsewhere_anchor),
                Detail::Elsewhere(at(10, 1)),
            ),
            checked(
                7,
                entry,
                Some(&moved_anchor),
                Detail::Nearest(Some(Nearest {
                    locator: at(10, 1),
                    words: (*hint).to_owned(),
                })),
            ),
            checked(
                9,
                entry,
                Some(&short_anchor),
                Detail::Short { words: 5, least: 6 },
            ),
            checked(11, uuid, None, Detail::Malformed),
            checked(
                13,
                missing,
                None,
                Detail::Entry(Rc::new(Error::NoEntry(Target::Entry(id(missing))))),
            ),
            checked(
                15,
                twin,
                None,
                Detail::Entry(Rc::new(Error::Ambiguous {
                    given: (*twin).to_owned(),
                    entries: vec![(id(twin_a), label(garden)), (id(twin_b), label(shed))],
                    listed: 5,
                })),
            ),
            checked(
                17,
                summary,
                None,
                Detail::Entry(Rc::new(Error::UnreadKind {
                    id: id(summary),
                    kind: "summary".to_owned(),
                })),
            ),
            checked(
                19,
                entry,
                Some(&heading_anchor),
                Detail::Locator {
                    reason: Reason::Anchor(parsed),
                    place: Some(at(25, 2)),
                },
            ),
            checked(
                21,
                entry,
                Some(&past_anchor),
                Detail::Locator {
                    reason: Reason::Entry(Rc::new(Error::OutOfRange {
                        id: id(entry),
                        total: 34,
                        asked: RecordRange {
                            first: 35,
                            count: 6,
                        },
                    })),
                    place: Some(at(10, 1)),
                },
            ),
        ];
        let lead = bare.strip_prefix("bilbo:").expect("a bilbo: ref");
        let unquoted = Mention {
            entry: lead.to_owned(),
            line: 23,
        };
        let place = Place::File(PathBuf::from(file));
        bilbo_cli::cite::outcome(&place, &rows, &[unquoted], Holding::Entry)
    }

    pub fn passing() -> bilbo_cli::console::outcome::Outcome {
        let [first, second] = outside::of("cite-ok") else {
            panic!("the two values of the fixture");
        };
        let (entry, anchor) = first.split_once('#').expect("a ref");
        let (short, _) = second.split_once('#').expect("a ref");
        let rows = [
            checked(1, entry, Some(anchor), Detail::Found(at(10, 1))),
            checked(3, short, Some("r3"), Detail::Found(at(3, 1))),
        ];
        bilbo_cli::cite::outcome(&Place::Input, &rows, &[], Holding::Entry)
    }
}

#[test]
fn a_check_with_every_verdict_in_the_plain_view() {
    let outcome = cite_checks::every_verdict();
    assert_eq!(outcome.exit_code(), 1);
    assert_eq!(
        streams(&outcome, &View::PLAIN),
        include_str!("snapshots/cite-output.txt")
    );
}

#[test]
fn a_check_with_every_verdict_on_a_terminal() {
    assert_eq!(
        streams(&cite_checks::every_verdict(), &View::HUMAN),
        include_str!("snapshots/cite-output.human.ansi")
    );
}

#[test]
fn a_check_that_passes_in_both_views() {
    let outcome = cite_checks::passing();
    assert_eq!(outcome.exit_code(), 0);
    assert_eq!(
        streams(&outcome, &View::PLAIN),
        include_str!("snapshots/cite-ok.txt")
    );
    assert_eq!(
        streams(&outcome, &View::HUMAN),
        include_str!("snapshots/cite-ok.human.ansi")
    );
}

#[test]
fn a_draft_with_no_citation_in_both_views() {
    let outcome =
        bilbo_cli::cite::nothing(&bilbo_cli::cite::Place::Input, &[cite_checks::mention(1)]);
    assert_eq!(outcome.exit_code(), 1);
    assert_eq!(
        streams(&outcome, &View::PLAIN),
        include_str!("snapshots/cite-nothing.txt")
    );
    assert_eq!(
        streams(&outcome, &View::HUMAN),
        include_str!("snapshots/cite-nothing.human.ansi")
    );
}

#[test]
fn an_empty_draft_in_both_views() {
    let outcome = bilbo_cli::cite::blank();
    assert_eq!(outcome.exit_code(), 1);
    assert_eq!(
        streams(&outcome, &View::PLAIN),
        include_str!("snapshots/cite-empty.txt")
    );
    assert_eq!(
        streams(&outcome, &View::HUMAN),
        include_str!("snapshots/cite-empty.human.ansi")
    );
}

#[test]
fn a_draft_that_is_not_utf8_in_both_views() {
    use bilbo_cli::cite::{Place, refused};
    let [path] = outside::of("cite-refused") else {
        panic!("the value of the fixture");
    };
    let both = |view: &View| {
        [
            refused(&Place::File(std::path::PathBuf::from(path)), 4),
            refused(&Place::Input, 4),
        ]
        .iter()
        .map(|failure| {
            streams(
                &bilbo_cli::console::outcome::Outcome::stopped(Vec::new(), failure, ""),
                view,
            )
        })
        .collect::<String>()
    };
    assert_eq!(
        both(&View::PLAIN),
        include_str!("snapshots/cite-refused.txt")
    );
    assert_eq!(
        both(&View::HUMAN),
        include_str!("snapshots/cite-refused.human.ansi")
    );
}

#[test]
fn a_bare_cite_in_both_views() {
    assert_eq!(
        stderr_of_a_verb(&["cite"], &View::PLAIN),
        include_str!("snapshots/usage-cite-bare.txt")
    );
    assert_eq!(
        stderr_of_a_verb(&["cite"], &View::HUMAN),
        include_str!("snapshots/usage-cite-bare.human.ansi")
    );
}

#[test]
fn a_store_that_fails_after_a_mention_in_both_views() {
    let [_, root] = outside::of("cite-stopped") else {
        panic!("the two values of the fixture");
    };
    let outcome = bilbo_cli::cite::stopped(
        &bilbo_cli::cite::Place::Input,
        &[cite_checks::mention(1)],
        &Failure::Refused(format!("no store at {root}")),
    );
    assert_eq!(outcome.exit_code(), 1);
    assert_eq!(
        streams(&outcome, &View::PLAIN),
        include_str!("snapshots/cite-stopped.txt")
    );
    assert_eq!(
        streams(&outcome, &View::HUMAN),
        include_str!("snapshots/cite-stopped.human.ansi")
    );
}

const STEM: &str = "3733ee91ca9b9b0559a44dbcbd7b757e-c80e3af5c6d61b19aefd236ee1c2e875";

const SOIL: &str = "97ec7eb9e9d5672ad163d5aa32c30bef-8ca344ca2da48dcb9507c66d8fb848c3";

#[test]
fn a_look_in_both_views() {
    use bilbo_cli::console::message::Message;
    let at = View {
        home: Some("/home/me"),
        ..View::HUMAN
    };
    let path = |stem: &str| format!("/home/me/.local/state/bilbo/.looks/{stem}.capture");
    let soil = view::look_outcome(view::Look {
        path: path(SOIL),
        read_as: "text".to_owned(),
        title: "Soil".to_owned(),
        lines: "2-3 of 3".to_owned(),
    });
    let manifest = view::look_outcome(view::Look {
        path: path(STEM),
        read_as: "html".to_owned(),
        title: "The Manifest".to_owned(),
        lines: "14-19 of 21".to_owned(),
    })
    .with_diagnostics(vec![Message::warning(
        "navigation suspect: lines 3-11, 9 lines of links only",
    )]);
    let plain = View::PLAIN;
    assert_eq!(
        streams(&soil, &plain),
        include_str!("snapshots/remember-look.txt")
    );
    assert_eq!(
        streams(&soil, &at),
        include_str!("snapshots/remember-look.human.ansi")
    );
    assert_eq!(
        streams(&manifest, &plain),
        include_str!("snapshots/remember-look-warnings.txt")
    );
    assert_eq!(
        streams(&manifest, &at),
        include_str!("snapshots/remember-look-warnings.human.ansi")
    );
}

#[test]
fn a_keep_of_lines_an_old_look_and_a_bare_capture_in_both_views() {
    use bilbo_cli::console::closing::Closing;
    use bilbo_cli::remember::looks::Found;
    use bilbo_cli::remember::page::{answered, bare, row_of};
    use bilbo_entries::remember::{MadeAnswer, Word};
    use bilbo_pages::held::Record;
    use bilbo_pages::media::ReadAs;
    use bilbo_pages::origin::Origin;
    use std::path::Path;
    let [url, id] = outside::of("remember-lines-kept") else {
        panic!("a url and an id");
    };
    let origin = Origin::parse(url).expect("a URL");
    let kept = answered(
        MadeAnswer::Kept {
            id: Id::parse(id).expect("an id"),
            word: Word::New,
            before: None,
            records: 16,
            raw_bytes: 494,
            stored_bytes: 639,
            tagged: false,
            taken_back: false,
        },
        &origin,
        &[],
        Closing::default(),
        Vec::new(),
    )
    .expect("an outcome");
    let [old_url] = outside::of("remember-lines-old") else {
        panic!("a url");
    };
    let record = Record {
        label: format!("url:{old_url}"),
        digest: format!("sha256:{}", "a".repeat(64)),
        looked: 1_000_000_000,
        external: false,
        file: String::new(),
        read_as: ReadAs::Html,
        extractor: String::new(),
        title: Some(13),
    };
    let capture = "/home/me/.local/state/bilbo/.looks/3733ee91ca9b9b0559a44dbcbd7b757e-c80e3af5c6d61b19aefd236ee1c2e875.capture";
    let Err(old) = row_of(Found::Old(record), Path::new(capture), "24h", "16 MiB") else {
        panic!("an old look is a row");
    };
    let [path] = outside::of("remember-capture-bare") else {
        panic!("a path");
    };
    let held = bare(path, None, 412);
    let said = |lines: Vec<String>| both(&lines);
    let old_lines =
        |view: &View| said(old.iter().flat_map(|message| message.lines(view)).collect());
    assert_eq!(
        both(&kept.stderr_lines(&View::PLAIN)),
        include_str!("snapshots/remember-lines-kept.txt")
    );
    assert_eq!(
        both(&kept.stderr_lines(&View::HUMAN)),
        include_str!("snapshots/remember-lines-kept.human.ansi")
    );
    assert_eq!(
        old_lines(&View::PLAIN),
        include_str!("snapshots/remember-lines-old.txt")
    );
    assert_eq!(
        old_lines(&View::HUMAN),
        include_str!("snapshots/remember-lines-old.human.ansi")
    );
    assert_eq!(
        said(held.lines(&View::PLAIN)),
        include_str!("snapshots/remember-capture-bare.txt")
    );
    assert_eq!(
        said(held.lines(&View::HUMAN)),
        include_str!("snapshots/remember-capture-bare.human.ansi")
    );
}

#[test]
fn a_url_kept_again_refused_and_failed_in_both_views() {
    use bilbo_cli::console::closing::Closing;
    use bilbo_cli::console::message::Message;
    use bilbo_cli::remember::page::{Why, answered, fetch_failure_with, nothing_kept};
    use bilbo_entries::remember::{Before, MadeAnswer, Word};
    use bilbo_pages::origin::Origin;
    let [url, id, _tag] = outside::of("remember-page-kept") else {
        panic!("a url, an id and a tag");
    };
    let origin = Origin::parse(url).expect("a URL");
    let entry = Id::parse(id).expect("an id");
    let kept = |word: Word, before: Option<Before>, tagged: bool| MadeAnswer::Kept {
        id: entry,
        word,
        before,
        records: 28,
        raw_bytes: 494,
        stored_bytes: 639,
        tagged,
        taken_back: false,
    };
    let moved = || {
        vec![Message::warning(
            "the kept lines hold a level-1 heading, so every heading in them moved one level down",
        )]
    };
    let garden = [Tag::new("garden").expect("a tag")];
    let first = answered(
        kept(Word::New, None, true),
        &origin,
        &garden,
        Closing::default(),
        moved(),
    )
    .expect("an outcome");
    let changed = answered(
        kept(
            Word::NewGeneration,
            Some(Before {
                generation: Generation(1),
                held_records: true,
            }),
            false,
        ),
        &origin,
        &[],
        Closing::default(),
        Vec::new(),
    )
    .expect("an outcome");
    let refused = nothing_kept(
        &Origin::parse(outside::of("remember-page-refused")[0]).expect("a URL"),
        &Why::Words("it is over pages.size (1 KiB)".to_owned()),
    );
    let failed = fetch_failure_with(
        &Origin::parse(outside::of("remember-page-failed")[0]).expect("a URL"),
        "it answered 404",
        None,
    );
    let lines = streams;
    assert_eq!(
        lines(&first, &View::PLAIN),
        include_str!("snapshots/remember-page-kept.txt")
    );
    assert_eq!(
        lines(&first, &View::HUMAN),
        include_str!("snapshots/remember-page-kept.human.ansi")
    );
    assert_eq!(
        lines(&changed, &View::PLAIN),
        include_str!("snapshots/remember-page-again.txt")
    );
    assert_eq!(
        lines(&changed, &View::HUMAN),
        include_str!("snapshots/remember-page-again.human.ansi")
    );
    assert_eq!(
        lines(&refused, &View::PLAIN),
        include_str!("snapshots/remember-page-refused.txt")
    );
    assert_eq!(
        lines(&refused, &View::HUMAN),
        include_str!("snapshots/remember-page-refused.human.ansi")
    );
    assert_eq!(
        both(&failed.stderr_lines(&View::PLAIN)),
        include_str!("snapshots/remember-page-failed.txt")
    );
    assert_eq!(
        both(&failed.stderr_lines(&View::HUMAN)),
        include_str!("snapshots/remember-page-failed.human.ansi")
    );
}
