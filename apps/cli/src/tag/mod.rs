pub mod view;

use std::collections::BTreeSet;
use std::time::Duration;

use bilbo_entries::read;
use bilbo_entries::read::refs::{Locator, Ref};
use bilbo_entries::tag::{self, ChangeError, Request};
use bilbo_store::labels::{Labels, Tag};
use bilbo_store::segments::{Holding, Options, Store};
use clap::Command;
use clap::builder::NonEmptyStringValueParser;

use crate::console::args::{Misuse, usage_misuse, usage_said};
use crate::console::closing::Closer;
use crate::console::env::Env;
use crate::console::indexing::Indexing;
use crate::console::message::{
    Message, NOTHING_KEPT, ambiguous, new_tags, not_a_tag, notice_message, sanitize,
};
use crate::console::outcome::{Exit, Failure, Outcome};
use crate::console::settings::Settings;
use crate::console::theme::Mark;
use crate::console::view::View;

const SUMMARY: &str = "List the tags, or change the tags of entries";
const ABOUT: &str = "bilbo tag: list the tags, list the entries of one, or change entries' tags.";
const USAGE: &str = "bilbo tag
  bilbo tag tag:<name>
  bilbo tag <ref>... [--add <tag>]... [--remove <tag>]...";

#[derive(Debug, clap::Args)]
#[command(about = SUMMARY, before_help = ABOUT, override_usage = USAGE, after_help = PAGE)]
pub struct Args {
    #[arg(value_name = "ref", value_parser = NonEmptyStringValueParser::new())]
    pub refs: Vec<String>,
    #[arg(
        long,
        value_name = "tag",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Declare this tag for each entry named"
    )]
    pub add: Vec<String>,
    #[arg(
        long,
        value_name = "tag",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Take this tag off each entry named"
    )]
    pub remove: Vec<String>,
}

const PAGE: &str = "\
Output:
  tag:<name> <n> entries <kind> <n>, ...  one row a tag, its fields by tabs
  <id> <kind> <capture> person|model      one row an entry of a tag, by tabs
  changed <n>, unchanged <n>              after --add or --remove

Exit:
  0  success, also when nothing changed and when no entry carries a tag
  1  a ref that names no entry, a tag no entry carries, an entry that would
     pass tag.cap, a store failure
  2  usage or config error, or a ref that names several entries

Examples:
  bilbo tag
  bilbo tag tag:rust
  bilbo tag 01M6ZGE4KTBYYH07AS2KVMSCAF --add garden --remove shed

Docs: https://github.com/delucca/bilbo/wiki/Commands#tag";

enum Form {
    Tags,
    Entries(Tag),
    Change(Request),
}

pub fn no_entry(tag: &Tag, holding: Holding) -> String {
    if holding == Holding::Nothing {
        format!("{tag} names no entry: {NOTHING_KEPT}")
    } else {
        format!("{tag} names no entry")
    }
}

pub fn tags_outcome(found: Vec<bilbo_store::labels::Tagged>) -> Outcome {
    tags_outcome_holding(found, Holding::Unknown)
}

pub fn tags_outcome_holding(found: Vec<bilbo_store::labels::Tagged>, holding: Holding) -> Outcome {
    let outcome = Outcome::new(view::tags(&found, &View::PLAIN));
    let outcome = if found.is_empty() {
        let ending = if holding == Holding::Nothing {
            format!(": {NOTHING_KEPT}")
        } else {
            String::new()
        };
        outcome.with_diagnostics(vec![Message::nothing(&format!(
            "no entry carries a tag{ending}"
        ))])
    } else {
        outcome
    };
    outcome
        .with_human(move |view| view::tags(&found, view))
        .on_every_terminal()
}

