use std::ffi::OsString;

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{ArgMatches, Command, FromArgMatches};

use crate::console::message::{Kind, Message, Piece, Run, sanitize};
use crate::console::outcome::Failure;
use crate::console::theme::Mark;

#[derive(Debug)]
pub enum Parsed {
    Help(Vec<OsString>),
    Version,
    Matches(ArgMatches),
}

pub fn verbs(root: &Command) -> Vec<String> {
    root.get_subcommands()
        .map(|verb| verb.get_name().to_owned())
        .collect()
}

pub fn with_verbs(root: &Command, reason: &str) -> String {
    format!("{reason}; the verbs are {}", verbs(root).join(", "))
}

pub fn typed<T: FromArgMatches>(root: &Command, matches: &ArgMatches) -> Result<T, Failure> {
    T::from_arg_matches(matches)
        .map_err(|error| usage_said(root, &reason_said(root, &error, false), None))
}

pub fn parse(root: &Command, args: &[OsString]) -> Result<Parsed, Failure> {
    if args.get(1).is_some_and(|arg| arg == "help") {
        return Ok(Parsed::Help(args[2..].to_vec()));
    }
    let named = args
        .get(1)
        .and_then(|arg| arg.to_str())
        .filter(|arg| root.find_subcommand(arg).is_some());
    match root.clone().try_get_matches_from(args) {
        Ok(matches) => Ok(Parsed::Matches(matches)),
        Err(error) => match error.kind() {
            ErrorKind::DisplayHelp => Ok(Parsed::Help(
                named.map(OsString::from).into_iter().collect(),
            )),
            ErrorKind::DisplayVersion => Ok(Parsed::Version),
            _ => Err(usage_said(
                root,
                &reason_said(root, &error, named.is_some()),
                named,
            )),
        },
    }
}

pub fn usage(root: &Command, reason: String, verb: Option<&str>) -> Failure {
    let mut root = root.clone();
    root.build();
    let (usage, page) = match verb.and_then(|verb| root.find_subcommand_mut(verb)) {
        Some(command) => (
            usage_lines(command),
            format!("bilbo {} --help", command.get_name()),
        ),
        None => (Vec::new(), "bilbo --help".to_owned()),
    };
    Failure::Usage {
        reason,
        runs: Vec::new(),
        usage,
        page,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misuse {
    pub reason: String,
    pub data: Vec<String>,
}

impl Misuse {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            data: Vec::new(),
        }
    }

    pub fn message(&self) -> Message {
        let mut message = Message::error(self.reason.clone());
        message.runs = quoted_runs(&self.reason, &self.data);
        message
    }

    pub fn quoting(reason: impl Into<String>, values: &[&str]) -> Self {
        Self {
            reason: reason.into(),
            data: values.iter().map(|value| (*value).to_owned()).collect(),
        }
    }
}

pub fn quoted_runs(reason: &str, data: &[String]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut from = 0;
    for value in data {
        let quoted = format!("'{}'", sanitize(value));
        if let Some(at) = reason[from..].find(&quoted) {
            let start = from + at;
            runs.push(Run {
                start,
                end: start + quoted.len(),
                kind: Kind::Data,
            });
            from = start + quoted.len();
        }
    }
    runs
}

pub fn usage_misuse(root: &Command, misuse: &Misuse, verb: Option<&str>) -> Failure {
    let reason = sanitize(&misuse.reason);
    match usage(root, reason.clone(), verb) {
        Failure::Usage { usage, page, .. } => Failure::Usage {
            runs: quoted_runs(&reason, &misuse.data),
            reason,
            usage,
            page,
        },
        other => other,
    }
}

pub fn usage_said(root: &Command, said: &Message, verb: Option<&str>) -> Failure {
    match usage(root, said.text.clone(), verb) {
        Failure::Usage {
            reason,
            usage,
            page,
            ..
        } => Failure::Usage {
            reason,
            runs: said.runs.clone(),
            usage,
            page,
        },
        other => other,
    }
}

pub fn usage_lines(command: &mut Command) -> Vec<String> {
    let rendered = command.render_usage().to_string();
    let mut lines = rendered.lines();
    let first = lines
        .next()
        .unwrap_or_default()
        .replacen("Usage: ", "usage: ", 1);
    std::iter::once(first)
        .chain(
            lines
                .take_while(|line| line.starts_with("  "))
                .map(|line| format!("       {}", line.trim_start())),
        )
        .collect()
}

