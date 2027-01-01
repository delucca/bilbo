use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bilbo_entries::exclude::Verdict;
use bilbo_entries::remember::{self, Made, MadeAnswer, Tagging, Tally, Word};
use bilbo_pages::capture::{self, Reason};
use bilbo_pages::convert::Convert;
use bilbo_pages::extract::{self, Extract, Failure as Program};
use bilbo_pages::fetch::{Fault, Fetch, Target};
use bilbo_pages::held::{Record, Seen, Stem};
use bilbo_pages::keys;
use bilbo_pages::lines;
use bilbo_pages::media::ReadAs;
use bilbo_pages::origin::{Origin, Refusal};
use bilbo_pages::ranges::Ranges;
use bilbo_pages::source::{self, Front, Refusal as Cut, Title};
use bilbo_pages::suggest::{self, Warning};
use bilbo_pages::text;
use bilbo_settings::edit::{self, Within};
use bilbo_store::id::Id;
use bilbo_store::labels::CaptureLabel;
use bilbo_store::segments::Store;
use clap::Command;

use super::disk::Disk;
use super::follows::{self, Round};
use super::looks::{Capture, Found, Looks, Unremoved};
use super::note::{open_store, outcome};
use super::refused;
use super::view::{self, Totals};
use crate::console::args::{Misuse, usage, usage_misuse};
use crate::console::closing::Closing;
use crate::console::env::Env;
use crate::console::indexing::Indexing;
use crate::console::message::{
    Message, Piece, line as message_line, new_tags, renders_as_written, shell_word,
};
use crate::console::outcome::{Exit, Failure, Outcome};
use crate::console::settings::{LOOK_OLD_AFTER, Settings};
use crate::console::text::{count, group};
use crate::console::theme::Mark;
use crate::console::view::View;

pub struct Needs {
    pub kind: &'static str,
    pub clock: Box<dyn Fn() -> SystemTime>,
    pub fetch: Box<dyn Fetch>,
    pub convert: Box<dyn Convert>,
    pub extract: Box<dyn Extract>,
    pub day: fn(SystemTime) -> String,
}

pub enum Source<'a> {
    File(&'a Path),
    Url(&'a str),
}

pub struct Given<'a> {
    pub look: bool,
    pub source: Source<'a>,
    pub origin: &'a Origin,
    pub title: Option<&'a str>,
    pub columns: bool,
    pub tags: &'a Tagging,
}

fn origin(root: &Command, value: &str) -> Result<Origin, Failure> {
    parsed(root, value, Origin::parse(value))
}

fn parsed(root: &Command, value: &str, result: Result<Origin, Refusal>) -> Result<Origin, Failure> {
    result.map_err(|refusal| {
        let misuse = match refusal {
            Refusal::Neither => Misuse::quoting(
                format!("--origin '{value}' is neither an http or https URL nor doc:<name>"),
                &[value],
            ),
            Refusal::NoHost => Misuse::quoting(format!("the URL '{value}' names no host"), &[value]),
            Refusal::UserInfo => Misuse::quoting(
                format!("the URL '{value}' holds a user name or a password: give it without them"),
                &[value],
            ),
            Refusal::Port => Misuse::quoting(
                format!("the URL '{value}' names a port that is not a number from 1 to 65535"),
                &[value],
            ),
            Refusal::Fragment(fragment) => {
                let hash = format!("#{fragment}");
                Misuse::quoting(
                    format!(
                        "the URL '{value}' holds the fragment '{hash}': give the page's URL without it"
                    ),
                    &[value, &hash],
                )
            }
            Refusal::Unwritable => Misuse::quoting(
                format!("the URL '{value}' holds white space, a control character, '\"' or '\\'"),
                &[value],
            ),
            Refusal::Name => Misuse::quoting(
                format!("--origin '{value}' needs a name of one line with no '\"' and no '\\'"),
                &[value],
            ),
        };
        usage_misuse(root, &misuse, Some("remember"))
    })
}

fn title_ok(root: &Command, value: &str) -> Result<(), Failure> {
    if text::is_blank(value) || !text::one_line(value) {
        return Err(usage(
            root,
            "--title must be one line that is not blank, with no control character".to_owned(),
            Some("remember"),
        ));
    }
    Ok(())
}

fn data(mark: Mark, before: &str, shown: &str, after: &str) -> Message {
    Message::escaped_of(
        mark,
        &[
            Piece::Words(before),
            Piece::Data(shown),
            Piece::Words(after),
        ],
    )
}

fn not_removed_message(unremoved: &Unremoved) -> Message {
    match unremoved {
        Unremoved::File { path, reason } => data(
            Mark::Warning,
            "could not remove ",
            &path.display().to_string(),
            &format!(": {reason}"),
        ),
        Unremoved::Locked { record, lock, why } => Message::escaped_of(
            Mark::Warning,
            &[
                Piece::Words("could not remove "),
                Piece::Data(&record.display().to_string()),
                Piece::Words(": "),
                Piece::Data(&lock.display().to_string()),
                Piece::Words(&format!(" {why}")),
            ],
        ),
    }
}

fn program_phrase(failure: &Program, size: &str, timeout: &str) -> String {
    match failure {
        Program::NotStarted(words) => {
            format!(" could not be started: {words}; pages.pdf.program names the program")
        }
        Program::System(words) => format!(" could not be run to its end: {words}"),
        Program::OverLimit => format!(" printed more than pages.size ({size})"),
        Program::TimedOut => format!(" did not finish within {timeout}"),
        Program::Signal => " was ended by a signal".to_owned(),
        Program::Exited(code) => format!(" exited with code {code}"),
    }
}

fn failure_message(
    origin: &str,
    name: &str,
    failure: &Program,
    size: &str,
    timeout: &str,
) -> Message {
    Message::escaped_of(
        Mark::Error,
        &[
            Piece::Words("cannot read "),
            Piece::Data(origin),
            Piece::Words(": it is a PDF and "),
            Piece::Data(name),
            Piece::Words(&program_phrase(failure, size, timeout)),
        ],
    )
}

pub enum Why {
    Words(String),
    NoPdfText(String),
    Coding(String),
    CodingUnreadable,
    Media(String),
    MediaUnreadable,
}

enum Said {
    Refused(Why),
    Failed(Failure),
}