pub fn run(
    root: &Command,
    args: &Args,
    env: &mut Env,
    settings: &Settings,
    indexing: &Indexing<'_>,
    closing: &Closer<'_>,
) -> Result<Outcome, Failure> {
    let misuse = |misuse: Misuse| usage_misuse(root, &misuse, Some("tag"));
    match form(args, settings.read_matches_listed.value).map_err(misuse)? {
        Form::Tags => {
            let mut store = open_read_only(env, settings, settings.store.options())?;
            let found = store.tags().map_err(|error| Failure::from(&error))?;
            let holding = if found.is_empty() {
                store.holding()
            } else {
                Holding::Unknown
            };
            Ok(tags_outcome_holding(found, holding))
        }
        Form::Entries(tag) => {
            let mut store = open_read_only(env, settings, settings.store.options())?;
            let found =
                tag::carriers(&tag, &store, &store).map_err(|error| Failure::from(&error))?;
            if found.is_empty() {
                return Err(Failure::Refused(no_entry(&tag, store.holding())));
            }
            Ok(Outcome::new(view::entries(&found, &View::PLAIN))
                .with_human(move |view| view::entries(&found, view))
                .on_every_terminal())
        }
        Form::Change(request) => {
            let cap = settings.tag_cap.value;
            let waiting = Options {
                wait: Duration::MAX,
                ..settings.store.options()
            };
            let probe = open_read_only(env, settings, waiting)?;
            tag::resolve(&request, &probe)
                .map_err(|error| change_failure(root, &ChangeError::from(error), cap))?;
            drop(probe);
            let layout = settings.layout();
            Store::check(&layout)?;
            let notice = &mut env.notice;
            let mut store = Store::open(&layout, settings.store.options(), &mut |said| {
                notice(&notice_message(&said));
            })?;
            let output = match tag::change(&request, cap, &mut store) {
                Ok(output) => output,
                Err(error) => {
                    store.release();
                    return Err(change_failure(root, &error, cap));
                }
            };
            let mut index = (indexing.index)(store.cache());
            let closed = closing(store, index.as_mut(), &mut *env.notice);
            drop(index);
            Ok(change_outcome(output, closed))
        }
    }
}

pub fn change_outcome(output: tag::Output, closed: crate::console::closing::Closing) -> Outcome {
    let trouble = closed.failed || closed.refused;
    let mut diagnostics = new_tags(&output.new);
    let person = closed.person;
    diagnostics.extend(closed.messages);
    let plain = view::changed(&output);
    Outcome::new(plain)
        .with_human(move |view| view::human(&output, trouble, view))
        .with_person_diagnostics(person)
        .with_diagnostics(diagnostics)
        .with_exit(if trouble {
            Exit::Refused
        } else {
            Exit::Success
        })
}

fn open_read_only(env: &mut Env, settings: &Settings, options: Options) -> Result<Store, Failure> {
    let notice = &mut env.notice;
    Ok(Store::open_read_only(
        &settings.layout(),
        options,
        &mut |said| notice(&notice_message(&said)),
    )?)
}

fn names(option: &str, texts: &[String]) -> Result<BTreeSet<Tag>, Misuse> {
    texts
        .iter()
        .map(|text| {
            Tag::new(text)
                .ok_or_else(|| Misuse::quoting(not_a_tag(&format!("{option} '{text}'")), &[text]))
        })
        .collect()
}

fn form(args: &Args, listed: usize) -> Result<Form, Misuse> {
    let options = !args.add.is_empty() || !args.remove.is_empty();
    if args.refs.is_empty() && !options {
        return Ok(Form::Tags);
    }
    if let Some(written) = args
        .refs
        .iter()
        .find_map(|text| Tag::written(text).map(|tag| (text, tag)))
    {
        let (text, tag) = written;
        let tag = tag.map_err(|_| Misuse::quoting(not_a_tag(&format!("'{text}'")), &[text]))?;
        if args.refs.len() > 1 || options {
            return Err(Misuse::new(format!(
                "{text} lists the entries of a tag and takes no other argument"
            )));
        }
        return Ok(Form::Entries(tag));
    }
    let Some(first) = args.refs.first() else {
        return Err(Misuse::new(
            "--add and --remove need an entry: give its ref",
        ));
    };
    if !options {
        return Err(Misuse::quoting(
            format!("give --add or --remove to change the tags of '{first}'"),
            &[first],
        ));
    }
    let add = names("--add", &args.add)?;
    let remove = names("--remove", &args.remove)?;
    if let Some(both) = add.intersection(&remove).next() {
        return Err(Misuse::new(format!("{both} is both added and removed")));
    }
    let mut targets = Vec::new();
    for text in &args.refs {
        let parsed = Ref::parse(text).map_err(|malformed| Misuse::new(malformed.to_string()))?;
        if parsed.locator != Locator::default() {
            return Err(Misuse::quoting(
                format!("'{text}' names records; a tag is on an entry"),
                &[text],
            ));
        }
        targets.push(parsed.target);
    }
    Ok(Form::Change(Request {
        targets,
        add,
        remove,
        listed,
    }))
}

