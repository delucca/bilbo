pub mod view;

use std::time::Duration;

use bilbo_entries::forget::{self, Error as ForgetError, Labelled, Request};
use bilbo_entries::read;
use bilbo_entries::read::refs::{Locator, Ref};
use bilbo_entries::reader::Reader;
use bilbo_store::segments::{Holding, Options, Store};
use clap::Command;
use clap::builder::NonEmptyStringValueParser;

use crate::console::args::{Misuse, usage_misuse, usage_said};
use crate::console::closing::Closing;
use crate::console::env::Env;
use crate::console::message::{Message, NOTHING_KEPT, ambiguous, notice_message, sanitize};
use crate::console::outcome::{Exit, Failure, Outcome};
use crate::console::settings::Settings;
use crate::console::theme::Mark;

const SUMMARY: &str = "Take entries out of recall; what they held stays readable";
const ABOUT: &str = "bilbo forget: take entries out of recall; what they held stays readable.";
const USAGE: &str = "bilbo forget <ref>...";

#[derive(Debug, clap::Args)]
#[command(about = SUMMARY, before_help = ABOUT, override_usage = USAGE, after_help = PAGE)]
pub struct Args {
    #[arg(value_name = "ref", value_parser = NonEmptyStringValueParser::new())]
    pub refs: Vec<String>,
}

const PAGE: &str = "\
An entry gives up its capture label, so its path can be kept again. What
belongs to it goes with it: its subagents, its notes and its summary.

Output:
  forgotten <n>, belonging <n>, unchanged <n>

Exit:
  0  success, also when every entry named was forgotten already
  1  a ref that names no entry, a store or index failure
  2  usage or config error, or a ref that names several entries

Examples:
  bilbo forget 2T6W9YB0DE

Docs: https://github.com/delucca/bilbo/wiki/Commands#forget";

pub type Finish<'a> = dyn Fn(Store, &mut dyn FnMut(&Message)) -> Closing + 'a;

fn request(args: &Args, listed: usize) -> Result<Request, Misuse> {
    if args.refs.is_empty() {
        return Err(Misuse::new("missing <ref>"));
    }
    let mut targets = Vec::new();
    for text in &args.refs {
        let parsed = Ref::parse(text).map_err(|malformed| Misuse::new(malformed.to_string()))?;
        if parsed.locator != Locator::default() {
            return Err(Misuse::quoting(
                format!("'{text}' names records; an entry is forgotten whole"),
                &[text],
            ));
        }
        targets.push(parsed.target);
    }
    Ok(Request { targets, listed })
}

fn refused(root: &Command, error: &ForgetError, holding: Holding) -> Failure {
    match error {
        ForgetError::Ref(error @ read::Error::Ambiguous { .. }) => ambiguous(error, Mark::Error)
            .map_or_else(
                || Failure::Refused(sanitize(&error.to_string())),
                |said| usage_said(root, &said, Some("forget")),
            ),
        ForgetError::Ref(error @ read::Error::NoEntry(_)) if holding == Holding::Nothing => {
            Failure::Refused(sanitize(&format!("{error}: {NOTHING_KEPT}")))
        }
        ForgetError::Store { error, .. } => Failure::from(error),
        ForgetError::Ref(_) | ForgetError::NoLabel(_) | ForgetError::NotEmptied { .. } => {
            Failure::Refused(sanitize(&error.to_string()))
        }
    }
}

pub fn writer_options(settings: &Settings) -> Options {
    settings.store.options()
}

pub fn ended(root: &Command, error: ForgetError) -> Result<Outcome, Failure> {
    let failure = refused(root, &error, Holding::Unknown);
    match error {
        ForgetError::NotEmptied { named, .. } | ForgetError::Store { named, .. }
            if !named.is_empty() =>
        {
            Ok(Outcome::stopped(vec![view::stopped(&named)], &failure, ""))
        }
        _ => Err(failure),
    }
}

