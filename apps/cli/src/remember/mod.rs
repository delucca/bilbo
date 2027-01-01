pub mod disk;
pub mod edit;
pub mod excluded;
pub mod follows;
pub mod guarded;
pub mod index;
pub mod looks;
pub mod messages;
pub mod note;
pub mod page;
pub mod prompt;
pub mod save;
pub mod view;

use std::collections::BTreeSet;
use std::io::BufRead;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use bilbo_entries::follows::Follow;
use bilbo_entries::kind::Kind;
use bilbo_entries::remember::{self, Output, Request, Tagging};
use bilbo_entries::tag;
use bilbo_store::labels::Tag;
use bilbo_store::segments::Store;
use clap::Command;
use clap::builder::NonEmptyStringValueParser;

use crate::console::args::{Misuse, usage, usage_misuse, usage_said};
use crate::console::closing::Closing;
use crate::console::env::Env;
use crate::console::indexing::Indexing;
use crate::console::message::{Message, Piece, not_a_tag, notice_message, sanitize};
use crate::console::outcome::{Exit, Failure, Outcome};
use crate::console::settings::{EDITOR, Settings};
use crate::console::theme::Mark;
use bilbo_entries::files::{Files, Node};
use disk::Disk;
use follows::Round;
use messages::{again, moves, passed, refusals, stopped, tagged, withdrawals};

const SUMMARY: &str = "Keep files, a page or a note as entries, and what changed since";
const ABOUT: &str =
    "bilbo remember: keep files, a page or a note as entries, and what changed since.";
const USAGE: &str = "bilbo remember <file|folder> | <url> | <file> --origin <origin>
  bilbo remember [<capture> --lines <ranges> | - | --edit]";

#[derive(Debug, clap::Args)]
#[command(about = SUMMARY, before_help = ABOUT, override_usage = USAGE)]
pub struct Args {
    #[arg(value_name = "file|folder")]
    pub target: Option<PathBuf>,
    #[arg(
        long,
        value_name = "kind",
        value_parser = NonEmptyStringValueParser::new(),
        requires = "target",
        help = "Run a kind, not the kind detected"
    )]
    pub kind: Option<String>,
    #[arg(
        long = "tag",
        value_name = "tag",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Declare this tag for every entry the run keeps"
    )]
    pub tags: Vec<String>,
    #[arg(
        long,
        requires = "target",
        help = "Save the target as a follow in the config file"
    )]
    pub follow: bool,
    #[arg(long, help = "Keep a note written in the editor remember.editor names")]
    pub edit: bool,
    #[arg(
        long,
        value_name = "origin",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Keep a saved file as the page of this URL or doc:<name>"
    )]
    pub origin: Option<String>,
    #[arg(long, help = "Keep nothing: hold the page's text and advise its lines")]
    pub look: bool,
    #[arg(
        long,
        value_name = "ranges",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Keep these lines of a look's capture, as 2-70,83-87"
    )]
    pub lines: Option<String>,
    #[arg(
        long,
        value_name = "title",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Give the page this title, not its first heading's"
    )]
    pub title: Option<String>,
    #[arg(long, help = "Read a PDF column after column, not as it is laid out")]
    pub columns: bool,
}

pub fn kind_row(kinds: &[Box<dyn Kind>]) -> String {
    let names: Vec<&str> = kinds.iter().map(|kind| kind.name()).collect();
    format!("Skip detection: {}", names.join(", "))
}

pub const PAGE: &str = "\
Output:
  new <n>, appended <n>, new generation <n>, unchanged <n>, refused <n>
  records <n>, raw bytes <n>, stored bytes <n>

Exit:
  0  success
  1  refused, nothing to keep, or a store, index, editor, fetch or PDF failure
  2  usage or config error, no editor for --edit, a config --follow cannot write

Examples:
  echo 'The beet seeds are in the drawer.' | bilbo remember - --tag garden

Docs: https://github.com/delucca/bilbo/wiki/Commands#remember";

pub struct Handed<'a> {
    pub written: &'a note::Written,
    pub page: &'a page::Needs,
}