fn change_failure(root: &Command, error: &ChangeError, cap: usize) -> Failure {
    match error {
        ChangeError::Ref(error @ read::Error::Ambiguous { .. }) => ambiguous(error, Mark::Error)
            .map_or_else(
                || Failure::Refused(sanitize(&error.to_string())),
                |said| usage_said(root, &said, Some("tag")),
            ),
        ChangeError::Ref(read::Error::Store(error))
        | ChangeError::Tag(tag::Error::Store(error)) => Failure::from(error),
        ChangeError::Ref(error) => Failure::Refused(sanitize(&error.to_string())),
        ChangeError::Tag(tag::Error::Full(_)) => {
            Failure::Refused(format!("{error} ({cap}); nothing was changed"))
        }
        ChangeError::Tag(tag::Error::Gone(_)) => Failure::Refused(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::{Args, Form, change_outcome, form};
    use crate::console::closing::Closing;
    use crate::console::view::View;

    #[test]
    fn a_close_refused_after_a_change_is_trouble_and_a_new_tag_is_said() {
        let output = |changed, unchanged| bilbo_entries::tag::Output {
            changed,
            unchanged,
            new: vec![bilbo_store::labels::Tag::new("garden2").expect("a tag")],
        };
        let said = change_outcome(output(1, 0), Closing::default());
        assert_eq!(said.exit_code(), 0);
        assert_eq!(
            said.stdout(&View::HUMAN),
            "\x1b[32m◆\x1b[39m  changed the tags of 1 entry\n"
        );
        assert_eq!(said.stdout(&View::PLAIN), "changed 1, unchanged 0\n");
        assert_eq!(
            said.stderr_lines(&View::PLAIN),
            ["bilbo: tag:garden2 is new"]
        );
        let refused = change_outcome(
            output(1, 0),
            Closing {
                refused: true,
                ..Closing::default()
            },
        );
        assert_eq!(refused.exit_code(), 1);
        assert_eq!(
            refused.stdout(&View::HUMAN),
            "\x1b[33m▲\x1b[39m  changed the tags of 1 entry\n"
        );
        let failed = change_outcome(
            output(1, 0),
            Closing {
                failed: true,
                ..Closing::default()
            },
        );
        assert_eq!(failed.exit_code(), 1);
        assert_eq!(
            failed.stdout(&View::HUMAN),
            "\x1b[33m▲\x1b[39m  changed the tags of 1 entry\n"
        );
        let nothing = change_outcome(output(0, 1), Closing::default());
        assert_eq!(
            nothing.stdout(&View::HUMAN),
            "\x1b[2m◇\x1b[22m  nothing changed\n   \x1b[2m1 unchanged\x1b[22m\n"
        );
    }

    fn args(refs: &[&str], add: &[&str], remove: &[&str]) -> Args {
        let owned = |texts: &[&str]| texts.iter().map(|text| (*text).to_owned()).collect();
        Args {
            refs: owned(refs),
            add: owned(add),
            remove: owned(remove),
        }
    }

    fn reason(given: &Args) -> String {
        match form(given, 5) {
            Err(misuse) => misuse.reason,
            Ok(Form::Tags | Form::Entries(_) | Form::Change(_)) => panic!("{given:?} is no misuse"),
        }
    }

    const GRAMMAR: &str = "parts of a to z and digits joined by single hyphens, at most 64 bytes";

    #[test]
    fn each_misuse_of_the_verb_has_its_sentence() {
        let id = "01JC5Q3V7XKM4P8R2T6W9YB0DB";
        assert_eq!(
            reason(&args(&[id, "x"], &[], &[])),
            format!("give --add or --remove to change the tags of '{id}'")
        );
        assert_eq!(
            reason(&args(&[], &["a"], &[])),
            "--add and --remove need an entry: give its ref"
        );
        assert_eq!(
            reason(&args(&[id], &["Rust"], &[])),
            format!("--add 'Rust' is not a tag: {GRAMMAR}")
        );
        assert_eq!(
            reason(&args(&[id], &[], &["a b"])),
            format!("--remove 'a b' is not a tag: {GRAMMAR}")
        );
        assert_eq!(
            reason(&args(&[id], &["a"], &["a"])),
            "tag:a is both added and removed"
        );
        assert_eq!(
            reason(&args(&[&format!("{id}#r1")], &["a"], &[])),
            format!("'{id}#r1' names records; a tag is on an entry")
        );
        assert_eq!(
            reason(&args(&["tag:Rust"], &[], &[])),
            format!("'tag:Rust' is not a tag: {GRAMMAR}")
        );
        assert_eq!(
            reason(&args(&["tag:rust", id], &[], &[])),
            "tag:rust lists the entries of a tag and takes no other argument"
        );
        assert_eq!(
            reason(&args(&["tag:rust"], &["a"], &[])),
            "tag:rust lists the entries of a tag and takes no other argument"
        );
        assert_eq!(
            reason(&args(&["not an id"], &["a"], &[])),
            "'not an id' is not an entry id, its last 10 characters, a session id or 8 or more characters of one"
        );
    }
}
