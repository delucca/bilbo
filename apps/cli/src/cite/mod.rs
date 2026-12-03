pub mod view;

use std::io::Read;
use std::path::{Path, PathBuf};

use clap::Command;

use bilbo_entries::cite::draft::{self, Mention};
use bilbo_entries::cite::{self, Options, Outcome as Checked};
use bilbo_entries::reader::Reader;
use bilbo_store::segments::{Holding, Store};

use crate::console::args::usage;
use crate::console::env::Env;
use crate::console::message::{Message, notice_message, sanitize};
use crate::console::outcome::{Exit, Failure, Outcome};
use crate::console::settings::Settings;

const SUMMARY: &str = "Check each citation of a draft against what bilbo keeps";
const ABOUT: &str = "bilbo cite: check each citation of a draft against what bilbo keeps.";
const USAGE: &str = "bilbo cite <file>
  bilbo cite -
A citation is bilbo:<ref> \"<quote>\", and <ref> must be an entry id or its last
10 characters, with or without a locator. A lone - reads standard input.";

#[derive(Debug, clap::Args)]
#[command(about = SUMMARY, before_help = ABOUT, override_usage = USAGE, after_help = PAGE)]
pub struct Args {
    #[arg(value_name = "file")]
    pub file: Option<PathBuf>,
}

const PAGE: &str = "\
Output:
  <line> <verdict> <ref> <detail>                 one row a citation, by tabs
  checked <n>, ok <n>, elsewhere <n>, failed <n>  the last line
ok and elsewhere pass. These fail: not found, too short, not an id, no entry,
several entries, unread kind, not a locator and outside the entry.

Exit:
  0  every citation is ok or elsewhere
  1  a citation fails, nothing to check, a draft that cannot be read or is not
     UTF-8, no store
  2  usage or config error

Examples:
  bilbo cite draft.md
  cat draft.md | bilbo cite -

Docs: https://github.com/delucca/bilbo/wiki/Commands#cite";

#[derive(Debug)]
pub enum Place {
    Input,
    File(PathBuf),
}

impl Place {
    fn of(file: &Path) -> Place {
        if file.as_os_str() == "-" {
            Place::Input
        } else {
            Place::File(file.to_owned())
        }
    }

    fn path(&self) -> Option<&Path> {
        match self {
            Place::Input => None,
            Place::File(path) => Some(path),
        }
    }
}

pub fn refused(place: &Place, valid_up_to: usize) -> Failure {
    Failure::Refused(match place {
        Place::Input => "refused the draft: it is not UTF-8".to_owned(),
        Place::File(path) => sanitize(&format!(
            "refused {}: not UTF-8 (byte {valid_up_to})",
            path.display()
        )),
    })
}

fn draft_of(place: &Place, env: &mut Env) -> Result<String, Failure> {
    let bytes = match place {
        Place::File(path) => std::fs::read(path).map_err(|error| {
            Failure::Refused(sanitize(&format!(
                "cannot read {}: {}",
                path.display(),
                bilbo_settings::fault::words(&error)
            )))
        })?,
        Place::Input => {
            let mut bytes = Vec::new();
            env.stdin.read_to_end(&mut bytes).map_err(|error| {
                Failure::Refused(format!(
                    "cannot read standard input: {}",
                    bilbo_settings::fault::words(&error)
                ))
            })?;
            bytes
        }
    };
    String::from_utf8(bytes).map_err(|error| refused(place, error.utf8_error().valid_up_to()))
}

pub fn run(
    root: &Command,
    args: &Args,
    env: &mut Env,
    settings: &Settings,
    readers: &[Box<dyn Reader>],
) -> Result<Outcome, Failure> {
    let Some(file) = args.file.as_deref() else {
        return Err(usage(root, "missing <file> or -".to_owned(), Some("cite")));
    };
    let place = Place::of(file);
    let text = draft_of(&place, env)?;
    if text.trim().is_empty() {
        return Ok(blank());
    }
    let found = draft::citations(&text);
    if found.citations.is_empty() {
        return Ok(nothing(&place, &found.mentions));
    }
    let options = Options {
        least_words: settings.cite_least_words.value,
        hint_width: settings.cite_hint_width.value,
    };
    let held = held(settings, &found.citations, readers, &mut *env.notice);
    let (fetched, holding) = match held {
        Ok(held) => held,
        Err(error) => return Ok(stopped(&place, &found.mentions, &Failure::from(&error))),
    };
    let checked = cite::judge(&fetched, &options);
    Ok(outcome(&place, &checked, &found.mentions, holding))
}