pub fn run(
    root: &Command,
    args: Args,
    env: &mut Env,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
    handed: &Handed<'_>,
) -> Result<Outcome, Failure> {
    let written = handed.written;
    if args.edit && args.target.is_some() {
        return Err(usage(
            root,
            "--edit does not stand with a target: it keeps a note written in the editor".to_owned(),
            Some("remember"),
        ));
    }
    if args.target.is_none() && !args.edit {
        if let Some(option) = first_page_option(&args) {
            return Err(usage(
                root,
                format!("{option} needs a target"),
                Some("remember"),
            ));
        }
        if args.tags.is_empty() && env.terminal.is_some() {
            return prompted(root, env, settings, round, indexing, handed);
        }
        return Err(usage_said(
            root,
            &Message::made_of(
                Mark::Error,
                &[
                    Piece::Words("missing <file|folder>, - or --edit; "),
                    Piece::Command("bilbo refresh"),
                    Piece::Words(" keeps every follow"),
                ],
            ),
            Some("remember"),
        ));
    }
    let from_input = args
        .target
        .as_ref()
        .is_some_and(|target| target.as_os_str() == "-");
    if from_input && args.kind.is_some() {
        return Err(usage(
            root,
            "--kind does not stand with a note: its kind is note".to_owned(),
            Some("remember"),
        ));
    }
    if from_input && args.follow {
        return Err(usage(
            root,
            "--follow does not stand with a note: a follow is a file or folder".to_owned(),
            Some("remember"),
        ));
    }
    let a_note = from_input || args.edit;
    if a_note && let Some(option) = first_page_option(&args) {
        return Err(usage(
            root,
            format!("{option} does not stand with a note: a note is no page"),
            Some("remember"),
        ));
    }
    let lined = !a_note && args.lines.is_some();
    let url = !a_note && !lined && args.target.as_deref().is_some_and(is_url);
    if !a_note
        && !url
        && !lined
        && let Some(target) = &args.target
        && let Some(held) = page::held_target(
            settings,
            handed,
            target,
            [("--origin", args.origin.is_some()), ("--look", args.look)]
                .into_iter()
                .find_map(|(option, given)| given.then_some(option)),
        )
    {
        return held;
    }
    let saved = !a_note && !url && !lined && args.origin.is_some();
    let judged = if saved || url || lined {
        Some(page::judge(
            root,
            &page::Form {
                url: args.target.as_deref().filter(|_| url).map(Path::as_os_str),
                url_target: args.target.as_deref().is_some_and(is_url),
                lines: args.lines.as_deref().filter(|_| lined),
                columns: args.columns,
                origin: args.origin.as_deref(),
                page_kind: handed.page.kind,
                kind: args.kind.is_some(),
                follow: args.follow,
                look: args.look,
                title: args.title.as_deref(),
                tag: !args.tags.is_empty(),
            },
        )?)
    } else {
        None
    };
    let (origin, lines) = match judged {
        Some(page::Judged::Page(origin)) => (Some(origin), None),
        Some(page::Judged::Lines(ranges)) => (None, Some(ranges)),
        None => (None, None),
    };
    if !saved
        && !url
        && !a_note
        && !lined
        && let Some(option) = [
            ("--look", args.look),
            ("--title", args.title.is_some()),
            ("--columns", args.columns),
        ]
        .into_iter()
        .find_map(|(option, given)| given.then_some(option))
    {
        return Err(usage(
            root,
            format!("{option} needs a URL, or a file with --origin"),
            Some("remember"),
        ));
    }
    let mut named = BTreeSet::new();
    for text in &args.tags {
        let Some(name) = Tag::new(text) else {
            return Err(usage_misuse(
                root,
                &Misuse::quoting(not_a_tag(&format!("--tag '{text}'")), &[text]),
                Some("remember"),
            ));
        };
        named.insert(name);
    }
    if args.follow && !named.is_empty() {
        return Err(usage(
            root,
            "--tag does not stand with --follow: a follow keeps no tag".to_owned(),
            Some("remember"),
        ));
    }
    let tags = Tagging {
        tags: named,
        cap: settings.tag_cap.value,
    };
    let Some(target) = args.target else {
        return edited(&tags, written, env, settings, round, indexing);
    };
    if from_input {
        let text = note::from_input(&mut env.stdin)?;
        return typed(&text, &tags, written, env, settings, round, indexing);
    }
    if let Some(ranges) = lines {
        return page::keep_lines(
            &page::Lines {
                capture: &target,
                ranges: &ranges,
                title: args.title.as_deref(),
                tags: &tags,
            },
            handed,
            env,
            settings,
            round,
            indexing,
        );
    }
    if let Some(origin) = origin {
        let given = page::Given {
            look: args.look,
            source: match (&origin, url) {
                (bilbo_pages::origin::Origin::Url(url), true) => page::Source::Url(url),
                _ => page::Source::File(&target),
            },
            origin: &origin,
            title: args.title.as_deref(),
            columns: args.columns,
            tags: &tags,
        };
        if given.look {
            return page::look(&given, handed, settings, round, indexing);
        }
        return page::keep(&given, handed, env, settings, round, indexing);
    }
    let request = Request {
        target,
        kind: args.kind,
        tags,
        run: bilbo_entries::remember::Run::ByHand,
    };
    keep_files(root, &request, args.follow, env, settings, round, indexing)
}