pub fn run(
    root: &Command,
    args: &Args,
    env: &mut Env,
    settings: &Settings,
    readers: &[Box<dyn Reader>],
    finish: &Finish<'_>,
    labelled: &Labelled<'_>,
) -> Result<Outcome, Failure> {
    let request = request(args, settings.read_matches_listed.value)
        .map_err(|misuse| usage_misuse(root, &misuse, Some("forget")))?;
    let layout = settings.layout();
    let waiting = Options {
        wait: Duration::MAX,
        ..settings.store.options()
    };
    let notice = &mut env.notice;
    let mut probe =
        Store::open_read_only(&layout, waiting, &mut |said| notice(&notice_message(&said)))?;
    if let Err(error) = forget::resolve(&request, &probe) {
        let error = ForgetError::from(error);
        let holding = if matches!(error, ForgetError::Ref(read::Error::NoEntry(_))) {
            probe.holding()
        } else {
            Holding::Unknown
        };
        return Err(refused(root, &error, holding));
    }
    drop(probe);
    Store::check(&layout)?;
    let notice = &mut env.notice;
    let mut store = Store::open(&layout, writer_options(settings), &mut |said| {
        notice(&notice_message(&said));
    })?;
    let output = match forget::forget(&request, labelled, &mut store) {
        Ok(output) => output,
        Err(error) => {
            store.release();
            return ended(root, error);
        }
    };
    let closed = finish(store, &mut *env.notice);
    let reads = |kind: &str| readers.iter().any(|reader| reader.kind() == kind);
    Ok(outcome(output, closed, &reads))
}

pub fn outcome(output: forget::Output, closed: Closing, reads: &dyn Fn(&str) -> bool) -> Outcome {
    let trouble = closed.failed || closed.refused;
    let mut diagnostics = if closed.failed {
        Vec::new()
    } else {
        view::lines(&output, reads)
    };
    let person = closed.person;
    diagnostics.extend(closed.messages);
    let counts = view::counts(&output);
    Outcome::new(counts)
        .with_human(move |view| view::human(&output, trouble, view))
        .with_person_diagnostics(person)
        .with_diagnostics(diagnostics)
        .with_exit(if trouble {
            Exit::Refused
        } else {
            Exit::Success
        })
}

#[cfg(test)]
mod tests {
    use bilbo_entries::forget::{Gone, Named, Output};
    use bilbo_store::entries::Generation;
    use bilbo_store::id::Id;
    use bilbo_store::labels::CaptureLabel;

    use super::{Args, outcome, request};
    use crate::console::closing::Closing;
    use crate::console::message::Message;
    use crate::console::view::View;

    fn done() -> Output {
        let gone = |forgot| Gone {
            id: Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DB").expect("an id"),
            forgot,
            held: Some(Generation(1)),
            kind: "markdown".to_owned(),
            had: CaptureLabel::new("file:/n/a.md".to_owned()).expect("a label"),
        };
        Output {
            named: vec![Named {
                gone: gone(true),
                with: Vec::new(),
            }],
        }
    }

    #[test]
    fn what_was_left_of_counts_the_entries_whose_belonging_went() {
        let held = |id: &str, forgot: bool, kind: &str| Gone {
            id: Id::parse(id).expect("an id"),
            forgot,
            held: Some(Generation(1)),
            kind: kind.to_owned(),
            had: CaptureLabel::new("file:/n/a.md".to_owned()).expect("a label"),
        };
        let a = "01JC5Q3V7XKM4P8R2T6W9YB0DA";
        let b = "01JC5Q3V7XKM4P8R2T6W9YB0DB";
        let c = "01JC5Q3V7XKM4P8R2T6W9YB0DC";
        let d = "01JC5Q3V7XKM4P8R2T6W9YB0DD";
        let output = Output {
            named: vec![
                Named {
                    gone: held(a, false, "session"),
                    with: vec![held(c, true, "session"), held(d, true, "session")],
                },
                Named {
                    gone: held(b, false, "session"),
                    with: Vec::new(),
                },
            ],
        };
        let said = outcome(output, Closing::default(), &|_| true);
        let shown = said.stdout(&View::HUMAN);
        assert_eq!(
            shown,
            "\x1b[32m◆\x1b[39m  forgot what was left of 1 entry\n   \x1b[2m2 belonging, 2 unchanged\x1b[22m\n"
        );
        assert_eq!(
            said.stdout(&View::PLAIN),
            "forgotten 0, belonging 2, unchanged 2\n"
        );
    }