fn judged(reason: &Reason, name: &str, settings: &Settings, origin: &Origin) -> Said {
    let size = || keys::SIZE.shown(&settings.pages.size).to_bare();
    let words = |text: String| Said::Refused(Why::Words(text));
    match reason {
        Reason::Program(failure) => Said::Failed(Failure::Said(failure_message(
            &origin.shown(),
            name,
            failure,
            &size(),
            &keys::TIMEOUT.shown(&settings.pages.timeout).to_bare(),
        ))),
        Reason::Over => words(format!("it is over pages.size ({})", size())),
        Reason::MarkdownOver => words(format!(
            "its Markdown would be over pages.size ({})",
            size()
        )),
        Reason::TooDeep => words(format!(
            "its elements nest deeper than pages.html.depth ({})",
            keys::HTML_DEPTH.shown(&settings.pages.html_depth).to_bare()
        )),
        Reason::NotUtf8(byte) => words(format!("not UTF-8 (byte {byte})")),
        Reason::NoText(ReadAs::Html) => words("it converted to no text".to_owned()),
        Reason::NoText(ReadAs::Text) => words("it holds only white space".to_owned()),
        Reason::NoText(ReadAs::Pdf) => Said::Refused(Why::NoPdfText(name.to_owned())),
        Reason::Coding(coding) => Said::Refused(Why::Coding(coding.clone())),
        Reason::CodingUnreadable => Said::Refused(Why::CodingUnreadable),
        Reason::Media(essence) => Said::Refused(Why::Media(essence.clone())),
        Reason::MediaUnreadable => Said::Refused(Why::MediaUnreadable),
        Reason::Status(status) => cannot_fetch(origin, &format!("it answered {status}")),
        Reason::Redirect(target) => cannot_fetch(origin, &target_words(*target)),
        Reason::Fault(fault) => Said::Failed(fault_failure(
            origin,
            fault,
            &keys::TIMEOUT.shown(&settings.pages.timeout).to_bare(),
        )),
    }
}

fn cannot_fetch(origin: &Origin, reason: &str) -> Said {
    Said::Failed(fetch_failure_with(origin, reason, None))
}

fn target_words(target: Target) -> String {
    let to = "it redirects to a URL ";
    match target {
        Target::Unreadable(status) => {
            format!("it answered {status} with a Location bilbo cannot read")
        }
        Target::Neither => format!("{to}that is neither http nor https"),
        Target::NoHost => format!("{to}that names no host"),
        Target::UserInfo => format!("{to}that holds a user name or a password"),
        Target::Port => format!("{to}whose port is not a number from 1 to 65535"),
        Target::Unwritable => {
            format!("{to}that holds white space, a control character, '\"' or '\\'")
        }
        Target::Unfetchable => format!("{to}bilbo cannot fetch"),
    }
}

pub fn fault_failure(origin: &Origin, fault: &Fault, timeout: &str) -> Failure {
    let (lead, words): (String, Option<&str>) = match fault {
        Fault::NotAUrl => ("it is not a URL bilbo can fetch".to_owned(), None),
        Fault::HostNotFound => ("the host was not found".to_owned(), None),
        Fault::Secure(words) => ("the secure connection failed: ".to_owned(), Some(words)),
        Fault::Connection(Some(words)) => ("the connection failed: ".to_owned(), Some(words)),
        Fault::Connection(None) => ("the connection failed".to_owned(), None),
        Fault::TooManyRedirects(most) => (format!("it needed more than {most} redirects"), None),
        Fault::Over => ("it is over pages.size".to_owned(), None),
        Fault::Timeout => (format!("it did not answer within {timeout}"), None),
        Fault::BrokeOff(words) => ("the answer broke off: ".to_owned(), Some(words)),
        Fault::Request => ("the request failed".to_owned(), None),
        Fault::Route => (
            "the environment names a proxy that is neither http nor https, and bilbo uses no other"
                .to_owned(),
            None,
        ),
    };
    fetch_failure_with(origin, &lead, words)
}

pub fn fetch_failure_with(origin: &Origin, lead: &str, words: Option<&str>) -> Failure {
    let shown = origin.shown();
    let head = format!(": {lead}");
    let mut pieces = vec![
        Piece::Words("cannot fetch "),
        Piece::Data(&shown),
        Piece::Words(&head),
    ];
    if let Some(words) = words {
        pieces.push(Piece::Data(words));
    }
    Failure::Said(Message::escaped_of(Mark::Error, &pieces))
}

fn refusal(origin: &Origin, why: &Why) -> Message {
    match why {
        Why::Coding(coding) => Message::escaped_of(
            Mark::Warning,
            &[
                Piece::Words("refused "),
                Piece::Data(&origin.shown()),
                Piece::Words(": it answered with the content coding "),
                Piece::Data(coding),
                Piece::Words(", which bilbo does not undo"),
            ],
        ),
        Why::Media(essence) => Message::escaped_of(
            Mark::Warning,
            &[
                Piece::Words("refused "),
                Piece::Data(&origin.shown()),
                Piece::Words(": it answered "),
                Piece::Data(essence),
                Piece::Words("; bilbo takes HTML, Markdown, plain text and PDF"),
            ],
        ),
        Why::Words(words) => data(
            Mark::Warning,
            "refused ",
            &origin.shown(),
            &format!(": {words}"),
        ),
        Why::CodingUnreadable => Message::escaped_of(
            Mark::Warning,
            &[
                Piece::Words("refused "),
                Piece::Data(&origin.shown()),
                Piece::Words(": it answered a content coding bilbo cannot read"),
            ],
        ),
        Why::MediaUnreadable => Message::escaped_of(
            Mark::Warning,
            &[
                Piece::Words("refused "),
                Piece::Data(&origin.shown()),
                Piece::Words(": it answered a media type bilbo cannot read"),
            ],
        ),
        Why::NoPdfText(name) => Message::escaped_of(
            Mark::Warning,
            &[
                Piece::Words("refused "),
                Piece::Data(&origin.shown()),
                Piece::Words(": "),
                Piece::Data(name),
                Piece::Words(" found no text in it"),
            ],
        ),
    }
}

pub fn nothing_kept(origin: &Origin, why: &Why) -> Outcome {
    let totals = Totals {
        tally: Tally {
            refused: 1,
            ..Tally::default()
        },
        claimed: 1,
        ..Totals::default()
    };
    outcome(&totals, vec![refusal(origin, why)], Exit::Refused)
}

struct Read {
    capture: capture::Capture,
    at: SystemTime,
    redirected: Option<String>,
}