fn held<'a>(
    settings: &Settings,
    citations: &[bilbo_entries::cite::draft::Citation],
    readers: &'a [Box<dyn Reader>],
    notice: &mut dyn FnMut(&Message),
) -> Result<(cite::Fetched<'a>, Holding), bilbo_store::entries::StoreError> {
    let mut store =
        Store::open_read_only(&settings.layout(), settings.store.options(), &mut |said| {
            notice(&notice_message(&said));
        })?;
    let fetched = cite::fetch(
        citations,
        &store,
        readers,
        settings.read_matches_listed.value,
    )?;
    let holding = if fetched.lacks_an_entry() {
        store.holding()
    } else {
        Holding::Unknown
    };
    Ok((fetched, holding))
}

fn mentioned(place: &Place, mentions: &[Mention]) -> Vec<Message> {
    mentions
        .iter()
        .map(|mention| view::mention(place.path(), mention))
        .collect()
}

pub fn outcome(
    place: &Place,
    checked: &[Checked],
    mentions: &[Mention],
    holding: Holding,
) -> Outcome {
    let rows = view::rows(checked, holding);
    let counts = view::counts(checked);
    let trouble = checked
        .iter()
        .any(|found| view::asks_for_attention(found.verdict()));
    let failing = checked.iter().any(|found| !found.verdict().passes());
    let plain = view::tabbed(&rows, &counts, &crate::console::view::View::PLAIN);
    Outcome::new(plain)
        .with_human(move |view| view::shown(&rows, &counts, trouble, view))
        .on_every_terminal()
        .with_diagnostics(mentioned(place, mentions))
        .with_exit(if failing {
            Exit::Refused
        } else {
            Exit::Success
        })
}

pub fn nothing(place: &Place, mentions: &[Mention]) -> Outcome {
    let mut diagnostics = mentioned(place, mentions);
    diagnostics.push(view::empty());
    Outcome::new("")
        .with_diagnostics(diagnostics)
        .with_exit(Exit::Refused)
}

pub fn blank() -> Outcome {
    Outcome::new("")
        .with_diagnostics(vec![view::blank()])
        .with_exit(Exit::Refused)
}