pub fn reason(root: &Command, error: &clap::Error, verb_named: bool) -> String {
    reason_said(root, error, verb_named).text
}

fn quoted_reason(head: &str, value: &str, tail: &str) -> Message {
    Message::made_of(
        Mark::Error,
        &[
            Piece::Words(head),
            Piece::Data(&format!("'{value}'")),
            Piece::Words(tail),
        ],
    )
}

fn verbs_tail(root: &Command) -> String {
    format!("; the verbs are {}", verbs(root).join(", "))
}

pub fn reason_said(root: &Command, error: &clap::Error, verb_named: bool) -> Message {
    let text = |kind: ContextKind| match error.get(kind) {
        Some(ContextValue::String(value)) => Some(sanitize(value)),
        _ => None,
    };
    let said = |text: String| Message::error(text);
    match error.kind() {
        ErrorKind::UnknownArgument => match text(ContextKind::InvalidArg) {
            Some(arg) if arg.starts_with('-') => quoted_reason("unknown option ", &arg, ""),
            Some(arg) if verb_named => quoted_reason("unexpected argument ", &arg, ""),
            Some(arg) => quoted_reason("unknown verb ", &arg, &verbs_tail(root)),
            None => said(bare(error)),
        },
        ErrorKind::InvalidSubcommand => text(ContextKind::InvalidSubcommand).map_or_else(
            || said(bare(error)),
            |name| quoted_reason("unknown verb ", &name, &verbs_tail(root)),
        ),
        ErrorKind::MissingSubcommand => said(with_verbs(root, "missing verb")),
        ErrorKind::MissingRequiredArgument => match error.get(ContextKind::InvalidArg) {
            Some(ContextValue::Strings(names)) if !names.is_empty() => {
                let names: Vec<String> = names.iter().map(|name| sanitize(name)).collect();
                said(format!("missing {}", list(&names)))
            }
            _ => said(bare(error)),
        },
        ErrorKind::InvalidValue
            if matches!(
                error.get(ContextKind::InvalidValue),
                Some(ContextValue::String(value)) if value.is_empty()
            ) =>
        {
            text(ContextKind::InvalidArg).map_or_else(
                || said(bare(error)),
                |arg| said(format!("{} needs a value", option_name(&arg))),
            )
        }
        ErrorKind::InvalidUtf8 => said("arguments must be valid UTF-8".to_owned()),
        _ => said(bare(error)),
    }
}

fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

fn option_name(arg: &str) -> &str {
    let words = || {
        arg.split_whitespace()
            .map(|word| word.trim_end_matches(','))
    };
    words()
        .find(|word| word.starts_with("--"))
        .or_else(|| words().next())
        .unwrap_or(arg)
}

fn bare(error: &clap::Error) -> String {
    let mut fresh = clap::Error::new(error.kind());
    for (kind, value) in error.context() {
        if !matches!(
            kind,
            ContextKind::Usage
                | ContextKind::Suggested
                | ContextKind::SuggestedArg
                | ContextKind::SuggestedCommand
                | ContextKind::SuggestedSubcommand
                | ContextKind::SuggestedValue
        ) {
            fresh.insert(kind, escaped(value));
        }
    }
    let rendered = fresh.render().to_string();
    let rendered = rendered.strip_prefix("error: ").unwrap_or(&rendered);
    let mut text = rendered.lines().next().unwrap_or_default().to_owned();
    if let (ErrorKind::ValueValidation, Some(source)) =
        (error.kind(), std::error::Error::source(error))
    {
        text = format!("{text}: {}", sanitize(&source.to_string()));
    }
    text
}