fn read_capture(
    given: &Given<'_>,
    handed: &super::Handed<'_>,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
) -> Result<Read, Said> {
    let needs = handed.page;
    let program = extract::name_of(&settings.pages.pdf_program.value).to_owned();
    let judge = |reason: Reason| judged(&reason, &program, settings, given.origin);
    let target = match given.source {
        Source::Url(url) => {
            indexing.progress.begin();
            indexing
                .progress
                .phase(|| format!("fetching {}", message_line(&View::HUMAN, url)));
            let told = |read_as: ReadAs| {
                if read_as == ReadAs::Pdf {
                    indexing.progress.phase(|| "reading the PDF".to_owned());
                }
            };
            let ports = capture::Ports {
                fetch: &*needs.fetch,
                convert: &*needs.convert,
                extract: &*needs.extract,
                clock: &*needs.clock,
                redirects: settings.pages.redirects.value,
                told: &told,
            };
            let fetched =
                capture::from_url(url, given.columns, &settings.pages.convert_bounds(), &ports)
                    .map_err(judge)?;
            return Ok(Read {
                capture: fetched.capture,
                at: fetched.at,
                redirected: fetched.redirected,
            });
        }
        Source::File(target) => target,
    };
    let shown = target.display().to_string();
    let bytes = match edit::read_within(&judged_path(round, target)?, settings.pages.size.value) {
        Ok(Within::Bytes(bytes)) => bytes,
        Ok(Within::Over) => return Err(judge(Reason::Over)),
        Err(error) => {
            return Err(Said::Failed(refused(&format!(
                "cannot read {shown}: {}",
                bilbo_settings::fault::words(&error)
            ))));
        }
    };
    let at = (needs.clock)();
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let read_as = bilbo_pages::media::of_file(&name, &bytes);
    if read_as != ReadAs::Pdf {
        judged_by_rule(round.rules.page(round.kinds, &bytes))?;
    }
    indexing.progress.begin();
    if read_as == ReadAs::Pdf {
        indexing.progress.phase(|| "reading the PDF".to_owned());
    }
    capture::from_file(
        read_as,
        &bytes,
        given.columns,
        &settings.pages.convert_bounds(),
        &*needs.convert,
        &*needs.extract,
    )
    .map(|capture| Read {
        capture,
        at,
        redirected: None,
    })
    .map_err(judge)
}

fn judged_path(round: &Round<'_>, target: &Path) -> Result<PathBuf, Said> {
    if round.rules.is_empty() {
        return Ok(target.to_path_buf());
    }
    if let Ok(path) = std::path::absolute(target) {
        judged_by_rule(round.rules.path(&path))?;
    }
    let Ok(path) = fs::canonicalize(target) else {
        return Ok(target.to_path_buf());
    };
    judged_by_rule(round.rules.path(&path))?;
    if path.is_file() {
        for kind in round.kinds {
            for claim in kind.claims(&Disk, &path).entries {
                judged_by_rule(round.rules.claim(&claim))?;
            }
        }
    }
    Ok(path)
}

fn judged_by_rule(verdict: Verdict) -> Result<(), Said> {
    let why = match verdict {
        Verdict::Clear => return Ok(()),
        Verdict::Excluded(why) => why,
        Verdict::Untold(why) => format!("exclude cannot be judged: {why}"),
    };
    Err(Said::Refused(Why::Words(why)))
}

pub fn keep(
    given: &Given<'_>,
    handed: &super::Handed<'_>,
    env: &mut Env,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
) -> Result<Outcome, Failure> {
    let result = kept(given, handed, env, settings, round, indexing);
    sweep_after(settings, handed, &given.source, None);
    result
}

fn kept(
    given: &Given<'_>,
    handed: &super::Handed<'_>,
    env: &mut Env,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
) -> Result<Outcome, Failure> {
    let (held, at, redirected) = match read_capture(given, handed, settings, round, indexing) {
        Ok(read) => (read.capture, read.at, read.redirected),
        Err(Said::Failed(failure)) => return Err(failure),
        Err(Said::Refused(why)) => return Ok(nothing_kept(given.origin, &why)),
    };
    let found = match given.title {
        Some(_) => None,
        None => suggest::title(&held.text, held.page.as_ref()),
    };
    let title = match (given.title, &found) {
        (Some(title), _) => Title::Given(title),
        (None, Some((line, words))) => Title::Line(*line, words),
        (None, None) => Title::Absent,
    };
    let Ok(made) = source::make(&source::Request {
        capture: &held.text,
        ranges: None,
        title,
        origin: given.origin,
    }) else {
        return Ok(nothing_kept(
            given.origin,
            &Why::Words("the kept lines hold no text".to_owned()),
        ));
    };
    let mut diagnostics = Vec::new();
    diagnostics.extend(redirect_note(given.origin, redirected.as_deref()));
    if held.columns_ignored {
        diagnostics.push(data(
            Mark::Warning,
            "--columns changed nothing: ",
            &given.origin.shown(),
            " is not a PDF",
        ));
    }
    store_keep(
        Keeping {
            origin: given.origin,
            made: &made,
            external: held.external,
            extractor: held.extractor.as_deref(),
            at,
            tags: given.tags,
            diagnostics,
            after: &Vec::new,
        },
        handed,
        env,
        settings,
        round,
        indexing,
    )
}

struct Keeping<'a> {
    origin: &'a Origin,
    made: &'a source::Made,
    external: bool,
    extractor: Option<&'a str>,
    at: SystemTime,
    tags: &'a Tagging,
    diagnostics: Vec<Message>,
    after: &'a dyn Fn() -> Vec<Message>,
}

fn store_keep(
    keeping: Keeping<'_>,
    handed: &super::Handed<'_>,
    env: &mut Env,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
) -> Result<Outcome, Failure> {
    let Keeping {
        origin,
        made,
        external,
        extractor,
        at,
        tags,
        mut diagnostics,
        after,
    } = keeping;
    let needs = handed.page;
    indexing.progress.begin();
    if made.titled_by_origin {
        diagnostics.push(Message::warning(
            "no level-1 heading gives a title: the title is the origin; --title gives one",
        ));
    }
    if made.moved_down {
        diagnostics.push(Message::warning(
            "the kept lines hold a level-1 heading, so every heading in them moved one level down",
        ));
    }
    let id = Id::mint().map_err(|error| refused(&error))?;
    let label = CaptureLabel::new(origin.label())
        .ok_or_else(|| Failure::Config("a page's capture label is empty".to_owned()))?;
    let day = (needs.day)(at);
    let front = Front {
        origin,
        day: &day,
        external,
        extractor,
    };
    let text =
        |id: Id, earlier: Option<&[u8]>| source::bytes(made, &front, &id.to_string(), earlier);
    let kind = round
        .kinds
        .iter()
        .find(|kind| kind.name() == needs.kind)
        .ok_or_else(|| Failure::Config(format!("no kind {} to keep a page as", needs.kind)))?;
    let (mut store, fresh) = open_store(tags, settings, env)?;
    let answer = remember::keep_made(
        &mut store,
        &Made {
            kind: &**kind,
            label: &label,
            id,
            tags,
            text: &text,
            labelled: Some(round.labelled),
        },
    );
    let mut closing = match &answer {
        MadeAnswer::Kept { word, .. } => {
            follows::finish(store, round, indexing, u64::from(*word != Word::Unchanged))
        }
        MadeAnswer::Refused(_) => follows::finish(store, round, indexing, 0),
        _ => {
            store.release();
            Closing::default()
        }
    };
    if matches!(answer, MadeAnswer::Kept { .. }) {
        closing.messages.extend(after());
    }
    answered(answer, origin, &fresh, closing, diagnostics)
}