pub fn is_url(target: &Path) -> bool {
    let bytes = target.as_os_str().as_bytes();
    bilbo_pages::origin::is_url(bytes)
}

fn first_page_option(args: &Args) -> Option<&'static str> {
    [
        ("--origin", args.origin.is_some()),
        ("--look", args.look),
        ("--lines", args.lines.is_some()),
        ("--title", args.title.is_some()),
        ("--columns", args.columns),
    ]
    .into_iter()
    .find_map(|(option, given)| given.then_some(option))
}

fn edited(
    tags: &Tagging,
    written: &note::Written,
    env: &mut Env,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
) -> Result<Outcome, Failure> {
    let editor = &settings.remember_editor.value;
    if editor.is_empty() {
        let mut names = vec![EDITOR.about.name];
        names.extend(EDITOR.about.default.reads());
        let last = names.pop().unwrap_or_default();
        return Err(Failure::Config(format!(
            "--edit needs an editor: set {} or {last}",
            names.join(", ")
        )));
    }
    edit::run(editor, tags, written, env, settings, round, indexing)
}

fn typed(
    text: &str,
    tags: &Tagging,
    written: &note::Written,
    env: &mut Env,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
) -> Result<Outcome, Failure> {
    let note = note::Note {
        text,
        id: None,
        tags,
        draft: None,
    };
    note::keep(note, written, env, settings, round, indexing)
}

struct Chosen<'a, 'b> {
    root: &'a Command,
    written: &'a note::Written,
    settings: &'a Settings,
    round: &'a Round<'a>,
    indexing: &'a Indexing<'b>,
    handed: &'a Handed<'a>,
    tags: Tagging,
}

impl prompt::Ways for Chosen<'_, '_> {
    fn typed(&mut self, env: &mut Env, input: &mut dyn BufRead) -> Result<Outcome, Failure> {
        let text = note::from_input(input)?;
        typed(
            &text,
            &self.tags,
            self.written,
            env,
            self.settings,
            self.round,
            self.indexing,
        )
    }

    fn editor(&mut self, env: &mut Env) -> Result<Outcome, Failure> {
        edited(
            &self.tags,
            self.written,
            env,
            self.settings,
            self.round,
            self.indexing,
        )
    }

    fn file(&mut self, env: &mut Env, target: PathBuf) -> Result<Outcome, Failure> {
        if let Some(held) = page::held_target(self.settings, self.handed, &target, None) {
            return held;
        }
        let request = Request {
            target,
            kind: None,
            tags: self.tags.clone(),
            run: bilbo_entries::remember::Run::ByHand,
        };
        keep_files(
            self.root,
            &request,
            false,
            env,
            self.settings,
            self.round,
            self.indexing,
        )
    }
}

fn prompted(
    root: &Command,
    env: &mut Env,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
    handed: &Handed<'_>,
) -> Result<Outcome, Failure> {
    let mut ways = Chosen {
        root,
        written: handed.written,
        settings,
        round,
        indexing,
        handed,
        tags: Tagging {
            tags: BTreeSet::new(),
            cap: settings.tag_cap.value,
        },
    };
    prompt::ask(env, settings.escape.value, &mut ways)
}