fn escaped(value: &ContextValue) -> ContextValue {
    match value {
        ContextValue::String(text) => ContextValue::String(sanitize(text)),
        ContextValue::Strings(texts) => {
            ContextValue::Strings(texts.iter().map(|text| sanitize(text)).collect())
        }
        ContextValue::StyledStr(text) => {
            ContextValue::StyledStr(sanitize(&text.to_string()).into())
        }
        ContextValue::StyledStrs(texts) => ContextValue::StyledStrs(
            texts
                .iter()
                .map(|text| sanitize(&text.to_string()).into())
                .collect(),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use clap::{Arg, Command};

    use super::{Parsed, parse, typed, usage_lines, with_verbs};
    use crate::console::outcome::Failure;
    use crate::probe::{self, with_verb};
    use crate::{Cli, bilbo};

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    fn usage_error_of(root: &Command, list: &[&str]) -> (String, Vec<String>, String) {
        match parse(root, &args(list)) {
            Err(Failure::Usage {
                reason,
                usage,
                page,
                ..
            }) => (reason, usage, page),
            other => panic!("{list:?}: {other:?}"),
        }
    }

    fn top_reason(list: &[&str]) -> String {
        let (reason, usage, page) = usage_error_of(&bilbo(), list);
        assert!(usage.is_empty(), "{list:?}: {usage:?}");
        assert_eq!(page, "bilbo --help", "{list:?}");
        reason
    }

    fn probe_root() -> Command {
        with_verb(bilbo(), probe::verb())
    }

    fn probe_reason(list: &[&str]) -> String {
        let (reason, usage, page) = usage_error_of(&probe_root(), list);
        assert_eq!(
            usage,
            [
                "usage: bilbo probe [options] <word>",
                "       bilbo probe --all <word>"
            ],
            "{list:?}"
        );
        assert_eq!(page, "bilbo probe --help", "{list:?}");
        reason
    }

    const VERBS: &str = "; the verbs are remember, refresh, recall, digest, read, tag, forget, reindex, derive, config, setup";

    #[test]
    fn the_definition_is_valid() {
        bilbo().debug_assert();
        probe_root().debug_assert();
    }

    #[test]
    fn claps_errors_come_out_in_bilbos_words() {
        assert_eq!(
            top_reason(&["bilbo", "--frobnicate"]),
            "unknown option '--frobnicate'"
        );
        assert_eq!(top_reason(&["bilbo", "-x"]), "unknown option '-x'");
        let failure = parse(&bilbo(), &args(&["bilbo", "--it's /home/me/x"])).expect_err("usage");
        let at_home = crate::console::view::View {
            paint: false,
            home: Some("/home/me"),
            ..crate::console::view::View::HUMAN
        };
        assert_eq!(
            failure.stderr_lines(&at_home)[0],
            "■  unknown option '--it's /home/me/x'"
        );
        assert_eq!(
            top_reason(&["bilbo", "frob"]),
            format!("unknown verb 'frob'{VERBS}")
        );
        assert_eq!(
            top_reason(&["bilbo", "frob", "--help"]),
            format!("unknown verb 'frob'{VERBS}")
        );
        assert_eq!(
            top_reason(&["bilbo", "--frobnicate", "--help"]),
            "unknown option '--frobnicate'"
        );
        assert_eq!(
            top_reason(&["bilbo", "--help=x"]),
            "unexpected value 'x' for '--help' found; no more were expected"
        );
    }

    #[test]
    fn a_missing_argument_names_what_is_missing() {
        assert_eq!(probe_reason(&["bilbo", "probe"]), "missing <word>");
        assert_eq!(
            probe_reason(&["bilbo", "probe", "--kind", "note"]),
            "missing <word>"
        );
    }

    #[test]
    fn several_missing_arguments_are_named_together() {
        let root = with_verb(
            bilbo(),
            Command::new("pair")
                .arg(Arg::new("kind").value_name("kind").required(true))
                .arg(Arg::new("topic").value_name("topic").required(true)),
        );
        assert_eq!(
            usage_error_of(&root, &["bilbo", "pair"]).0,
            "missing <kind> and <topic>"
        );
    }

    #[test]
    fn an_option_without_its_value_says_it_needs_one() {
        assert_eq!(
            probe_reason(&["bilbo", "probe", "w", "--kind"]),
            "--kind needs a value"
        );
        assert_eq!(
            probe_reason(&["bilbo", "probe", "w", "-k"]),
            "--kind needs a value"
        );
    }

    #[test]
    fn an_empty_option_value_is_refused_as_a_missing_one() {
        for list in [
            &["bilbo", "probe", "w", "--kind="][..],
            &["bilbo", "probe", "w", "--kind", ""],
            &["bilbo", "probe", "w", "--times="],
        ] {
            let reason = probe_reason(list);
            assert!(reason.ends_with(" needs a value"), "{list:?}: {reason}");
        }
        assert_eq!(
            probe_reason(&["bilbo", "probe", "w", "--kind="]),
            "--kind needs a value"
        );
    }

    #[test]
    fn a_stray_argument_after_a_verb_is_unexpected_with_that_verbs_usage() {
        assert_eq!(
            probe_reason(&["bilbo", "probe", "one", "two"]),
            "unexpected argument 'two'"
        );
        assert_eq!(
            probe_reason(&["bilbo", "probe", "w", "--nope"]),
            "unknown option '--nope'"
        );
    }

    #[test]
    fn a_newline_in_an_argument_cannot_cut_the_reason() {
        assert_eq!(
            top_reason(&["bilbo", "--help=a\nb"]),
            "unexpected value 'a\\nb' for '--help' found; no more were expected"
        );
        assert_eq!(
            top_reason(&["bilbo", "a\r\nb"]),
            format!("unknown verb 'a\\r\\nb'{VERBS}")
        );
        assert_eq!(
            top_reason(&["bilbo", "--a\u{1b}[2J"]),
            "unknown option '--a\\u{1b}[2J'"
        );
    }

    #[test]
    fn help_comes_back_as_the_topic_words() {
        let root = probe_root();
        let topic = |list: &[&str]| match parse(&root, &args(list)) {
            Ok(Parsed::Help(words)) => words,
            other => panic!("{list:?}: {other:?}"),
        };
        for list in [
            &["bilbo", "--help"][..],
            &["bilbo", "-h"],
            &["bilbo", "help"],
        ] {
            assert!(topic(list).is_empty(), "{list:?}");
        }
        assert_eq!(topic(&["bilbo", "--help", "--frobnicate"]), args(&[]));
        assert_eq!(topic(&["bilbo", "probe", "--help"]), args(&["probe"]));
        assert_eq!(topic(&["bilbo", "probe", "-h"]), args(&["probe"]));
        assert_eq!(
            topic(&["bilbo", "help", "probe", "--help"]),
            args(&["probe", "--help"])
        );
        assert_eq!(topic(&["bilbo", "help", "x", "y"]), args(&["x", "y"]));
    }

    #[test]
    fn version_is_a_result() {
        let root = bilbo();
        for list in [
            &["bilbo", "--version"][..],
            &["bilbo", "-V"],
            &["bilbo", "--version", "x"],
        ] {
            assert!(
                matches!(parse(&root, &args(list)), Ok(Parsed::Version)),
                "{list:?}"
            );
        }
    }

    #[test]
    fn no_verb_parses_to_no_verb() {
        let root = bilbo();
        for list in [&["bilbo"][..], &["bilbo", "--"]] {
            match parse(&root, &args(list)) {
                Ok(Parsed::Matches(matches)) => {
                    let cli: Cli = typed(&root, &matches).expect("typed arguments");
                    assert!(cli.verb.is_none(), "{list:?}");
                }
                other => panic!("{list:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_registered_verb_parses_to_its_matches() {
        match parse(
            &probe_root(),
            &args(&["bilbo", "probe", "-k", "note", "word"]),
        ) {
            Ok(Parsed::Matches(matches)) => {
                let sub = matches.subcommand_matches("probe").expect("probe matches");
                assert_eq!(
                    sub.get_one::<String>("kind").map(String::as_str),
                    Some("note")
                );
                assert_eq!(
                    sub.get_one::<String>("word").map(String::as_str),
                    Some("word")
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn usage_lines_fold_claps_forms_and_leave_the_note_to_the_page() {
        let mut two_forms = Command::new("bilbo")
            .override_usage("bilbo recall <query>...\n  bilbo recall --library <query>...");
        let folded = [
            "usage: bilbo recall <query>...",
            "       bilbo recall --library <query>...",
        ];
        assert_eq!(usage_lines(&mut two_forms), folded);
        let mut with_note = Command::new("bilbo").override_usage(
            "bilbo recall <query>...\n  bilbo recall --library <query>...\nA note\n  indented",
        );
        assert_eq!(usage_lines(&mut with_note), folded);
    }

    #[test]
    fn every_quoted_value_is_shown_exact() {
        use crate::console::view::View;
        const VALUE: &str = "it's /home/me/x";
        let wide = View {
            paint: false,
            columns: 1000,
            home: Some("/home/me"),
            ..View::HUMAN
        };
        let shown = |failure: &Failure| failure.stderr_lines(&wide)[0].clone();
        let root = bilbo();
        assert_eq!(
            shown(&crate::config::unknown_key(&root, VALUE, &["a.b"])),
            "■  unknown key 'it's /home/me/x'; the keys are a.b"
        );
        for (words, head) in [
            (vec![OsString::from(VALUE)], "unknown verb"),
            (vec![OsString::from("--it's /home/me/x")], "unknown option"),
        ] {
            let failure = crate::help::run(&root, &words).expect_err("a usage error");
            let line = shown(&failure);
            assert!(
                line.contains(&format!("{head} '")) && line.contains("/home/me/x'"),
                "{line}"
            );
            assert!(!line.contains('~'), "{line}");
        }
        let misuse = crate::derive::all_kinds(&[VALUE.to_owned()], &["markdown"], "note")
            .expect_err("an unknown kind");
        let failure = Failure::Misconfigured(misuse.message());
        assert_eq!(
            shown(&failure),
            "■  derive.all: no reader reads the kind 'it's /home/me/x'; the kinds are markdown"
        );
        let defaults = || {
            crate::console::settings::load(
                &|name| (name == "HOME").then(|| "/home/u".into()),
                &|_| Err(std::io::ErrorKind::NotFound.into()),
                &crate::kind_keys(),
                &crate::provider_keys(),
            )
        };
        let data_of = |failure: &Failure| -> Vec<String> {
            let message = failure.message();
            message
                .runs
                .iter()
                .map(|run| message.text[run.start..run.end].to_owned())
                .collect()
        };
        let quoted = format!("'{VALUE}'");
        let id = "01JC5Q3V7XKM4P8R2T6W9YB0DB";
        let held = |list: &[&str]| {
            crate::run(
                &std::iter::once("bilbo")
                    .chain(list.iter().copied())
                    .map(OsString::from)
                    .collect::<Vec<_>>(),
                &mut crate::console::env::Env::quiet(),
                defaults().map_err(Failure::from),
            )
            .expect_err("a usage error")
        };
        for (list, value) in [
            (vec!["recall", "--kind", VALUE, "q"], quoted.clone()),
            (vec!["recall", "--in", "' /", "q"], "'' /'".to_owned()),
            (
                vec!["recall", "--in", "tag:it's /home/me/x", "q"],
                "'tag:it's /home/me/x'".to_owned(),
            ),
            (vec!["remember", "--tag", VALUE, "/tmp/x"], quoted.clone()),
            (vec!["tag", VALUE], quoted.clone()),
            (
                vec!["tag", "tag:it's /home/me/x"],
                "'tag:it's /home/me/x'".to_owned(),
            ),
            (vec!["tag", id, "--add", VALUE], quoted.clone()),
        ] {
            let failure = held(&list);
            assert_eq!(
                data_of(&failure),
                std::slice::from_ref(&value),
                "{list:?} {:?}",
                failure.message().text
            );
            let line = shown(&failure);
            assert!(
                line.contains(&value) && !line.contains('~'),
                "{list:?}: {line}"
            );
        }
        let records = format!("{id}#r1");
        for (list, reason) in [
            (
                vec!["tag", records.as_str(), "--add", "garden"],
                format!("'{records}' names records; a tag is on an entry"),
            ),
            (
                vec!["forget", records.as_str()],
                format!("'{records}' names records; an entry is forgotten whole"),
            ),
        ] {
            let failure = held(&list);
            assert_eq!(failure.message().text, reason, "{list:?}");
            assert_eq!(data_of(&failure), [format!("'{records}'")], "{list:?}");
            assert!(
                failure
                    .message()
                    .runs
                    .iter()
                    .all(|run| run.kind == crate::console::message::Kind::Data),
                "{list:?}"
            );
            assert_eq!(
                failure.stderr_lines(&View::PLAIN)[0],
                format!("bilbo: {reason}"),
                "{list:?}"
            );
        }
        let extra = crate::help::run(&root, &[OsString::from("remember"), OsString::from(VALUE)])
            .expect_err("a usage error");
        assert!(shown(&extra).contains(&quoted), "{}", shown(&extra));
        let notes = crate::derive::all_kinds(&["note".to_owned()], &["markdown"], "note")
            .expect_err("the notes' kind");
        assert_eq!(
            Failure::Misconfigured(notes.message()).message().runs.len(),
            1
        );
        let said = super::Misuse::quoting(format!("a '{VALUE}' and a '{VALUE}'"), &[VALUE, VALUE])
            .message();
        let spans: Vec<&str> = said
            .runs
            .iter()
            .map(|run| &said.text[run.start..run.end])
            .collect();
        assert_eq!(spans, ["'it's /home/me/x'", "'it's /home/me/x'"]);
    }

    #[test]
    fn a_reason_about_the_verb_names_the_verbs_in_their_order() {
        let root = Command::new("bilbo")
            .subcommand(Command::new("ingest"))
            .subcommand(Command::new("recall").arg(Arg::new("q")));
        assert_eq!(
            with_verbs(&root, "missing verb"),
            "missing verb; the verbs are ingest, recall"
        );
    }
}