pub fn answered(
    answer: MadeAnswer,
    origin: &Origin,
    fresh: &[bilbo_store::labels::Tag],
    closing: Closing,
    mut diagnostics: Vec<Message>,
) -> Result<Outcome, Failure> {
    let shown = origin.shown();
    match answer {
        MadeAnswer::Kept {
            id,
            word,
            before,
            records,
            raw_bytes,
            stored_bytes,
            tagged,
            taken_back,
        } => {
            let mut tally = Tally::default();
            match word {
                Word::New => tally.new = 1,
                Word::Appended => tally.appended = 1,
                Word::NewGeneration => tally.new_generation = 1,
                Word::Unchanged => tally.unchanged = 1,
            }
            let totals = Totals {
                tally,
                claimed: 1,
                records,
                raw_bytes,
                stored_bytes,
                updated: u64::from(word == Word::Unchanged && (tagged || taken_back)),
            };
            diagnostics.push(if word == Word::New {
                data(Mark::Info, "kept ", &shown, &format!(" as {id}"))
            } else if taken_back || before.is_some_and(|before| !before.held_records) {
                data(
                    Mark::Info,
                    "kept ",
                    &shown,
                    &format!(" again: its entry {id} was forgotten"),
                )
            } else if word == Word::Unchanged {
                Message::escaped_of(
                    Mark::Info,
                    &[
                        Piece::Data(&shown),
                        Piece::Words(&format!(" is already kept as {id}: its text is the same")),
                    ],
                )
            } else {
                let generation = before.map_or(0, |before| before.generation.0);
                Message::escaped_of(
                    Mark::Info,
                    &[
                        Piece::Words("kept "),
                        Piece::Data(&shown),
                        Piece::Words(&format!(" as {id} again: its text changed; ")),
                        Piece::Command(&format!("bilbo read {id}#g{generation}")),
                        Piece::Words(" prints the outline of what it held"),
                    ],
                )
            });
            if tagged {
                diagnostics.push(Message::info(&format!(
                    "tagged {}",
                    count(1, "entry", "entries")
                )));
                diagnostics.extend(new_tags(fresh));
            }
            diagnostics.extend(closing.messages);
            let exit = if closing.failed || closing.refused {
                Exit::Refused
            } else {
                Exit::Success
            };
            Ok(outcome(&totals, diagnostics, exit))
        }
        MadeAnswer::Refused(reason) => {
            let totals = Totals {
                tally: Tally {
                    refused: 1,
                    ..Tally::default()
                },
                claimed: 1,
                ..Totals::default()
            };
            diagnostics.push(data(
                Mark::Warning,
                "refused ",
                &shown,
                &format!(": {reason}"),
            ));
            diagnostics.extend(closing.messages);
            Ok(outcome(&totals, diagnostics, Exit::Refused))
        }
        MadeAnswer::BeforeCapture(error) => Err(refused(&error)),
        MadeAnswer::AtCapture { id, error } => Err(refused(&format!(
            "{error}; the page may have been kept as {id}"
        ))),
        MadeAnswer::AtTags { id, error } => Err(refused(&format!(
            "{error}; the page was kept as {id}, and its tags may not have been declared"
        ))),
    }
}

fn plain_path(path: &Path) -> bool {
    path.to_str().is_some_and(renders_as_written)
}

fn cannot_hold(folder: &Path, reason: &str) -> Failure {
    refused(&format!(
        "cannot hold the look in {}: {reason}",
        folder.display()
    ))
}

fn redirect_note(origin: &Origin, final_url: Option<&str>) -> Option<Message> {
    let final_url = final_url?;
    Some(Message::escaped_of(
        Mark::Info,
        &[
            Piece::Words("redirected "),
            Piece::Data(&origin.shown()),
            Piece::Words(": the answer came from "),
            Piece::Data(final_url),
        ],
    ))
}

fn warning_of(warning: &Warning) -> Message {
    match warning {
        Warning::UnclosedFence { line } => Message::warning(&format!(
            "unclosed fence: the code fence on line {line} is never closed"
        )),
        Warning::Navigation {
            first,
            last,
            count: found,
        } => Message::warning(&format!(
            "navigation suspect: lines {first}-{last}, {} of links only",
            count(*found as u64, "line", "lines")
        )),
        Warning::HeadingLost { level, text } => Message::escaped_of(
            Mark::Warning,
            &[
                Piece::Words(&format!("heading lost: <h{level}> '")),
                Piece::Data(text),
                Piece::Words("' is not a heading in the capture"),
            ],
        ),
        Warning::HeadingsLost { more } => {
            Message::warning(&format!("heading lost: {} more", group(*more as u64)))
        }
        Warning::Columns {
            gap,
            gapped,
            texted,
        } => Message::warning(&format!(
            "columns suspect: a gap of {gap} spaces or more inside {} of {}; --columns reads a PDF column after column",
            group(*gapped as u64),
            count(*texted as u64, "line", "lines")
        )),
    }
}

pub fn look(
    given: &Given<'_>,
    handed: &super::Handed<'_>,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
) -> Result<Outcome, Failure> {
    let mut published = None;
    let result = looked(given, handed, settings, round, indexing, &mut published);
    sweep_after(settings, handed, &given.source, published.as_ref());
    result
}

