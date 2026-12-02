use bilbo_setup::report::{Report, Status};

use super::plan::Case;
use super::screen::{KeyState, Place, Scheduler};
use super::texts::{self, name_of};
use crate::console::message::{Message, Piece, line};
use crate::console::theme::{Glyph, Mark, Style, paint};
use crate::console::view::View;

pub fn rows(report: &Report, view: &View) -> String {
    report
        .lines
        .iter()
        .map(|row| {
            format!(
                "{}\t{}\t{}\n",
                row.step,
                row.status.word(),
                line(view, &row.detail)
            )
        })
        .collect()
}

pub fn failed(report: &Report, removal: bool) -> Option<Message> {
    let names: Vec<&str> = report
        .lines
        .iter()
        .filter(|row| row.status == Status::Failed)
        .map(|row| row.step)
        .collect();
    let (noun, them) = match names.len() {
        0 => return None,
        1 => ("step", "it"),
        _ => ("steps", "them"),
    };
    Some(Message::made_of(
        Mark::Error,
        &[
            Piece::Words(&format!(
                "{} {noun} failed: {}; ",
                names.len(),
                names.join(", ")
            )),
            Piece::Command(if removal {
                "bilbo setup --remove"
            } else {
                "bilbo setup"
            }),
            Piece::Words(&format!(" tries {them} again")),
        ],
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyLine {
    Saved(Place),
    Held(KeyState),
    Later,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub notes: String,
    pub notes_made: bool,
    pub notes_followed: bool,
    pub refresh: u64,
    pub derive: u64,
    pub scheduler: Scheduler,
    pub home: std::path::PathBuf,
    pub model: Case,
    pub key: Option<KeyLine>,
    pub found: Vec<&'static str>,
}

const LABEL: usize = 18;
const COLUMN: usize = 23;

fn label_of(step: &str) -> String {
    match step {
        "notes" => texts::LABEL_NOTES.to_owned(),
        "codex-hooks" => texts::LABEL_HOOKS.to_owned(),
        "refresh-timer" => texts::LABEL_REFRESH.to_owned(),
        "derive-timer" => texts::LABEL_DERIVE.to_owned(),
        other => name_of(other).to_owned(),
    }
}

fn generic(status: Status, detail: &str) -> Option<String> {
    match status {
        Status::Updated => Some(texts::UPDATED.to_owned()),
        Status::Kept => Some(texts::ALREADY.to_owned()),
        Status::Failed => Some(texts::failed_detail(detail)),
        Status::Skipped => Some(texts::left_detail(detail)),
        _ => None,
    }
}

fn sentence(report: &Report, person: &Person, step: &str, status: Status, detail: &str) -> String {
    let skipped = |name: &str| {
        report
            .lines
            .iter()
            .find(|row| row.step == name)
            .map(|row| row.status)
    };
    match (step, status) {
        ("notes", Status::Installed) => {
            if person.notes_made {
                texts::created(&person.notes)
            } else {
                texts::using(&person.notes)
            }
        }
        ("notes", Status::Kept) if person.notes_followed => texts::using(&person.notes),
        ("notes", Status::Skipped) => texts::NO_NOTES_FOLDER.to_owned(),
        ("claude" | "codex" | "agy", Status::Installed) => texts::ADDED.to_owned(),
        ("claude" | "codex" | "agy", Status::Skipped) => {
            if person.found.contains(&step_word(step)) {
                texts::LEFT_AS_CHOSEN.to_owned()
            } else {
                texts::NOT_FOUND.to_owned()
            }
        }
        ("codex-hooks", Status::Installed) => texts::HOOKS_DONE.to_owned(),
        ("codex-hooks", Status::Skipped) => match skipped("codex") {
            Some(Status::Failed) => texts::HOOKS_CODEX_FAILED.to_owned(),
            _ => texts::HOOKS_LEFT.to_owned(),
        },
        ("refresh-timer", Status::Installed) => texts::scheduled(&texts::minutes(person.refresh)),
        ("refresh-timer" | "derive-timer", Status::Skipped) => match &person.scheduler {
            Scheduler::NoProgram(program) => texts::not_scheduled_program(program),
            Scheduler::NoSystem => texts::NOT_SCHEDULED_SYSTEM.to_owned(),
            Scheduler::Found => texts::not_scheduled_detail(detail),
        },
        ("derive-timer", Status::Installed | Status::Updated | Status::Kept) => {
            match person.model {
                Case::Off => texts::AI_OFF.to_owned(),
                Case::Later => texts::AI_LATER.to_owned(),
                Case::NoProvider => texts::AI_NO_PROVIDER.to_owned(),
                Case::NothingNamed => texts::AI_NOTHING_NAMED.to_owned(),
                Case::Sends => texts::runs_every(&texts::minutes(person.derive)),
            }
        }
        _ => generic(status, detail).unwrap_or_default(),
    }
}

fn step_word(step: &str) -> &'static str {
    ["claude", "codex", "agy"]
        .into_iter()
        .find(|word| *word == step)
        .unwrap_or("")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Done,
    Dim,
    Error,
}

fn tone_of(status: Status) -> Tone {
    match status {
        Status::Skipped => Tone::Dim,
        Status::Failed => Tone::Error,
        _ => Tone::Done,
    }
}

fn tinted(view: &View, tone: Tone, text: &str) -> String {
    match tone {
        Tone::Done => paint(view, Style::Mark(Mark::Done), text),
        Tone::Dim => paint(view, Style::Note, text),
        Tone::Error => paint(view, Style::Mark(Mark::Error), text),
    }
}

fn glyph(view: &View, tone: Tone) -> &'static str {
    match tone {
        Tone::Done => Mark::Done.glyph(view.unicode),
        Tone::Dim => Glyph::Skipped.text(view.unicode),
        Tone::Error => Mark::Error.glyph(view.unicode),
    }
}

/// The words dim, the command after `run` cyan.
fn advice(view: &View, text: &str) -> String {
    match text.split_once("run ") {
        Some((words, command)) => format!(
            "{} {}",
            paint(view, Style::Note, &format!("{words}run")),
            paint(view, Style::Command, command)
        ),
        None => paint(view, Style::Note, text),
    }
}

fn wrapped(text: &str, columns: usize) -> Vec<String> {
    crate::console::frame::spaced(text, columns.saturating_sub(1 + COLUMN))
}

pub fn sentences(report: &Report, person: &Person, view: &View) -> Vec<String> {
    let mut rows: Vec<(String, Status, String, bool)> = Vec::new();
    for row in &report.lines {
        let text = sentence(report, person, row.step, row.status, &row.detail);
        let label = label_of(row.step);
        if row.step == "derive-timer"
            && let Some(key) = &person.key
        {
            let (status, text) = match key {
                KeyLine::Saved(place) => (
                    Status::Installed,
                    match place {
                        Place::File { .. } => {
                            texts::saved_in_file(&texts::place_words(place, &person.home))
                        }
                        _ => texts::saved_in(&texts::place_words(place, &person.home)),
                    },
                ),
                KeyLine::Held(state) => (
                    Status::Kept,
                    match state {
                        KeyState::Own => texts::KEY_COMMAND_KEPT,
                        KeyState::Came => texts::KEY_KEPT,
                        KeyState::Unasked | KeyState::Sends | KeyState::None => {
                            texts::KEY_SETTINGS_KEPT
                        }
                    }
                    .to_owned(),
                ),
                KeyLine::Later => (Status::Skipped, texts::KEY_LATER.to_owned()),
                KeyLine::Failed(words) => (Status::Failed, texts::failed_detail(words)),
            };
            rows.push((texts::LABEL_KEY.to_owned(), status, text, true));
        }
        rows.push((label, row.status, text, false));
    }
    let mut out = Vec::new();
    let mut counts: Vec<(&str, usize)> = Vec::new();
    let mut failed = 0;
    for (label, status, text, _) in &rows {
        let tone = tone_of(*status);
        let lines = wrapped(&line(view, text), view.columns);
        out.push(format!(
            "{}  {}  {}",
            tinted(view, tone, glyph(view, tone)),
            tinted(view, tone, &format!("{label:<LABEL$}")),
            lines[0]
        ));
        out.extend(
            lines[1..]
                .iter()
                .map(|l| format!("{}{l}", " ".repeat(COLUMN))),
        );
        let word = match status {
            Status::Installed => texts::TALLY_SET_UP,
            Status::Updated => texts::TALLY_UPDATED,
            Status::Kept => texts::TALLY_KEPT,
            Status::Failed => {
                failed += 1;
                texts::TALLY_FAILED_WORD
            }
            _ => texts::TALLY_LEFT,
        };
        match counts.iter_mut().find(|(w, _)| *w == word) {
            Some((_, n)) => *n += 1,
            None => counts.push((word, 1)),
        }
    }
    out.push(String::new());
    if failed == 0 {
        let tally: Vec<String> = counts.iter().map(|(w, n)| format!("{n} {w}")).collect();
        out.push(format!(
            "{}  {}",
            paint(
                view,
                Style::Mark(Mark::Done),
                Mark::Done.glyph(view.unicode)
            ),
            texts::done_line(&tally.join(", "))
        ));
        out.push(format!("   {}", advice(view, texts::CHANGE_LATER)));
    } else {
        out.push(format!(
            "{}  {}",
            paint(
                view,
                Style::Mark(Mark::Error),
                Mark::Error.glyph(view.unicode)
            ),
            paint(
                view,
                Style::Heading,
                &texts::steps_failed(failed, rows.len())
            )
        ));
        let key = matches!(person.key, Some(KeyLine::Failed(_)));
        let text = if key {
            texts::TRY_KEY
        } else if failed == 1 {
            texts::TRY_ONE
        } else {
            texts::TRY_MANY
        };
        out.push(format!("   {}", advice(view, text)));
    }
    out
}

#[cfg(test)]
mod tests {
    use bilbo_setup::report::{Report, Status};

    use super::{failed, rows};
    use crate::console::view::View;

    fn report(lines: &[(&'static str, Status, &str)]) -> Report {
        let mut report = Report::default();
        for (step, status, detail) in lines {
            report.push(step, *status, (*detail).to_owned());
        }
        report
    }

    #[test]
    fn a_row_is_three_fields_on_one_line() {
        let report = report(&[
            (
                "claude",
                Status::Installed,
                "bilbo@bilbo from /a\tb\nc\u{1b}[0m",
            ),
            ("agy", Status::Skipped, "agy is not on PATH"),
        ]);
        let expected = "claude\tinstalled\tbilbo@bilbo from /a\\tb\\nc\\u{1b}[0m\nagy\tskipped\tagy is not on PATH\n";
        for view in [View::PLAIN, View::HUMAN] {
            let text = rows(&report, &view);
            assert_eq!(text, expected);
            for line in text.lines() {
                assert_eq!(line.split('\t').count(), 3, "{line}");
            }
        }
    }

    #[test]
    fn the_error_line_names_the_steps_that_failed() {
        let none = report(&[("claude", Status::Kept, "x"), ("agy", Status::Skipped, "y")]);
        assert!(failed(&none, false).is_none());
        let one = report(&[
            ("claude", Status::Kept, "x"),
            ("codex", Status::Failed, "y"),
        ]);
        assert_eq!(
            failed(&one, false).map(|message| message.text),
            Some("1 step failed: codex; bilbo setup tries it again".to_owned())
        );
        let two = report(&[
            ("codex", Status::Failed, "y"),
            ("agy", Status::Installed, "x"),
            ("refresh-timer", Status::Failed, "z"),
        ]);
        assert_eq!(
            failed(&two, false).map(|message| message.text),
            Some("2 steps failed: codex, refresh-timer; bilbo setup tries them again".to_owned())
        );
    }

    mod person {
        use bilbo_setup::report::{Report, Status};

        use super::super::{KeyLine, Person, sentences};
        use crate::console::theme::ESC;
        use crate::console::view::View;
        use crate::setup::machine::{Flags, Machine};
        use crate::setup::plan::{self, Case};
        use crate::setup::screen::{KeyDone, KeyState, Place, Scheduler, State};

        const WALK: [&str; 14] = [
            "down", " ", "enter", "y", "down", " ", "down", "~/Fi", "tab", "enter", "enter", "y",
            "enter", "enter",
        ];

        fn view(columns: usize) -> View {
            View {
                terminal: true,
                human: true,
                paint: false,
                unicode: true,
                columns,
                home: None,
            }
        }

        fn report(s: &State, missing: bool) -> Report {
            let on = s.on();
            let mut report = Report::default();
            report.push("notes", Status::Installed, "made".to_owned());
            for word in ["claude", "codex"] {
                if on.contains(&word) {
                    report.push(word, Status::Installed, "from".to_owned());
                } else {
                    report.push(word, Status::Skipped, "off".to_owned());
                }
            }
            if on.contains(&"codex") {
                report.push("codex-hooks", Status::Installed, "hooks".to_owned());
            } else {
                report.push("codex-hooks", Status::Skipped, "no codex".to_owned());
            }
            if missing {
                report.push("agy", Status::Skipped, "agy is not on PATH".to_owned());
            } else if on.contains(&"agy") {
                report.push("agy", Status::Installed, "from".to_owned());
            } else {
                report.push("agy", Status::Skipped, "off".to_owned());
            }
            report.push("refresh-timer", Status::Installed, "every".to_owned());
            report.push("derive-timer", Status::Installed, "every".to_owned());
            report
        }

        fn person(s: &State, missing: bool) -> Person {
            let key = match s.key {
                Some(KeyDone::Entered) => Some(KeyLine::Saved(Place::Keychain)),
                Some(KeyDone::Later) => Some(KeyLine::Later),
                _ => None,
            };
            Person {
                notes: "~/.local/share/bilbo/notes".to_owned(),
                notes_made: true,
                notes_followed: false,
                refresh: 10,
                derive: 30,
                scheduler: Scheduler::Found,
                home: "/Users/you".into(),
                model: plan::case(s),
                key,
                found: if missing {
                    vec!["claude", "codex"]
                } else {
                    vec!["claude", "codex", "agy"]
                },
            }
        }

        fn say(m: &Machine, keys: &[&str], columns: usize, missing: bool) -> Vec<String> {
            let s = m.go(keys);
            sentences(&report(&s, missing), &person(&s, missing), &view(columns))
        }

        fn text(items: &str) -> Vec<String> {
            crate::setup::machine::lines(items)
        }

        #[test]
        fn a_persons_view() {
            let m = Machine::new(Flags::default());
            assert_eq!(
                say(&m, &WALK, 100, false),
                text(
                    "
◆  Agents' notes       Created ~/.local/share/bilbo/notes
◆  Claude Code         Added bilbo
○  Codex               Left out, as you chose
○  Codex permissions   Left out with Codex
◆  Antigravity         Added bilbo
◆  Sessions and notes  Scheduled a check every 10 minutes
◆  AI notes            Runs every 30 minutes

◆  Setup done: 5 set up, 2 left out
   To change an answer later, run bilbo setup --ask
"
                )
            );
        }

        #[test]
        fn the_api_key_line_is_a_persons_alone() {
            let m = Machine::new(Flags::default());
            let keyed = say(
                &m,
                &["enter", "n", "y", "down", "enter", "k", "enter", "enter"],
                100,
                false,
            );
            assert_eq!(
                keyed[6..8],
                [
                    "◆  API key             Saved in your macOS keychain",
                    "◆  AI notes            Runs every 30 minutes"
                ]
            );
            assert_eq!(keyed[keyed.len() - 2], "◆  Setup done: 8 set up");
            let later = say(
                &m,
                &["enter", "n", "y", "down", "enter", "enter", "enter"],
                100,
                false,
            );
            assert_eq!(later[6], "○  API key             Not added yet");
            assert_eq!(
                later[7],
                "◆  AI notes            Set up. Nothing is sent until you add your API key."
            );
            let login = say(&m, &["enter", "n", "y", "enter", "enter"], 100, false);
            assert_eq!(
                login[0],
                "◆  Agents' notes       Created ~/.local/share/bilbo/notes"
            );
            assert!(login.iter().all(|l| !l.contains("API key")));
        }

        #[test]
        fn a_long_sentence_goes_under_its_own_column() {
            let m = Machine::new(Flags::default());
            let out = say(&m, &["enter", "n", "n", "enter"], 60, false);
            let at = out
                .iter()
                .position(|l| l.starts_with("◆  AI notes"))
                .expect("the row");
            assert_eq!(
                out[at..at + 2],
                [
                    "◆  AI notes            Set up and switched off: nothing is".to_owned(),
                    format!("{}sent", " ".repeat(23))
                ]
            );
            assert!(out.iter().all(|l| l.chars().count() < 60));
            assert!(out.iter().all(|l| !l.contains(char::from(ESC))));
        }

        #[test]
        fn the_sentences_by_the_answers() {
            let m = Machine::new(Flags::default());
            let ai = |keys: &[&str]| {
                say(&m, keys, 200, false)
                    .into_iter()
                    .find(|l| l.contains("AI notes"))
                    .unwrap_or_default()
            };
            assert!(ai(&["enter", "n", "y", "enter", "enter"]).ends_with("Runs every 30 minutes"));
            assert!(
                ai(&["enter", "n", "y", "down", "enter", "enter", "enter"])
                    .ends_with("Set up. Nothing is sent until you add your API key.")
            );
            assert!(
                ai(&["enter", "n", "y", "down", "enter", "k", "enter", "enter"])
                    .ends_with("Runs every 30 minutes")
            );
            assert!(
                ai(&["enter", "n", "n", "enter"])
                    .ends_with("Set up and switched off: nothing is sent")
            );
            let hooks = say(&m, &["enter", "n", "n", "enter"], 200, false)
                .into_iter()
                .find(|l| l.contains("Codex permissions"))
                .unwrap_or_default();
            assert!(hooks.ends_with("Can now run the plugin's two commands automatically"));
            let missing = Machine::new(Flags {
                missing: true,
                no_folders: false,
            });
            let agy = say(&missing, &["enter", "n", "n", "enter"], 200, true)
                .into_iter()
                .find(|l| l.contains("Antigravity"))
                .unwrap_or_default();
            assert!(agy.ends_with("Not found on this machine"));
            let off = say(&m, &[" ", "enter", "n", "n", "enter"], 200, false)
                .into_iter()
                .find(|l| l.contains("Claude Code"))
                .unwrap_or_default();
            assert!(off.ends_with("Left out, as you chose"));
            let _ = Case::Off;
        }

        fn rows(items: &[(&'static str, Status, &str)]) -> Report {
            let mut report = Report::default();
            for (step, status, detail) in items {
                report.push(step, *status, (*detail).to_owned());
            }
            report
        }

        fn base(model: Case, key: Option<KeyLine>) -> Person {
            Person {
                notes: "~/notes".to_owned(),
                notes_made: true,
                notes_followed: false,
                refresh: 10,
                derive: 30,
                scheduler: Scheduler::Found,
                home: "/Users/you".into(),
                model,
                key,
                found: vec!["claude", "codex", "agy"],
            }
        }

        fn all(status: Status, detail: &str) -> Report {
            rows(&[
                ("notes", status, detail),
                ("claude", status, detail),
                ("codex", status, detail),
                ("codex-hooks", status, detail),
                ("agy", status, detail),
                ("refresh-timer", status, detail),
                ("derive-timer", status, detail),
            ])
        }

        fn sentence_of(report: &Report, person: &Person, label: &str) -> String {
            sentences(report, person, &view(200))
                .into_iter()
                .find(|l| l.contains(&format!("  {label}")))
                .map(|l| l[l.find(label).unwrap_or(0) + 18 + 2..].to_owned())
                .unwrap_or_default()
        }

        #[test]
        fn the_persons_lines_by_status() {
            let person = base(Case::Sends, None);
            let says =
                |status: Status, label: &str| sentence_of(&all(status, "why"), &person, label);
            for label in ["Claude Code", "Codex", "Antigravity"] {
                assert_eq!(says(Status::Installed, label), "Added bilbo");
                assert_eq!(says(Status::Updated, label), "Updated");
                assert_eq!(says(Status::Kept, label), "Already set up");
                assert_eq!(says(Status::Failed, label), "Failed: why");
                assert_eq!(says(Status::Skipped, label), "Left out, as you chose");
            }
            let missing = Person {
                found: vec!["claude", "codex"],
                ..base(Case::Sends, None)
            };
            assert_eq!(
                sentence_of(&all(Status::Skipped, "x"), &missing, "Antigravity"),
                "Not found on this machine"
            );
            assert_eq!(
                says(Status::Installed, "Codex permissions"),
                "Can now run the plugin's two commands automatically"
            );
            assert_eq!(
                says(Status::Skipped, "Codex permissions"),
                "Left out with Codex"
            );
            let hooks = rows(&[
                ("codex", Status::Failed, "boom"),
                ("codex-hooks", Status::Skipped, "x"),
            ]);
            assert_eq!(
                sentence_of(&hooks, &person, "Codex permissions"),
                "Left out because bilbo couldn't set up Codex"
            );
            assert_eq!(
                says(Status::Installed, "Sessions and notes"),
                "Scheduled a check every 10 minutes"
            );
            assert_eq!(says(Status::Kept, "Sessions and notes"), "Already set up");
            assert_eq!(says(Status::Failed, "Sessions and notes"), "Failed: why");
            assert_eq!(says(Status::Installed, "Agents' notes"), "Created ~/notes");
            for status in [Status::Kept, Status::Updated] {
                assert_eq!(
                    says(status, "Agents' notes"),
                    if status == Status::Kept {
                        "Already set up"
                    } else {
                        "Updated"
                    }
                );
            }
            let there = Person {
                notes_made: false,
                notes_followed: false,
                ..base(Case::Sends, None)
            };
            assert_eq!(
                sentence_of(&all(Status::Installed, "why"), &there, "Agents' notes"),
                "Using ~/notes"
            );
            let added = Person {
                notes_made: false,
                notes_followed: true,
                ..base(Case::Sends, None)
            };
            assert_eq!(
                sentence_of(&all(Status::Kept, "why"), &added, "Agents' notes"),
                "Using ~/notes"
            );
            assert_eq!(
                sentence_of(&all(Status::Kept, "why"), &there, "Agents' notes"),
                crate::setup::texts::ALREADY
            );
            assert_eq!(
                says(Status::Skipped, "Agents' notes"),
                "Left out: no folder is set for your agents' notes"
            );
            let program = Person {
                scheduler: Scheduler::NoProgram("launchctl".to_owned()),
                ..base(Case::Sends, None)
            };
            assert_eq!(
                sentence_of(&all(Status::Skipped, "why"), &program, "Sessions and notes"),
                "Not scheduled. bilbo couldn't find launchctl."
            );
            let system = Person {
                scheduler: Scheduler::NoSystem,
                ..base(Case::Sends, None)
            };
            assert_eq!(
                sentence_of(&all(Status::Skipped, "why"), &system, "AI notes"),
                "Not scheduled. bilbo can't schedule checks on this system."
            );
            assert_eq!(says(Status::Skipped, "AI notes"), "Not scheduled: why");
            for (case, text) in [
                (Case::Off, "Set up and switched off: nothing is sent"),
                (
                    Case::Later,
                    "Set up. Nothing is sent until you add your API key.",
                ),
                (
                    Case::NoProvider,
                    "Set up. Nothing is sent until you choose a provider.",
                ),
                (
                    Case::NothingNamed,
                    "Set up. Nothing is sent until you choose what bilbo may send.",
                ),
                (Case::Sends, "Runs every 30 minutes"),
            ] {
                for status in [Status::Installed, Status::Updated, Status::Kept] {
                    assert_eq!(
                        sentence_of(&all(status, "x"), &base(case, None), "AI notes"),
                        text
                    );
                }
            }
            for (key, text) in [
                (
                    KeyLine::Saved(Place::Keyring),
                    "Saved in your login keyring",
                ),
                (
                    KeyLine::Saved(Place::Keychain),
                    "Saved in your macOS keychain",
                ),
                (
                    KeyLine::Saved(Place::File {
                        path: "/Users/you/.local/state/bilbo/keys/anthropic".into(),
                        lacks: "keychain",
                    }),
                    "Saved in ~/.local/state/bilbo/keys/anthropic, readable only by you",
                ),
                (KeyLine::Held(KeyState::Came), "Kept the current key"),
                (KeyLine::Held(KeyState::Own), "Kept the current key command"),
                (KeyLine::Held(KeyState::Unasked), "Kept your key settings"),
                (KeyLine::Held(KeyState::Sends), "Kept your key settings"),
                (KeyLine::Later, "Not added yet"),
                (
                    KeyLine::Failed("secret-tool store failed: it exited with 1".to_owned()),
                    "Failed: secret-tool store failed: it exited with 1",
                ),
            ] {
                assert_eq!(
                    sentence_of(
                        &all(Status::Installed, "x"),
                        &base(Case::Sends, Some(key)),
                        "API key"
                    ),
                    text
                );
            }
        }

        #[test]
        fn the_tally_counts_what_a_person_sees() {
            let report = rows(&[
                ("notes", Status::Installed, ""),
                ("claude", Status::Updated, ""),
                ("codex", Status::Kept, ""),
                ("codex-hooks", Status::Skipped, ""),
                ("agy", Status::Installed, ""),
                ("refresh-timer", Status::Kept, ""),
                ("derive-timer", Status::Installed, ""),
            ]);
            let out = sentences(
                &report,
                &base(Case::Sends, Some(KeyLine::Held(KeyState::Came))),
                &view(100),
            );
            assert_eq!(out.len(), 8 + 3);
            assert_eq!(
                out[9],
                "◆  Setup done: 3 set up, 1 updated, 3 already set up, 1 left out"
            );
            let none = sentences(
                &all(Status::Installed, ""),
                &base(Case::Sends, Some(KeyLine::Saved(Place::Keychain))),
                &view(100),
            );
            assert_eq!(none[none.len() - 2], "◆  Setup done: 8 set up");
            let one = rows(&[
                ("notes", Status::Installed, ""),
                ("claude", Status::Installed, ""),
                ("codex", Status::Installed, ""),
                ("codex-hooks", Status::Installed, ""),
                ("agy", Status::Installed, ""),
                ("refresh-timer", Status::Failed, "x"),
                ("derive-timer", Status::Installed, ""),
            ]);
            let out = sentences(
                &one,
                &base(Case::Sends, Some(KeyLine::Saved(Place::Keychain))),
                &view(100),
            );
            assert_eq!(out[out.len() - 2], "■  1 of 8 steps failed");
        }

        #[test]
        fn the_command_in_each_advice_line_is_cyan_and_the_words_before_it_dim() {
            let painted = View {
                paint: true,
                ..view(100)
            };
            let items = |failed: &[&'static str]| {
                let mut items = vec![
                    ("notes", Status::Installed, ""),
                    ("claude", Status::Installed, ""),
                    ("codex", Status::Installed, ""),
                    ("codex-hooks", Status::Installed, ""),
                    ("agy", Status::Installed, ""),
                    ("refresh-timer", Status::Installed, ""),
                    ("derive-timer", Status::Installed, ""),
                ];
                for item in &mut items {
                    if failed.contains(&item.0) {
                        item.1 = Status::Failed;
                    }
                }
                items
            };
            let last = |key: Option<KeyLine>, failed: &[&'static str]| {
                let out = sentences(&rows(&items(failed)), &base(Case::Sends, key), &painted);
                out[out.len() - 1].clone()
            };
            let advice = |words: &str, command: &str| {
                format!("   \x1b[2m{words}\x1b[22m \x1b[36m{command}\x1b[39m")
            };
            assert_eq!(
                last(None, &[]),
                advice("To change an answer later, run", "bilbo setup --ask")
            );
            assert_eq!(
                last(None, &["codex"]),
                advice("To try it again, run", "bilbo setup")
            );
            assert_eq!(
                last(None, &["codex", "agy"]),
                advice("To try them again, run", "bilbo setup")
            );
            assert_eq!(
                last(Some(KeyLine::Failed("x".to_owned())), &[]),
                advice("To enter your API key again, run", "bilbo setup --ask")
            );
        }

        #[test]
        fn a_failure_changes_the_tally_and_the_line_under_it() {
            let failing = |key: Option<KeyLine>, failed: &[&'static str]| {
                let mut items = vec![
                    ("notes", Status::Installed, ""),
                    ("claude", Status::Installed, ""),
                    ("codex", Status::Installed, ""),
                    ("codex-hooks", Status::Installed, ""),
                    ("agy", Status::Installed, ""),
                    ("refresh-timer", Status::Installed, ""),
                    ("derive-timer", Status::Installed, ""),
                ];
                for item in &mut items {
                    if failed.contains(&item.0) {
                        item.1 = Status::Failed;
                    }
                }
                let out = sentences(&rows(&items), &base(Case::Sends, key), &view(100));
                (out[out.len() - 2].clone(), out[out.len() - 1].clone())
            };
            assert_eq!(
                failing(None, &["codex"]),
                (
                    "■  1 of 7 steps failed".to_owned(),
                    "   To try it again, run bilbo setup".to_owned()
                )
            );
            assert_eq!(
                failing(None, &["codex", "agy"]),
                (
                    "■  2 of 7 steps failed".to_owned(),
                    "   To try them again, run bilbo setup".to_owned()
                )
            );
            let key = Some(KeyLine::Failed("x".to_owned()));
            assert_eq!(
                failing(key.clone(), &[]),
                (
                    "■  1 of 8 steps failed".to_owned(),
                    "   To enter your API key again, run bilbo setup --ask".to_owned()
                )
            );
            assert_eq!(
                failing(key, &["agy"]),
                (
                    "■  2 of 8 steps failed".to_owned(),
                    "   To enter your API key again, run bilbo setup --ask".to_owned()
                )
            );
        }
    }
}