fn keep_files(
    root: &Command,
    request: &Request,
    follow: bool,
    env: &mut Env,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
) -> Result<Outcome, Failure> {
    indexing.progress.begin();
    indexing
        .progress
        .phase_at("looking for files under", &request.target);
    let mut plan =
        remember::plan(request, round.kinds, round.rules, &Disk).map_err(|error| match error {
            remember::Error::UnknownKind { .. } | remember::Error::SeveralKinds { .. } => {
                usage(root, sanitize(&error.to_string()), Some("remember"))
            }
            remember::Error::Target { .. }
            | remember::Error::Store(_)
            | remember::Error::Forget(_)
            | remember::Error::Contradiction { .. } => refused(&error),
        })?;
    plan.labelled = Some(round.labelled);
    indexing.progress.phase(|| {
        format!(
            "keeping {}",
            crate::console::text::count(plan.claims.len() as u64, "file", "files")
        )
    });

    let layout = settings.layout();
    Store::check(&layout)?;
    let mut notes = Vec::new();
    let (output, mut closing) = if plan.claims.is_empty() {
        (Output::unkept(&plan), Closing::default())
    } else {
        let notice = &mut env.notice;
        let mut store = Store::open(&layout, settings.store.options(), &mut |n| {
            notice(&notice_message(&n));
        })?;
        let fresh = if plan.tags.tags.is_empty() {
            Vec::new()
        } else {
            tag::unused(&plan.tags.tags, &store).map_err(|error| refused(&error))?
        };
        let mut output = Output::unkept(&plan);
        if let Err(error) = remember::keep_into(&plan, &Disk, &mut store, &mut output) {
            return Ok(stopped(
                std::slice::from_ref(&output),
                Vec::new(),
                &refused(&error),
                true,
            ));
        }
        notes = tagged(&output, &fresh);
        let kept = view::Totals::of(std::slice::from_ref(&output)).kept();
        let closing = follows::finish(store, round, indexing, kept);
        (output, closing)
    };
    let mut config = false;
    if follow && !closing.failed {
        if let Some(rule) = round.rules.over(&plan.target) {
            // Saved, it would stop every later pass.
            closing.messages.push(Message::warning(&format!(
                "not saved as a follow: exclude names the path {}, which is or holds {}",
                rule.display(),
                plan.target.display()
            )));
        } else {
            let follow = Follow {
                path: plan.target.clone(),
                kind: plan.kind.map(|kind| kind.name().to_owned()),
            };
            match save::save(settings, &follow, &|name| (env.var)(name)) {
                Ok(saved) => closing.messages.push(saved.message()),
                Err(refusal) => {
                    closing.messages.push(refusal.message());
                    config = true;
                }
            }
        }
    }
    let file = output.claimed == 0
        && Disk
            .canonical(&plan.target)
            .and_then(|path| Disk.node(&path))
            .is_ok_and(|node| node == Node::File);
    Ok(outcome(output, notes, closing, config, file))
}

#[must_use]
pub fn outcome(
    output: Output,
    notes: Vec<Message>,
    closing: Closing,
    config: bool,
    file: bool,
) -> Outcome {
    let mut diagnostics = refusals(std::slice::from_ref(&output));
    diagnostics.extend(excluded::excluded(std::slice::from_ref(&output)));
    if !closing.failed {
        diagnostics.extend(moves(std::slice::from_ref(&output)));
        diagnostics.extend(withdrawals(std::slice::from_ref(&output)));
        diagnostics.extend(passed(std::slice::from_ref(&output)));
        diagnostics.extend(again(std::slice::from_ref(&output)));
    }
    diagnostics.extend(notes);
    if output.claimed == 0 {
        let target = output.target.display();
        let left_out = output
            .items
            .iter()
            .any(|item| matches!(item.outcome, remember::Outcome::Excluded(_)));
        diagnostics.push(Message::warning(&match &output.kind {
            _ if left_out && file => format!("nothing to keep: exclude leaves out {target}"),
            _ if left_out => {
                format!("nothing to keep: exclude leaves out every file under {target}")
            }
            None => format!("nothing to keep: no kind claims a file under {target}"),
            Some(kind) => format!("nothing to keep: {kind} claims no file under {target}"),
        }));
        if file && output.kind.is_none() {
            diagnostics.push(Message::info(
                "a saved page needs its origin: --origin <url> or --origin doc:<name>",
            ));
        }
    }
    let closing_bad = closing.failed || closing.refused;
    diagnostics.extend(closing.messages);
    let refused = output.tally().refused > 0 || closing.refused;
    let exit = if config {
        Exit::Config
    } else if output.claimed == 0 || refused || closing.failed {
        Exit::Refused
    } else {
        Exit::Success
    };
    let run = view::Run {
        by_hand: true,
        trouble: view::troubled(&diagnostics, closing_bad || config),
    };
    Outcome::new(view::plain(&output))
        .with_human(move |view| view::human(&output, &run, view))
        .with_diagnostics(diagnostics)
        .with_exit(exit)
}