fn looked(
    given: &Given<'_>,
    handed: &super::Handed<'_>,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
    published: &mut Option<Stem>,
) -> Result<Outcome, Failure> {
    let layout = settings.layout();
    Store::check(&layout)?;
    let state = Store::state_folder(&layout, true)?
        .ok_or_else(|| refused(&"the state folder is missing"))?;
    let folder = Looks::path(state.path());
    let sample = folder.join(Stem::of(given.origin, b"").capture_name());
    if !plain_path(&sample) {
        return Err(cannot_hold(
            &folder,
            "its path cannot be printed as it is; set paths.state to a folder whose path is plain text",
        ));
    }
    let resolved = match given.source {
        Source::File(target) => fs::canonicalize(target).ok(),
        Source::Url(_) => None,
    };
    let held = Looks::make(
        &state,
        &settings.config.value,
        match given.source {
            Source::File(target) => resolved.as_deref().or(Some(target)),
            Source::Url(_) => None,
        },
    )
    .map_err(|reason| cannot_hold(&folder, &reason))?;
    held.judge_lock()
        .map_err(|reason| cannot_hold(&folder, &reason))?;
    let read = match read_capture(given, handed, settings, round, indexing) {
        Ok(read) => read,
        Err(Said::Failed(failure)) => return Err(failure),
        Err(Said::Refused(why)) => return Ok(said(vec![refusal(given.origin, &why)])),
    };
    let capture = read.capture;
    let redirected = read.redirected;
    let advice = suggest::suggest(
        &capture.text,
        capture.read_as,
        capture.page.as_ref(),
        &settings.pages.advice(),
        given.columns,
    );
    let bytes = capture.text.as_bytes();
    let stem = Stem::of(given.origin, bytes);
    let file = resolved
        .as_deref()
        .filter(|path| plain_path(path))
        .and_then(Path::to_str)
        .unwrap_or_default()
        .to_owned();
    let record = Record::made(
        given.origin,
        bytes,
        read.at,
        Seen {
            external: capture.external,
            file,
            read_as: capture.read_as,
            extractor: capture.extractor.clone(),
            title: advice.title.as_ref().map(|(line, _)| *line),
        },
    );
    let Some(record) = record.text() else {
        return Err(cannot_hold(&folder, "its record is no record"));
    };
    if record.len() as u64 > settings.pages.size.value {
        return Err(cannot_hold(
            &folder,
            &format!(
                "its record would be over pages.size ({})",
                keys::SIZE.shown(&settings.pages.size).to_bare()
            ),
        ));
    }
    held.publish(&stem, bytes, record.as_bytes())
        .map_err(|reason| cannot_hold(&folder, &reason))?;
    *published = Some(stem.clone());
    let path = folder.join(stem.capture_name());
    let mut diagnostics = Vec::new();
    diagnostics.extend(redirect_note(given.origin, redirected.as_deref()));
    if capture.columns_ignored {
        diagnostics.push(data(
            Mark::Warning,
            "--columns changed nothing: ",
            &given.origin.shown(),
            " is not a PDF",
        ));
    }
    diagnostics.extend(advice.warnings.iter().map(warning_of));
    let title = advice
        .title
        .as_ref()
        .map_or_else(|| "-".to_owned(), |(_, text)| text.clone());
    let lines = format!(
        "{}-{} of {}",
        advice.advised.0, advice.advised.1, advice.count
    );
    Ok(view::look_outcome(view::Look {
        path: path.display().to_string(),
        read_as: capture.read_as.word().to_owned(),
        title,
        lines,
    })
    .with_diagnostics(diagnostics))
}

fn sweep_after(
    settings: &Settings,
    handed: &super::Handed<'_>,
    source: &Source<'_>,
    spare: Option<&Stem>,
) {
    let layout = settings.layout();
    if Store::check(&layout).is_err() {
        return;
    }
    let Ok(Some(state)) = Store::state_folder(&layout, false) else {
        return;
    };
    let given = match source {
        Source::File(target) => {
            Some(fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf()))
        }
        Source::Url(_) => None,
    };
    if let Some(held) = Looks::existing(&state, &settings.config.value, given.as_deref()) {
        held.sweep(
            &*handed.page.clock,
            settings.remember_look_old_after.value,
            settings.pages.size.value,
            spare,
        );
    }
}

pub enum Judged {
    Page(Origin),
    Lines(Ranges),
}

pub struct Form<'a> {
    pub url: Option<&'a std::ffi::OsStr>,
    pub url_target: bool,
    pub lines: Option<&'a str>,
    pub columns: bool,
    pub origin: Option<&'a str>,
    pub page_kind: &'a str,
    pub kind: bool,
    pub follow: bool,
    pub look: bool,
    pub title: Option<&'a str>,
    pub tag: bool,
}

pub fn judge(root: &Command, form: &Form<'_>) -> Result<Judged, Failure> {
    if let Some(value) = form.lines {
        return lines_form(root, form, value).map(Judged::Lines);
    }
    let utf8 = || {
        usage(
            root,
            "arguments must be valid UTF-8".to_owned(),
            Some("remember"),
        )
    };
    if form.url.is_some() && form.origin.is_some() {
        return Err(usage(
            root,
            "--origin does not stand with a URL: the URL is the origin".to_owned(),
            Some("remember"),
        ));
    }
    if form.kind {
        return Err(usage(
            root,
            format!(
                "--kind does not stand with a page: a page is kept as {}",
                form.page_kind
            ),
            Some("remember"),
        ));
    }
    if form.follow {
        return Err(usage(
            root,
            "--follow does not stand with a page: a follow is a file or folder".to_owned(),
            Some("remember"),
        ));
    }
    if form.look
        && let Some(option) = [("--title", form.title.is_some()), ("--tag", form.tag)]
            .into_iter()
            .find_map(|(option, given)| given.then_some(option))
    {
        return Err(usage(
            root,
            format!("{option} does not stand with --look: a look keeps nothing"),
            Some("remember"),
        ));
    }
    let origin = match (form.url, form.origin) {
        (Some(url), _) => {
            let url = url.to_str().ok_or_else(utf8)?;
            parsed(root, url, Origin::url(url))?
        }
        (None, Some(text)) => origin(root, text)?,
        (None, None) => {
            return Err(usage(
                root,
                "a page needs an origin".to_owned(),
                Some("remember"),
            ));
        }
    };
    if let Some(title) = form.title {
        title_ok(root, title)?;
    }
    Ok(Judged::Page(origin))
}

pub struct Lines<'a> {
    pub capture: &'a Path,
    pub ranges: &'a Ranges,
    pub title: Option<&'a str>,
    pub tags: &'a Tagging,
}

fn lines_form(root: &Command, form: &Form<'_>, value: &str) -> Result<Ranges, Failure> {
    if form.url_target {
        return Err(usage(
            root,
            "--lines keeps lines of a capture a look printed, not of a URL: look first, then name the path the look prints".to_owned(),
            Some("remember"),
        ));
    }
    if let Some(option) = [
        ("--kind", form.kind),
        ("--follow", form.follow),
        ("--origin", form.origin.is_some()),
        ("--look", form.look),
        ("--columns", form.columns),
    ]
    .into_iter()
    .find_map(|(option, given)| given.then_some(option))
    {
        return Err(usage(
            root,
            format!(
                "{option} does not stand with --lines: --lines takes the capture a look printed, alone, which holds what the look read"
            ),
            Some("remember"),
        ));
    }
    let Some(ranges) = Ranges::parse(value) else {
        return Err(usage_misuse(
            root,
            &Misuse::quoting(
                format!("--lines '{value}' is not ascending line ranges from 1, as 2-70,83-87"),
                &[value],
            ),
            Some("remember"),
        ));
    };
    if let Some(title) = form.title {
        title_ok(root, title)?;
    }
    Ok(ranges)
}

fn said(messages: Vec<Message>) -> Outcome {
    Outcome::new(String::new())
        .with_diagnostics(messages)
        .with_exit(Exit::Refused)
}