    #[test]
    fn each_headline_turns_to_trouble_with_a_close_refused_or_failed() {
        let gone = |id: &str, forgot: bool| Gone {
            id: Id::parse(id).expect("an id"),
            forgot,
            held: Some(Generation(1)),
            kind: "session".to_owned(),
            had: CaptureLabel::new("file:/n/a.md".to_owned()).expect("a label"),
        };
        let a = "01JC5Q3V7XKM4P8R2T6W9YB0DA";
        let b = "01JC5Q3V7XKM4P8R2T6W9YB0DB";
        let outputs = [
            (
                Output {
                    named: vec![Named {
                        gone: gone(a, true),
                        with: Vec::new(),
                    }],
                },
                "forgot 1 entry",
            ),
            (
                Output {
                    named: vec![Named {
                        gone: gone(a, false),
                        with: vec![gone(b, true)],
                    }],
                },
                "forgot what was left of 1 entry",
            ),
            (
                Output {
                    named: vec![Named {
                        gone: gone(a, false),
                        with: Vec::new(),
                    }],
                },
                "nothing new to forget",
            ),
        ];
        for (output, words) in outputs {
            let closings = |refused: bool| Closing {
                failed: !refused,
                refused,
                ..Closing::default()
            };
            for refused in [false, true] {
                let said = outcome(
                    Output {
                        named: output.named.clone(),
                    },
                    closings(refused),
                    &|_| true,
                );
                assert_eq!(said.exit_code(), 1, "{words}");
                assert_eq!(
                    said.stdout(&View::HUMAN).lines().next(),
                    Some(format!("\x1b[33m▲\x1b[39m  {words}").as_str()),
                    "{words}, refused {refused}"
                );
            }
        }
    }

    #[test]
    fn a_close_refused_or_failed_turns_the_first_line_to_trouble() {
        let reads = |_: &str| true;
        let first = |closed: Closing| {
            let said = outcome(done(), closed, &reads);
            (said.exit_code(), said.stdout(&View::HUMAN))
        };
        assert_eq!(
            first(Closing::default()),
            (0, "\x1b[32m◆\x1b[39m  forgot 1 entry\n".to_owned())
        );
        for closed in [
            Closing {
                refused: true,
                ..Closing::default()
            },
            Closing {
                failed: true,
                messages: vec![Message::error("the store failed")],
                ..Closing::default()
            },
        ] {
            assert_eq!(
                first(closed),
                (1, "\x1b[33m▲\x1b[39m  forgot 1 entry\n".to_owned())
            );
        }
        let failed = outcome(
            done(),
            Closing {
                failed: true,
                ..Closing::default()
            },
            &reads,
        );
        assert!(failed.stderr_lines(&View::PLAIN).is_empty());
        assert_eq!(
            failed.stdout(&View::PLAIN),
            "forgotten 1, belonging 0, unchanged 0\n"
        );
    }

    fn reason(refs: &[&str]) -> String {
        let args = Args {
            refs: refs.iter().map(|text| (*text).to_owned()).collect(),
        };
        request(&args, 5).expect_err("a misuse").reason
    }

    #[test]
    fn each_misuse_of_forget_has_its_sentence() {
        let id = "01JC5Q3V7XKM4P8R2T6W9YB0DB";
        assert_eq!(reason(&[]), "missing <ref>");
        assert_eq!(
            reason(&[&format!("{id}#r1")]),
            format!("'{id}#r1' names records; an entry is forgotten whole")
        );
        assert_eq!(
            reason(&[&format!("{id}#g1")]),
            format!("'{id}#g1' names records; an entry is forgotten whole")
        );
        assert_eq!(
            reason(&[id, "not an id"]),
            "'not an id' is not an entry id, its last 10 characters, a session id or 8 or more characters of one"
        );
    }
}