fn refused(error: &dyn std::fmt::Display) -> Failure {
    Failure::Refused(sanitize(&error.to_string()))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use bilbo_entries::remember::{Item, Met, Outcome, Output};
    use bilbo_store::id::Id;

    use super::outcome;
    use crate::console::closing::Closing;
    use crate::console::message::Message;
    use crate::console::view::View;

    #[test]
    fn a_target_is_a_url_only_by_its_first_bytes() {
        for url in ["http://x", "https://x", "https://example.org/a b"] {
            assert!(super::is_url(Path::new(url)), "{url}");
        }
        for path in [
            "./http://x",
            "HTTP://x",
            "ftp://x",
            "http:/x",
            "notes/http://x",
            "-",
        ] {
            assert!(!super::is_url(Path::new(path)), "{path}");
        }
    }

    fn refused_after_the_way_back() -> Output {
        let id = Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DE").expect("an id");
        Output {
            target: PathBuf::from("/home/me/notes"),
            kind: Some("markdown".to_owned()),
            claimed: 1,
            items: vec![Item {
                path: PathBuf::from("/home/me/notes/a.md"),
                outcome: Outcome::Refused("it is too large to keep".to_owned()),
                moved: None,
                carried: None,
                withdrew: None,
                forgotten: Some(Met::Again { id, bytes: 64 }),
                held_by: None,
                tagged: false,
                recorded: false,
            }],
            records: 0,
            raw_bytes: 0,
            stored_bytes: 0,
            tagged: 0,
            left_in_recall: 0,
        }
    }

    fn lines(closing: Closing) -> Vec<String> {
        outcome(
            refused_after_the_way_back(),
            Vec::new(),
            closing,
            false,
            false,
        )
        .stderr_lines(&View::PLAIN)
    }

    #[test]
    fn a_refused_way_back_says_took_back_only_when_the_close_did_not_fail() {
        let ended = lines(Closing::default());
        assert_eq!(
            ended,
            [
                "bilbo: refused /home/me/notes/a.md: it is too large to keep",
                "bilbo: took /home/me/notes/a.md back as entry 01JC5Q3V7XKM4P8R2T6W9YB0DE, which was forgotten; its file was refused",
            ]
        );
        let failed = lines(Closing {
            messages: vec![Message::error("the close failed")],
            failed: true,
            refused: false,
            ..Closing::default()
        });
        assert_eq!(
            failed,
            [
                "bilbo: refused /home/me/notes/a.md: it is too large to keep",
                "bilbo: the close failed",
            ]
        );
    }

    fn kept_one() -> Output {
        let mut out = refused_after_the_way_back();
        out.items[0].outcome =
            Outcome::New(Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DE").expect("an id"));
        out.items[0].forgotten = None;
        out.claimed = 2;
        out
    }

    fn unchanged_item() -> Output {
        let mut out = refused_after_the_way_back();
        out.items[0].outcome =
            Outcome::Unchanged(Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DE").expect("an id"));
        out.items[0].forgotten = None;
        out
    }

    #[test]
    fn a_follow_whose_folder_could_not_be_synced_is_trouble_through_the_caller() {
        let synced = Closing {
            messages: vec![Message::warning(
                "saved the follow in /c/config.toml; its folder could not be synced: no sync",
            )],
            failed: false,
            refused: false,
            ..Closing::default()
        };
        let said = outcome(unchanged_item(), Vec::new(), synced, false, false);
        assert_eq!(said.exit_code(), 0);
        assert!(
            said.stdout(&View::HUMAN)
                .starts_with("\x1b[33m▲\x1b[39m  nothing new to remember\n")
        );
        assert_eq!(
            said.stderr_lines(&View::PLAIN),
            ["bilbo: saved the follow in /c/config.toml; its folder could not be synced: no sync"]
        );
        let mut refused = refused_after_the_way_back();
        refused.items.push(unchanged_item().items.remove(0));
        refused.claimed = 2;
        let synced = Closing {
            messages: vec![Message::warning(
                "saved the follow in /c/config.toml; its folder could not be synced: no sync",
            )],
            failed: false,
            refused: false,
            ..Closing::default()
        };
        let both = outcome(refused, Vec::new(), synced, false, false);
        assert_eq!(both.exit_code(), 1);
        assert!(both.stdout(&View::HUMAN).starts_with("\x1b[33m▲\x1b[39m  "));
        let lines = both.stderr_lines(&View::PLAIN);
        assert!(lines[0].starts_with("bilbo: refused /home/me/notes/a.md"));
        assert!(
            lines
                .last()
                .is_some_and(|line| line.contains("could not be synced"))
        );
    }

    #[test]
    fn a_run_that_stops_after_it_kept_something_keeps_its_summary() {
        use super::stopped;
        use crate::console::outcome::Failure;
        let mut kept = refused_after_the_way_back();
        kept.items[0].outcome =
            Outcome::New(Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DE").expect("an id"));
        kept.items[0].forgotten = None;
        let said = stopped(
            std::slice::from_ref(&kept),
            Vec::new(),
            &Failure::Refused("the store stopped".to_owned()),
            true,
        );
        assert_eq!(said.exit_code(), 1);
        assert!(
            said.stdout(&View::HUMAN)
                .starts_with("\x1b[33m▲\x1b[39m  remembered 1 entry\n")
        );
        assert_eq!(said.stdout(&View::PLAIN), "");
        assert_eq!(
            said.stderr_lines(&View::PLAIN),
            ["bilbo: the store stopped"]
        );
        let mut refused = refused_after_the_way_back();
        refused.items[0].path = PathBuf::from("/home/me/notes/b.md");
        refused.items[0].forgotten = None;
        let mut mixed = kept_one();
        mixed.items.append(&mut refused.items);
        let said = stopped(
            std::slice::from_ref(&mixed),
            Vec::new(),
            &Failure::Refused("the store stopped".to_owned()),
            true,
        );
        assert_eq!(
            said.stderr_lines(&View::PLAIN),
            ["bilbo: the store stopped"],
            "a pipe gets the failure alone"
        );
        let shown = said.stderr_lines(&View::HUMAN);
        assert_eq!(shown.len(), 2, "{shown:?}");
        assert!(shown[0].contains("b.md"), "{shown:?}");
        assert!(shown[1].contains("the store stopped"), "{shown:?}");
        let mut only_refused = refused_after_the_way_back();
        only_refused.items[0].forgotten = None;
        let nothing_kept = stopped(
            std::slice::from_ref(&only_refused),
            Vec::new(),
            &Failure::Refused("the store stopped".to_owned()),
            true,
        );
        assert_eq!(nothing_kept.stdout(&View::HUMAN), "");
        let shown = nothing_kept.stderr_lines(&View::HUMAN);
        assert_eq!(shown.len(), 2, "{shown:?}");
        assert!(shown[0].contains("a.md"), "{shown:?}");
        assert!(shown[1].contains("the store stopped"), "{shown:?}");
        assert_eq!(
            nothing_kept.stderr_lines(&View::PLAIN),
            ["bilbo: the store stopped"]
        );
        let none = stopped(
            std::slice::from_ref(&unchanged_item()),
            Vec::new(),
            &Failure::Refused("the store stopped".to_owned()),
            true,
        );
        assert_eq!(none.stdout(&View::HUMAN), "");
    }
}