fn again(record: &Record) -> Option<String> {
    let origin = Origin::from_label(&record.label)?.shown();
    let columns = if bilbo_pages::capture::read_by_columns(record.read_as, &record.extractor) {
        " --columns"
    } else {
        ""
    };
    let (value, tail) = if record.external {
        if record.file.is_empty() || !renders_as_written(&record.file) {
            return None;
        }
        (
            record.file.as_str(),
            format!(" --origin {} --look{columns}", shell_word(&origin)),
        )
    } else {
        (origin.as_str(), format!(" --look{columns}"))
    };
    renders_as_written(&origin).then(|| format!("bilbo remember {}{tail}", shell_word(value)))
}

fn old_after(settings: &Settings) -> String {
    LOOK_OLD_AFTER
        .shown(&settings.remember_look_old_after)
        .to_bare()
}

fn with_again(first: &[Piece<'_>], record: &Record) -> Message {
    let command = again(record);
    let mut pieces = first.to_vec();
    match &command {
        Some(command) => {
            pieces.push(Piece::Words("; "));
            pieces.push(Piece::Command(command));
            pieces.push(Piece::Words(" looks again"));
        }
        None => pieces.push(Piece::Words("; look again")),
    }
    Message::escaped_of(Mark::Error, &pieces)
}

fn row_one(path: &Path) -> Outcome {
    said(vec![Message::escaped_of(
        Mark::Error,
        &[
            Piece::Data(&path.display().to_string()),
            Piece::Words(" is no capture of a look: --lines takes the path a look printed"),
        ],
    )])
}

pub fn row_of(
    found: Found,
    path: &Path,
    value: &str,
    size: &str,
) -> Result<Box<Capture>, Vec<Message>> {
    let shown = path.display().to_string();
    let record_path = Stem::of_path(path)
        .map_or_else(
            || path.to_owned(),
            |(stem, _)| path.with_file_name(stem.record_name()),
        )
        .display()
        .to_string();
    let error = |pieces: &[Piece<'_>]| vec![Message::escaped_of(Mark::Error, pieces)];
    match found {
        Found::Held(held) => Ok(held),
        Found::Config(path) => Err(error(&[
            Piece::Data(&path.display().to_string()),
            Piece::Words(" is the config file"),
        ])),
        Found::Nothing => Err(error(&[
            Piece::Words("no look holds "),
            Piece::Data(&shown),
            Piece::Words(&format!(
                ": its lines were kept already, or its look is older than remember.look.old_after ({value}); look again and choose the lines again"
            )),
        ])),
        Found::Private(words) => Err(error(&[Piece::Data(&words), Piece::Words("; look again")])),
        Found::NoRecord => Err(error(&[
            Piece::Words("no record holds "),
            Piece::Data(&shown),
            Piece::Words(
                ": its look did not finish; look again, and when the look prints this path the lines stand",
            ),
        ])),
        Found::NotARecord | Found::NotAHeading => Err(error(&[
            Piece::Data(&record_path),
            Piece::Words(" is no record of a look; look again"),
        ])),
        Found::Old(record) => Err(vec![with_again(
            &[
                Piece::Words("the look of "),
                Piece::Data(
                    &Origin::from_label(&record.label).map_or_else(String::new, |o| o.shown()),
                ),
                Piece::Words(&format!(" is older than remember.look.old_after ({value})")),
            ],
            &record,
        )]),
        Found::Gone(record) => Err(vec![with_again(
            &[
                Piece::Words("the capture "),
                Piece::Data(&shown),
                Piece::Words(" is gone"),
            ],
            &record,
        )]),
        Found::Big => Err(error(&[
            Piece::Words("the capture "),
            Piece::Data(&shown),
            Piece::Words(&format!(" is over pages.size ({size})")),
        ])),
        Found::Altered(record) => Err(vec![with_again(
            &[
                Piece::Words("the text at "),
                Piece::Data(&shown),
                Piece::Words(" is not the text the look wrote"),
            ],
            &record,
        )]),
    }
}

enum Table {
    Said(Outcome),
    Passed(Box<(Looks, Capture)>),
}

fn resolved_as_far_as_it_goes(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut at = if path.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        path.to_owned()
    };
    loop {
        if let Ok(real) = fs::canonicalize(&at) {
            return rest
                .iter()
                .rev()
                .fold(real, |folder, name| folder.join(name));
        }
        let (Some(name), Some(parent)) = (at.file_name(), at.parent()) else {
            return path.to_owned();
        };
        rest.push(name.to_owned());
        at = if parent.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            parent.to_owned()
        };
    }
}

fn said_row(found: Found, path: &Path, settings: &Settings) -> Outcome {
    let Err(messages) = row_of(
        found,
        path,
        &old_after(settings),
        &keys::SIZE.shown(&settings.pages.size).to_bare(),
    ) else {
        return said(Vec::new());
    };
    said(messages)
}

fn table(settings: &Settings, handed: &super::Handed<'_>, target: &Path) -> Result<Table, Failure> {
    let first = || Ok(Table::Said(row_one(target)));
    let Some((stem, bilbo_pages::held::Held::Capture)) = Stem::of_path(target) else {
        return first();
    };
    let layout = settings.layout();
    Store::check(&layout)?;
    let folder = Looks::path(&layout.state);
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    if resolved_as_far_as_it_goes(parent) != resolved_as_far_as_it_goes(&folder) {
        return first();
    }
    let nothing = || Ok(Table::Said(said_row(Found::Nothing, target, settings)));
    let Some(state) = Store::state_folder(&layout, false)? else {
        return nothing();
    };
    let held = match Looks::held(&state, &settings.config.value, None) {
        Ok(Some(held)) => held,
        Ok(None) => return nothing(),
        Err(reason) => return Err(cannot_read(&folder, &reason)),
    };
    let judged = held
        .inspect(
            &stem,
            &*handed.page.clock,
            settings.remember_look_old_after.value,
            settings.pages.size.value,
        )
        .map_err(|reason| cannot_read(&folder, &reason))?;
    let mut not_removed = judged.not_removed;
    match row_of(
        judged.found,
        target,
        &old_after(settings),
        &keys::SIZE.shown(&settings.pages.size).to_bare(),
    ) {
        Ok(capture) => Ok(Table::Passed(Box::new((held, *capture)))),
        Err(mut messages) => {
            messages.extend(
                not_removed
                    .drain(..)
                    .map(|(path, reason)| not_removed_message(&Unremoved::File { path, reason })),
            );
            Ok(Table::Said(said(messages)))
        }
    }
}

fn cannot_read(folder: &Path, reason: &str) -> Failure {
    refused(&format!(
        "cannot read the look in {}: {reason}",
        folder.display()
    ))
}