pub fn stopped(place: &Place, mentions: &[Mention], failure: &Failure) -> Outcome {
    Outcome::stopped(mentioned(place, mentions), failure, "")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::rc::Rc;

    use bilbo_entries::cite::draft::{Citation, Mention};
    use bilbo_entries::cite::{Detail, Nearest, Outcome as Checked, Verdict};
    use bilbo_entries::read::Error;
    use bilbo_entries::read::refs::{Locator, Target};
    use bilbo_store::entries::RecordRange;
    use bilbo_store::id::Id;
    use bilbo_store::segments::Holding;

    use super::{Place, blank, nothing, outcome, refused, stopped};
    use crate::console::outcome::Failure;
    use crate::console::streams::{Emit, plan_outcome};
    use crate::console::view::View;

    const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DG";

    fn at(first: u64, count: u64) -> Locator {
        Locator {
            generation: None,
            records: Some(RecordRange { first, count }),
        }
    }

    fn found(line: usize, anchor: Option<&str>, detail: Detail) -> Checked {
        Checked {
            citation: Citation {
                entry: ID.to_owned(),
                anchor: anchor.map(str::to_owned),
                quote: "garden beds were turned and mulched".to_owned(),
                line,
            },
            detail,
        }
    }

    fn ok(line: usize) -> Checked {
        found(line, None, Detail::Found(at(1, 1)))
    }

    fn elsewhere(line: usize) -> Checked {
        found(line, None, Detail::Elsewhere(at(2, 1)))
    }

    fn short(line: usize) -> Checked {
        found(line, None, Detail::Short { words: 2, least: 6 })
    }

    fn mention(line: usize) -> Mention {
        Mention {
            entry: ID.to_owned(),
            line,
        }
    }

    fn agent() -> View {
        View {
            human: false,
            paint: false,
            ..View::HUMAN
        }
    }

    fn missing_entry(holding: Holding, target: Target) -> String {
        let said = found(1, None, Detail::Entry(Rc::new(Error::NoEntry(target))));
        let text = outcome(&Place::Input, &[said], &[], holding).stdout(&View::PLAIN);
        text.lines().next().expect("a row").to_owned()
    }

    #[test]
    fn a_file_whose_name_is_no_utf8_is_an_argument() {
        use std::ffi::{OsStr, OsString};
        use std::os::unix::ffi::OsStringExt;

        use clap::Parser;

        let name = OsString::from_vec(vec![b'd', 0xff, b'.', b'm', b'd']);
        let argv = [
            OsString::from("bilbo"),
            OsString::from("cite"),
            name.clone(),
        ];
        let parsed = crate::Cli::try_parse_from(argv).expect("an argument of any bytes");
        let Some(crate::Verb::Cite(args)) = parsed.verb else {
            panic!("the verb is cite");
        };
        assert_eq!(args.file.as_ref().map(OsStr::new), Some(name.as_os_str()));
    }

    #[test]
    fn a_control_character_is_written_as_its_escape() {
        let hint = found(
            3,
            Some("a\tb"),
            Detail::Nearest(Some(Nearest {
                locator: at(10, 1),
                words: "x\u{1b}[0m y".to_owned(),
            })),
        );
        let text = outcome(&Place::Input, &[hint], &[], Holding::Entry).stdout(&View::PLAIN);
        let row = text.lines().next().expect("a row");
        assert_eq!(row.split('\t').count(), 4, "{row}");
        assert_eq!(
            row,
            format!("3\tnot found\t{ID}#a\\tb\tnearest: #r10 x\\u{{1b}}[0m y")
        );
        assert_eq!(text.lines().count(), 2);
    }

    #[test]
    fn an_agents_terminal_gets_the_tab_rows_escaped() {
        let hint = found(
            1,
            None,
            Detail::Nearest(Some(Nearest {
                locator: at(10, 1),
                words: "left \u{202e} right".to_owned(),
            })),
        );
        let said = outcome(&Place::Input, &[hint], &[], Holding::Entry);
        let piped = said.stdout(&View::PLAIN);
        let terminal = said.stdout(&agent());
        assert!(piped.contains('\u{202e}'));
        assert!(!terminal.contains('\u{202e}'));
        assert!(terminal.contains("\\u{202e}"));
        assert!(terminal.contains('\t'));
        assert!(!terminal.contains('\u{1b}'));
        assert_eq!(
            terminal.lines().last(),
            Some("checked 1, ok 0, elsewhere 0, failed 1")
        );
    }

    #[test]
    fn the_counts_add_up_and_a_person_gets_a_summary() {
        let mixed = [ok(1), elsewhere(2), short(3)];
        let said = outcome(&Place::Input, &mixed, &[], Holding::Entry);
        assert_eq!(
            said.stdout(&View::PLAIN).lines().last(),
            Some("checked 3, ok 1, elsewhere 1, failed 1")
        );
        let human = said.stdout(&View::HUMAN);
        assert!(human.ends_with(
            "\x1b[33m▲\x1b[39m  checked 3 citations\n   \x1b[2m1 ok, 1 elsewhere, 1 failed\x1b[22m\n"
        ));
        let passing = outcome(&Place::Input, &[ok(1), elsewhere(2)], &[], Holding::Entry);
        assert_eq!(passing.exit_code(), 0);
        assert!(passing.stdout(&View::HUMAN).ends_with(
            "\x1b[33m▲\x1b[39m  checked 2 citations\n   \x1b[2m1 ok, 1 elsewhere\x1b[22m\n"
        ));
        let clean = outcome(&Place::Input, &[ok(1), ok(2)], &[], Holding::Entry);
        assert!(
            clean
                .stdout(&View::HUMAN)
                .ends_with("\x1b[2m◇\x1b[22m  checked 2 citations\n   \x1b[2m2 ok\x1b[22m\n")
        );
        let one = outcome(&Place::Input, &[ok(1)], &[], Holding::Entry);
        assert!(one.stdout(&View::HUMAN).contains("checked 1 citation\n"));
    }

    #[test]
    fn a_missing_entry_ends_nothing_is_kept_yet_only_when_the_store_holds_none() {
        let short_id = bilbo_store::id::Short::parse("2T6W9YB0DE").expect("a short id");
        for target in [
            Target::Entry(Id::parse(ID).expect("an id")),
            Target::Short(short_id),
        ] {
            let bare = missing_entry(Holding::Entry, target.clone());
            assert!(!bare.contains("nothing is kept yet"), "{bare}");
            let unknown = missing_entry(Holding::Unknown, target.clone());
            assert_eq!(unknown, bare);
            let none = missing_entry(Holding::Nothing, target);
            assert_eq!(none, format!("{bare}: nothing is kept yet"));
        }
        let unread = found(
            1,
            None,
            Detail::Entry(Rc::new(Error::UnreadKind {
                id: Id::parse(ID).expect("an id"),
                kind: "pdf".to_owned(),
            })),
        );
        let text =
            outcome(&Place::Input, &[unread, short(2)], &[], Holding::Nothing).stdout(&View::PLAIN);
        assert!(!text.contains("nothing is kept yet"), "{text}");
        let none = found(
            1,
            None,
            Detail::Entry(Rc::new(Error::NoEntry(Target::Entry(
                Id::parse(ID).expect("an id"),
            )))),
        );
        let lower = ID.to_lowercase();
        let mut no_id = found(2, None, Detail::Malformed);
        no_id.citation.entry.clone_from(&lower);
        let text =
            outcome(&Place::Input, &[none, no_id], &[], Holding::Nothing).stdout(&View::PLAIN);
        let rows: Vec<&str> = text.lines().collect();
        assert_eq!(
            rows[..2],
            [
                format!("1\tno entry\t{ID}\tno entry {ID}: nothing is kept yet"),
                format!(
                    "2\tnot an id\t{lower}\t'{lower}' is not an entry id or its last 10 characters"
                ),
            ]
        );
    }

    #[test]
    fn the_exit_code_follows_the_verdicts() {
        assert_eq!(
            outcome(&Place::Input, &[ok(1)], &[], Holding::Entry).exit_code(),
            0
        );
        assert_eq!(
            outcome(&Place::Input, &[elsewhere(1)], &[], Holding::Entry).exit_code(),
            0
        );
        let failing = [
            short(1),
            found(1, None, Detail::Malformed),
            found(1, None, Detail::Nearest(None)),
            found(
                1,
                Some("g9"),
                Detail::Locator {
                    reason: bilbo_entries::cite::Reason::Anchor(
                        bilbo_entries::read::refs::Ref::parse(&format!("{ID}#x"))
                            .expect_err("no locator"),
                    ),
                    place: None,
                },
            ),
        ];
        for one in failing {
            assert_eq!(
                outcome(&Place::Input, &[ok(1), one], &[], Holding::Entry).exit_code(),
                1
            );
        }
        assert_eq!(nothing(&Place::Input, &[]).exit_code(), 1);
        assert_eq!(nothing(&Place::Input, &[]).stdout(&View::PLAIN), "");
        assert_eq!(blank().exit_code(), 1);
        assert_eq!(blank().stdout(&View::PLAIN), "");
    }

    #[test]
    fn a_mention_is_said_and_moves_no_mark() {
        let said = outcome(
            &Place::Input,
            &[ok(2), ok(4)],
            &[mention(1), mention(3)],
            Holding::Entry,
        );
        assert_eq!(said.exit_code(), 0);
        assert_eq!(
            said.stderr_lines(&View::PLAIN),
            [
                format!("bilbo: line 1: no quote after bilbo:{ID}; it was not checked"),
                format!("bilbo: line 3: no quote after bilbo:{ID}; it was not checked"),
            ]
        );
        let human = said.stdout(&View::HUMAN);
        assert!(human.contains("\x1b[2m◇\x1b[22m  checked 2 citations"));
        assert!(!human.contains('▲'));
        let lines = said.stderr_lines(&View::HUMAN);
        assert!(lines[0].starts_with("\x1b[34m●\x1b[39m  line 1:"));
        let file = Place::File(PathBuf::from("drafts/answer.md"));
        let from_a_file = outcome(&file, &[ok(2)], &[mention(1)], Holding::Entry);
        assert_eq!(
            from_a_file.stderr_lines(&View::PLAIN),
            [format!(
                "bilbo: drafts/answer.md:1: no quote after bilbo:{ID}; it was not checked"
            )]
        );
    }

    #[test]
    fn the_page_names_every_verdict_the_view_writes() {
        let after = |verdict: Verdict| match verdict {
            Verdict::Ok => Some(Verdict::Elsewhere),
            Verdict::Elsewhere => Some(Verdict::NotFound),
            Verdict::NotFound => Some(Verdict::TooShort),
            Verdict::TooShort => Some(Verdict::NotAnId),
            Verdict::NotAnId => Some(Verdict::NoEntry),
            Verdict::NoEntry => Some(Verdict::SeveralEntries),
            Verdict::SeveralEntries => Some(Verdict::UnreadKind),
            Verdict::UnreadKind => Some(Verdict::NotALocator),
            Verdict::NotALocator => Some(Verdict::OutsideTheEntry),
            Verdict::OutsideTheEntry => None,
        };
        let mut visited = 0;
        let mut at = Some(Verdict::Ok);
        while let Some(verdict) = at {
            let name = super::view::name(verdict);
            assert!(super::PAGE.contains(name), "{name}");
            visited += 1;
            at = after(verdict);
        }
        assert_eq!(visited, 10);
    }

    #[test]
    fn nothing_to_check_says_which_and_takes_the_warning_mark() {
        let empty = blank();
        assert_eq!(
            empty.stderr_lines(&View::PLAIN),
            ["bilbo: nothing to check: the draft is empty"]
        );
        assert_eq!(
            empty.stderr_lines(&View::HUMAN),
            ["\x1b[33m▲\x1b[39m  nothing to check: the draft is empty"]
        );
        let none = nothing(&Place::Input, &[mention(1)]);
        assert_eq!(
            none.stderr_lines(&View::PLAIN),
            [
                format!("bilbo: line 1: no quote after bilbo:{ID}; it was not checked"),
                "bilbo: nothing to check: the draft holds no citation".to_owned()
            ]
        );
        let human = none.stderr_lines(&View::HUMAN);
        assert_eq!(
            human[1],
            "\x1b[33m▲\x1b[39m  nothing to check: the draft holds no citation"
        );
        assert_eq!((empty.exit_code(), none.exit_code()), (1, 1));
    }

    #[test]
    fn a_draft_that_is_not_utf8_is_refused_by_its_place() {
        let file = Place::File(PathBuf::from("/home/me/drafts/answer.md"));
        let by_file = refused(&file, 4);
        assert_eq!(
            by_file,
            Failure::Refused("refused /home/me/drafts/answer.md: not UTF-8 (byte 4)".to_owned())
        );
        let by_input = refused(&Place::Input, 4);
        assert_eq!(
            by_input,
            Failure::Refused("refused the draft: it is not UTF-8".to_owned())
        );
        for failure in [&by_file, &by_input] {
            assert_eq!(failure.exit_code(), 1);
            assert!(
                failure.stderr_lines(&View::HUMAN)[0].starts_with("\x1b[31m■\x1b[39m  refused")
            );
        }
        let odd = refused(&Place::File(PathBuf::from("d\u{1b}[0m.md")), 0);
        assert_eq!(
            odd,
            Failure::Refused("refused d\\u{1b}[0m.md: not UTF-8 (byte 0)".to_owned())
        );
    }

    fn writes(said: &crate::console::outcome::Outcome, view: &View) -> Vec<Emit> {
        plan_outcome(said, view, view).writes
    }

    #[test]
    fn the_writes_come_in_the_order_of_the_streams() {
        let said = outcome(&Place::Input, &[ok(2)], &[mention(1)], Holding::Entry);
        let mention_line = format!("bilbo: line 1: no quote after bilbo:{ID}; it was not checked");
        let rows = said.stdout(&View::PLAIN);
        assert_eq!(
            writes(&said, &View::PLAIN),
            [Emit::Stderr(mention_line.clone()), Emit::Stdout(rows)]
        );
        let human = writes(&said, &View::HUMAN);
        assert!(matches!(human[0], Emit::Stdout(_)));
        assert!(matches!(human[1], Emit::Stderr(_)));
        let stopped = stopped(
            &Place::Input,
            &[mention(1)],
            &Failure::Refused("no store at /home/me/store".to_owned()),
        );
        assert_eq!(
            writes(&stopped, &View::PLAIN),
            [
                Emit::Stderr(mention_line),
                Emit::Stderr("bilbo: no store at /home/me/store".to_owned())
            ]
        );
        assert_eq!(stopped.exit_code(), 1);
    }
}