pub fn bare(path: &str, option: Option<&str>, count: usize) -> Message {
    match option {
        Some(option) => data(
            Mark::Error,
            "",
            path,
            &format!(
                " is a capture a look holds, and its origin was given at the look: leave {option} out and give --lines"
            ),
        ),
        None => data(
            Mark::Error,
            "",
            path,
            &format!(
                " is a capture a look holds: --lines <ranges> keeps its lines, and --lines 1-{count} keeps it whole"
            ),
        ),
    }
}

pub fn held_target(
    settings: &Settings,
    handed: &super::Handed<'_>,
    target: &Path,
    option: Option<&str>,
) -> Option<Result<Outcome, Failure>> {
    let layout = settings.layout();
    let state = Store::state_folder(&layout, false).ok()??;
    let folder = fs::canonicalize(Looks::path(state.path())).ok()?;
    let own = fs::canonicalize(target).ok().or_else(|| {
        let parent = fs::canonicalize(target.parent()?).ok()?;
        Some(parent.join(target.file_name()?))
    });
    let named = target
        .parent()
        .map(|parent| {
            if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            }
        })
        .and_then(|parent| fs::canonicalize(parent).ok());
    let held = own
        .as_deref()
        .is_some_and(|own| own == folder || own.parent() == Some(folder.as_path()))
        || named.as_deref() == Some(folder.as_path());
    if !held {
        return None;
    }
    let result = match table(settings, handed, target) {
        Err(failure) => Err(failure),
        Ok(Table::Said(outcome)) => Ok(outcome),
        Ok(Table::Passed(passed)) => {
            let (_, capture) = *passed;
            let count = lines::each(&capture.text).count();
            Ok(said(vec![bare(
                &target.display().to_string(),
                option,
                count,
            )]))
        }
    };
    let named = Stem::of_path(target).map(|(stem, _)| stem);
    sweep_after(settings, handed, &Source::File(target), named.as_ref());
    Some(result)
}

pub fn keep_lines(
    given: &Lines<'_>,
    handed: &super::Handed<'_>,
    env: &mut Env,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
) -> Result<Outcome, Failure> {
    let result = kept_lines(given, handed, env, settings, round, indexing);
    let named = Stem::of_path(given.capture).map(|(stem, _)| stem);
    sweep_after(
        settings,
        handed,
        &Source::File(given.capture),
        named.as_ref(),
    );
    result
}

fn kept_lines(
    given: &Lines<'_>,
    handed: &super::Handed<'_>,
    env: &mut Env,
    settings: &Settings,
    round: &Round<'_>,
    indexing: &Indexing<'_>,
) -> Result<Outcome, Failure> {
    let (held, capture) = match table(settings, handed, given.capture)? {
        Table::Said(outcome) => return Ok(outcome),
        Table::Passed(passed) => *passed,
    };
    let record = &capture.record;
    let origin = Origin::from_label(&record.label)
        .ok_or_else(|| Failure::Config("a held record names no origin".to_owned()))?;
    let heading = record.title.and_then(|line| {
        lines::each(&capture.text)
            .nth(line - 1)
            .and_then(lines::title)
            .map(|words| (line, words))
    });
    let title = match (given.title, &heading) {
        (Some(title), _) => Title::Given(title),
        (None, Some((line, words))) => Title::Line(*line, words),
        (None, None) => Title::Absent,
    };
    let made = match source::make(&source::Request {
        capture: &capture.text,
        ranges: Some(given.ranges),
        title,
        origin: &origin,
    }) {
        Ok(made) => made,
        Err(Cut::PastEnd { last, count: n }) => {
            return Ok(said(vec![Message::error(format!(
                "--lines goes to line {last}: the capture holds {}",
                count(n as u64, "line", "lines")
            ))]));
        }
        Err(Cut::NoText) => {
            return Ok(nothing_kept(
                &origin,
                &Why::Words("the kept lines hold no text".to_owned()),
            ));
        }
    };
    let size = settings.pages.size.value;
    let removing = || {
        held.finish(&capture, size)
            .into_iter()
            .map(|unremoved| not_removed_message(&unremoved))
            .collect()
    };
    let extractor = (!record.extractor.is_empty()).then_some(record.extractor.as_str());
    store_keep(
        Keeping {
            origin: &origin,
            made: &made,
            external: record.external,
            extractor,
            at: record.looked_at(),
            tags: given.tags,
            diagnostics: Vec::new(),
            after: &removing,
        },
        handed,
        env,
        settings,
        round,
        indexing,
    )
}

#[cfg(test)]
mod tests {
    use bilbo_pages::extract::Failure as Program;
    use bilbo_pages::origin::Origin;

    use super::{Why, failure_message, judged_path, refusal, warning_of};
    use crate::console::view::View;
    use crate::remember::disk::Disk;
    use crate::remember::follows::Round;
    use bilbo_entries::exclude::{Rule, Rules};
    use bilbo_pages::suggest::Warning;

    #[test]
    fn a_page_is_read_from_the_path_the_rules_judged() {
        let dir = std::env::temp_dir().join(format!("bilbo-page-judged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let page = dir.join("page.html");
        std::fs::write(&page, "<p>text</p>").expect("a page");
        let link = dir.join("link.html");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&page, &link).expect("a link");
        let rules = Rules::new(&[Rule::Path(dir.join("private"))], &Disk);
        let round = Round {
            follows: &[],
            kinds: &[],
            rules: &rules,
            labelled: &crate::labelled,
            files: &Disk,
            defaults: false,
        };

        let judged = judged_path(&round, &link).ok();

        assert_eq!(judged, std::fs::canonicalize(&page).ok());
    }

    #[test]
    fn an_origin_and_a_programs_name_are_never_broken_by_a_wrap() {
        let origin = Origin::document("Soil in raised beds").expect("an origin");
        let shown = origin.shown();
        let narrow = View {
            paint: false,
            columns: 40,
            ..View::HUMAN
        };
        let failures = [
            Program::NotStarted("no such file or folder".to_owned()),
            Program::System("broken".to_owned()),
            Program::OverLimit,
            Program::TimedOut,
            Program::Signal,
            Program::Exited(1),
        ];
        for name in ["poppler text extraction reader", "pdf reader"] {
            let mut messages: Vec<_> = failures
                .iter()
                .map(|failure| failure_message(&shown, name, failure, "16 MiB", "1m"))
                .collect();
            messages.push(refusal(&origin, &Why::NoPdfText(name.to_owned())));
            assert_eq!(messages.len(), 7);
            for message in &messages {
                let drawn = message.lines(&narrow);
                assert!(drawn.iter().any(|line| line.contains(&shown)), "{drawn:?}");
                assert!(drawn.iter().any(|line| line.contains(name)), "{drawn:?}");
                assert!(drawn.len() > 1, "{drawn:?}");
                let data: Vec<&str> = message
                    .runs
                    .iter()
                    .filter(|run| run.kind == crate::console::message::Kind::Data)
                    .map(|run| &message.text[run.start..run.end])
                    .collect();
                assert!(data.contains(&shown.as_str()), "{data:?}");
                assert!(data.contains(&name), "{data:?}");
            }
            let plain: Vec<String> = messages
                .iter()
                .flat_map(|message| message.lines(&View::PLAIN))
                .collect();
            let it = format!("bilbo: cannot read doc:Soil in raised beds: it is a PDF and {name}");
            assert_eq!(
                plain,
                [
                    format!(
                        "{it} could not be started: no such file or folder; pages.pdf.program names the program"
                    ),
                    format!("{it} could not be run to its end: broken"),
                    format!("{it} printed more than pages.size (16 MiB)"),
                    format!("{it} did not finish within 1m"),
                    format!("{it} was ended by a signal"),
                    format!("{it} exited with code 1"),
                    format!("bilbo: refused doc:Soil in raised beds: {name} found no text in it"),
                ]
            );
        }
    }

    #[test]
    fn both_paths_of_a_removal_that_could_not_lock_are_data_pieces() {
        use std::path::PathBuf;

        use super::{Unremoved, not_removed_message};
        use crate::console::private;

        let narrow = View {
            paint: false,
            columns: 40,
            home: Some("/home/me"),
            ..View::HUMAN
        };
        let record = PathBuf::from("/home/me/state/bilbo/.looks/a-b.look");
        let lock = PathBuf::from("/home/me/state/bilbo/.looks/.lock");
        let refusal = private::refused(&lock);
        let (path, words) = private::refusal_parts(&refusal).expect("a refusal");
        assert_eq!(PathBuf::from(path), lock);
        for why in [
            words.to_owned(),
            "is the config file".to_owned(),
            "could not be locked: busy".to_owned(),
        ] {
            let message = not_removed_message(&Unremoved::Locked {
                record: record.clone(),
                lock: lock.clone(),
                why: why.clone(),
            });
            let data: Vec<&str> = message
                .runs
                .iter()
                .filter(|run| run.kind == crate::console::message::Kind::Data)
                .map(|run| &message.text[run.start..run.end])
                .collect();
            assert_eq!(
                data,
                [record.to_str().unwrap_or(""), lock.to_str().unwrap_or("")]
            );
            let drawn = message.lines(&narrow);
            for piece in data {
                assert!(drawn.iter().any(|line| line.contains(piece)), "{drawn:?}");
            }
            assert!(!drawn.iter().any(|line| line.contains('~')), "{drawn:?}");
            assert_eq!(
                message.lines(&View::PLAIN),
                [format!(
                    "bilbo: could not remove {}: {} {why}",
                    record.display(),
                    lock.display()
                )]
            );
        }
    }

    #[test]
    fn a_store_that_fails_at_or_after_a_pages_capture_says_what_may_be_kept() {
        use bilbo_entries::remember::{Error, MadeAnswer};
        use bilbo_store::entries::StoreError;
        use bilbo_store::id::Id;

        use super::answered;
        use crate::console::closing::Closing;

        const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE";
        let id = || Id::parse(ID).expect("an id");
        let origin = Origin::parse("https://example.org/a").expect("a URL");
        let store = || StoreError::Missing("no store".to_owned());
        let at = answered(
            MadeAnswer::AtCapture {
                id: id(),
                error: store(),
            },
            &origin,
            &[],
            Closing::default(),
            Vec::new(),
        )
        .expect_err("a failure");
        assert_eq!(
            at.stderr_lines(&View::PLAIN),
            [format!(
                "bilbo: no store; the page may have been kept as {ID}"
            )]
        );
        assert_eq!(at.exit_code(), 1);
        let tags = answered(
            MadeAnswer::AtTags {
                id: id(),
                error: Error::Store(store()),
            },
            &origin,
            &[],
            Closing::default(),
            Vec::new(),
        )
        .expect_err("a failure");
        assert_eq!(
            tags.stderr_lines(&View::PLAIN),
            [format!(
                "bilbo: no store; the page was kept as {ID}, and its tags may not have been declared"
            )]
        );
        assert_eq!(tags.exit_code(), 1);
    }

    #[test]
    fn an_errors_words_are_a_data_piece_of_the_fetchs_line() {
        use super::fault_failure;
        use bilbo_pages::fetch::Fault;
        let origin = Origin::parse("https://example.org/a").expect("a URL");
        let narrow = View {
            paint: false,
            columns: 40,
            home: Some("/home/me"),
            ..View::HUMAN
        };
        let words = "cannot trust /home/me/keys\u{7} a b";
        for (fault, lead) in [
            (
                Fault::Secure(words.to_owned()),
                "the secure connection failed: ",
            ),
            (
                Fault::Connection(Some(words.to_owned())),
                "the connection failed: ",
            ),
            (Fault::BrokeOff(words.to_owned()), "the answer broke off: "),
        ] {
            let failure = fault_failure(&origin, &fault, "1m");
            let lines = failure.stderr_lines(&narrow);
            assert!(lines.len() > 1, "{lines:?}");
            for line in &lines {
                assert!(
                    line.chars().count() <= 40 || !line.trim().contains(' '),
                    "{line:?}"
                );
            }
            let drawn = lines.join("\n");
            assert!(drawn.contains("/home/me/keys"), "{drawn}");
            assert!(!drawn.contains('~'), "{drawn}");
            assert!(
                drawn.contains("\\u{7}") && !drawn.contains('\u{7}'),
                "{drawn}"
            );
            assert_eq!(
                failure.stderr_lines(&View::PLAIN),
                [format!(
                    "bilbo: cannot fetch https://example.org/a: {lead}cannot trust /home/me/keys\\u{{7}} a b"
                )]
            );
        }
    }

    #[test]
    fn a_warnings_counts_are_grouped_and_its_lines_are_bare() {
        let said = |warning: Warning| warning_of(&warning).lines(&View::PLAIN);
        assert_eq!(
            said(Warning::Columns {
                gap: 4,
                gapped: 1000,
                texted: 1000
            }),
            [
                "bilbo: columns suspect: a gap of 4 spaces or more inside 1,000 of 1,000 lines; --columns reads a PDF column after column"
            ]
        );
        assert_eq!(
            said(Warning::Navigation {
                first: 3,
                last: 1202,
                count: 1200
            }),
            ["bilbo: navigation suspect: lines 3-1202, 1,200 lines of links only"]
        );
        assert_eq!(
            said(Warning::HeadingsLost { more: 1200 }),
            ["bilbo: heading lost: 1,200 more"]
        );
        assert_eq!(
            said(Warning::UnclosedFence { line: 1200 }),
            ["bilbo: unclosed fence: the code fence on line 1200 is never closed"]
        );
    }
}
