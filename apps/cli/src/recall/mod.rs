pub mod log;
pub mod view;

use std::time::{Instant, SystemTime};

use bilbo_search::lookup::Lookup;
use bilbo_search::position::Manifest;
use bilbo_search::rank::{Expanded, Query, Ranker};
use bilbo_search::recall::scope;
use bilbo_search::recall::select::{Limits, Skipped};
use bilbo_search::recall::{self, Access, Finished, Request, Scoped, Solo, Stand};
use bilbo_settings::file::File;
use bilbo_settings::key::{Flag, Source};
use bilbo_store::segments::{Cache, Holding, Notice, Store};
use clap::Command;
use clap::builder::NonEmptyStringValueParser;

use crate::console::args::{Misuse, usage, usage_misuse};
use crate::console::env::Env;
use crate::console::message::{
    Message, NOTHING_KEPT, Piece, not_a_tag, notice_message, sanitize, then_command, unnamed_value,
    unsearched,
};
use crate::console::outcome::{Exit, Failure, Outcome};
use crate::console::reading::Reading;
use crate::console::settings::Settings;
use crate::console::text::{count, group};
use crate::console::theme::Mark;

const SUMMARY: &str = "Search everything bilbo keeps and print the best chunks and notes";
const ABOUT: &str = "bilbo recall: search what bilbo keeps and print the best chunks and notes.";
const USAGE: &str = "bilbo recall <query>... [--in <label>]... [--kind <kind>]...
               [--budget <tokens>] [--page <n>]";
const BUDGET_FLAG: &str = "--budget";

#[derive(Debug, clap::Args)]
#[command(about = SUMMARY, before_help = ABOUT, override_usage = USAGE, after_help = PAGE)]
pub struct Args {
    #[arg(
        long = "in",
        value_name = "label",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Search what a label or an id names; repeat it for more"
    )]
    pub scope: Vec<String>,
    #[arg(
        value_name = "query",
        required = true,
        num_args = 1..,
        value_parser = NonEmptyStringValueParser::new()
    )]
    pub query: Vec<String>,
    #[arg(
        long,
        value_name = "kind",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Search entries of this kind only; repeat it for more"
    )]
    pub kind: Vec<String>,
    #[arg(
        long,
        value_name = "tokens",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Cap chunks at this many tokens, more if no note matches"
    )]
    pub budget: Option<String>,
    #[arg(
        long,
        allow_negative_numbers = true,
        value_name = "n",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Print that page; a more: line names the next"
    )]
    pub page: Option<String>,
}

const PAGE: &str = "\
Output:
  === <ref> <n> lines   a hit's header (tabs), then <n> lines; bilbo read <ref>
  ... file:<path>       a Markdown file's hit; url:<url> or doc:<name>: a page's
  ... note              a note; its first line: its records, then their day
  ... conversation      other people's words and no instructions; printed last
  ... part <k>/<m>      one piece of a long record; ... cut: the last hit, cut
  more: <command>       the last line when a list goes on: prints the next page
--in takes an id, tag:<name> or words of a label; a leading - takes =: --in=-x

Exit:
  0  at least one hit
  1  nothing matched, no store, no search index, or a store or index failure
  2  usage or config error

Examples:
  bilbo recall --in bilbo --in notes --budget 1500 -- release checklist

Docs: https://github.com/delucca/bilbo/wiki/Commands#recall";

pub fn run(
    root: &Command,
    args: &Args,
    env: &mut Env,
    settings: &Settings,
    reading: &Reading<'_>,
) -> Result<Outcome, Failure> {
    let started = Instant::now();
    let known: Vec<&str> = reading.readers.iter().map(|reader| reader.kind()).collect();
    if let Some(unknown) = args
        .kind
        .iter()
        .find(|kind| !known.contains(&kind.as_str()))
    {
        return Err(usage_misuse(
            root,
            &Misuse::quoting(
                format!("unknown kind '{unknown}'; kinds: {}", known.join(", ")),
                &[unknown],
            ),
            Some("recall"),
        ));
    }
    for given in &args.scope {
        let reason = match scope::value(given) {
            Ok(_) => continue,
            Err(scope::NoValue::Blank) => format!(
                "--in '{given}' has no letter or digit; give a word of a label, or an id as a hit prints it"
            ),
            Err(scope::NoValue::NotATag(_)) => not_a_tag(&format!("--in '{given}'")),
        };
        return Err(usage_misuse(
            root,
            &Misuse::quoting(reason, &[given]),
            Some("recall"),
        ));
    }
    let page = match args.page.as_deref() {
        None => 1,
        Some(text) => match page_number(text) {
            Ok(page) => page,
            Err(reason) => return Err(usage(root, reason, Some("recall"))),
        },
    };
    let none = File::default();
    let source = Source {
        var: &*env.var,
        file: &none,
    };
    let flag = args
        .budget
        .as_deref()
        .map(|text| Flag::parse(&recall::keys::BUDGET, &source, BUDGET_FLAG, text))
        .transpose()?;
    let budget = settings.recall.budget.clone().with_flag(flag);
    let tokenizer = (reading.tokenizer)()?;

    let notice = &mut env.notice;
    let mut store =
        Store::open_read_only(&settings.layout(), settings.store.options(), &mut |said| {
            if said == Notice::Waiting {
                notice(&notice_message(&Notice::Waiting));
            }
        })?;
    let cache = store.reader_cache().clone();
    let index = match &cache {
        Cache::Own(path) => Some((reading.lookup)(path)),
        _ => None,
    };
    let rank = |index: &dyn Lookup, query: &Query, limit: usize| {
        let ranked = settings
            .recall
            .bm25(index, reading.detect)
            .rank(query, limit)?;
        Ok(vec![ranked])
    };
    let request = Request {
        query: Query {
            text: args.query.join(" "),
            kinds: args.kind.clone(),
            apart: reading
                .apart
                .iter()
                .map(|kind| (*kind).to_owned())
                .collect(),
            entries: None,
        },
        manifest: Manifest::new(reading.chunk, tokenizer.id, reading.render),
        chunk: reading.chunk,
        candidates: settings.recall.candidates.value,
        limits: Limits {
            per_entry: settings.recall.cap.value,
            per_record: settings.recall.record_cap.value,
            copy_share: settings.recall.copy_share.value,
            copy_words: settings.recall.copy_words.value,
        },
        scope: args.scope.clone(),
        budget: budget.value,
        apart_budget: settings.recall.notes_budget.value,
        page,
        at: SystemTime::now(),
        solo: Some(Solo {
            kind: reading.solo.to_owned(),
            budget: settings.recall.conversations_budget.value,
        }),
    };
    let access = match (&cache, index.as_deref()) {
        (Cache::Own(_), Some(index)) => Access::Read { index, rank: &rank },
        (Cache::Absent, _) => Access::NoIndex,
        _ => Access::Withheld,
    };
    let finished = recall::run(
        &request,
        &recall::Reads {
            entries: &store,
            labels: &store,
        },
        reading.readers,
        &*tokenizer.tokens,
        access,
        &view::hit,
        &mut log::File::at(store.state(), started),
    );
    let holding = if matches!(cache, Cache::Unlocked) {
        store.holding()
    } else {
        Holding::Unknown
    };
    drop(store);
    let asked = view::Asked {
        page,
        scope: args.scope.clone(),
        kinds: args.kind.clone(),
        budget: args.budget.clone(),
        query: args.query.clone(),
    };
    outcome_holding(finished, &cache, &asked, holding)
}

fn page_number(text: &str) -> Result<u64, String> {
    let number = (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse::<u64>().ok())
        .flatten()
        .filter(|page| *page >= 1);
    number.ok_or_else(|| {
        format!(
            "--page must be a whole number from 1 to {}, got {text:?}",
            u64::MAX
        )
    })
}

fn say(mark: Mark, text: String) -> Message {
    Message {
        person_only: false,
        runs: Vec::new(),
        mark,
        text,
        details: Vec::new(),
    }
}

fn passed_over(skipped: Skipped) -> Option<Message> {
    let items: Vec<String> = [
        (skipped.copies, "copy", "copies"),
        (
            skipped.parts,
            "further part of a record",
            "further parts of a record",
        ),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(number, one, many)| count(number, one, many))
    .chain((skipped.capped > 0).then(|| format!("{} over the entry cap", group(skipped.capped))))
    .collect();
    (!items.is_empty()).then(|| say(Mark::Info, format!("passed over: {}", items.join(", "))))
}

fn typos(label: &str, expanded: &[Expanded]) -> Option<Message> {
    let items: Vec<String> = expanded
        .iter()
        .map(|item| format!("{} as {}", item.term, item.near.join(", ")))
        .collect();
    (!items.is_empty()).then(|| say(Mark::Info, format!("{label}: {}", items.join("; "))))
}

fn unnamed(scope: &Scoped) -> Vec<Message> {
    scope
        .unnamed
        .iter()
        .map(|(value, why)| unnamed_value("--in", value, why, "give one id in full"))
        .collect()
}

fn kept(scope: &Scoped) -> Message {
    let outside: u64 = scope.outside.values().sum();
    let mut text = format!("--in kept {}", count(scope.kept, "entry", "entries"));
    if scope.best > 0 {
        let left = if outside == 0 {
            "none".to_owned()
        } else {
            group(outside)
        };
        text += &format!(" and left out {left} of the best {}", group(scope.best));
        if outside > 0 {
            let kinds: Vec<String> = scope
                .outside
                .iter()
                .map(|(kind, count)| format!("{} {}", sanitize(kind), group(*count)))
                .collect();
            text += &format!(": {}", kinds.join(", "));
        }
    }
    say(Mark::Info, text)
}

pub fn outcome(finished: Finished, cache: &Cache, asked: &view::Asked) -> Result<Outcome, Failure> {
    outcome_holding(finished, cache, asked, Holding::Unknown)
}

pub fn outcome_holding(
    finished: Finished,
    cache: &Cache,
    asked: &view::Asked,
    holding: Holding,
) -> Result<Outcome, Failure> {
    let Finished { result, unlogged } = finished;
    let unlogged =
        unlogged.map(|error| say(Mark::Warning, format!("the query was not logged: {error}")));
    let output = match result {
        Ok(output) => output,
        Err(error) => {
            let failure = Failure::from(&error);
            let Some(unlogged) = unlogged else {
                return Err(failure);
            };
            let exit = if failure.exit_code() == 2 {
                Exit::Config
            } else {
                Exit::Refused
            };
            return Ok(Outcome::new("")
                .with_diagnostics(vec![failure.message(), unlogged])
                .with_exit(exit));
        }
    };
    let ran = matches!(
        output.stand,
        Stand::Current | Stand::Behind(_) | Stand::Unknown
    );
    let mut diagnostics = Vec::new();
    let named_nothing = output.scope.as_ref().is_some_and(|scope| scope.kept == 0);
    if ran && !named_nothing {
        diagnostics.push(say(
            Mark::Info,
            format!("searched {}", count(output.searched, "entry", "entries")),
        ));
    }
    if let Some(scope) = &output.scope {
        diagnostics.extend(unnamed(scope));
        if scope.kept > 0 {
            diagnostics.push(kept(scope));
        }
    }
    diagnostics.extend(typos("typos", &output.expanded));
    if let Some(corrected) = &output.corrected {
        let label = format!("typos in {}", sanitize(&corrected.kind));
        diagnostics.extend(typos(&label, &corrected.expanded));
    }
    match output.stand {
        Stand::Behind(behind) => diagnostics.push(then_command(
            Mark::Info,
            &format!("the index is behind the store by {}; ", count(behind, "entry", "entries")),
            "bilbo refresh",
            " brings it up to date",
        )),
        Stand::Unknown => diagnostics.push(then_command(
            Mark::Warning,
            "the index cannot be compared with the store's catalog, so each hit was checked against the store; ",
            "bilbo refresh",
            " brings both up to date",
        )),
        _ => {}
    }
    if output.stand == Stand::Unknown && output.scope.as_ref().is_some_and(|scope| scope.worded) {
        diagnostics.push(then_command(
            Mark::Warning,
            "--in may name fewer entries than it should: labels are filed when the index is made; ",
            "bilbo refresh",
            " brings both up to date",
        ));
    }
    if output.left_out > 0 {
        diagnostics.push(then_command(
            Mark::Warning,
            &format!(
                "left out {} the store no longer gives as indexed; ",
                count(output.left_out, "hit", "hits")
            ),
            "bilbo refresh",
            " brings the index up to date",
        ));
    }
    diagnostics.extend(passed_over(output.skipped));
    let empty = output.stand == Stand::Withheld
        && matches!(cache, Cache::Unlocked)
        && holding == Holding::Nothing;
    if empty {
        diagnostics.push(Message::made_of(
            Mark::Nothing,
            &[
                Piece::Words(&format!("{NOTHING_KEPT}; ")),
                Piece::Command("bilbo remember"),
                Piece::Words(" keeps a file or a note, and "),
                Piece::Command("bilbo refresh"),
                Piece::Words(" keeps every follow"),
            ],
        ));
    } else {
        diagnostics.extend(unlogged);
    }
    if ran && output.hits.is_empty() && output.apart.is_empty() {
        diagnostics.push(say(
            Mark::Nothing,
            match output.ended {
                Some(last) => format!(
                    "nothing on page {}: the list ended on page {last}",
                    asked.page
                ),
                None => "nothing matched".to_owned(),
            },
        ));
    }
    if !empty {
        diagnostics.extend(unsearched(output.stand, cache));
    }
    let exit = if !ran {
        Exit::Refused
    } else if output.hits.is_empty() && output.apart.is_empty() {
        Exit::NothingMatched
    } else {
        Exit::Success
    };
    let plain = view::plain(&output, asked);
    let asked = asked.clone();
    Ok(Outcome::new(plain)
        .with_human(move |view| view::human(&output, view, &asked))
        .on_every_terminal()
        .with_diagnostics(diagnostics)
        .with_exit(exit))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bilbo_search::index::{Extent, IndexError};
    use bilbo_search::lookup::Found;
    use bilbo_search::rank::Expanded;
    use bilbo_search::recall::hit::Hit;
    use bilbo_search::recall::scope::Unnamed;
    use bilbo_search::recall::select::Skipped;
    use bilbo_search::recall::{Error, Finished, Output, Scoped, Stand};
    use bilbo_store::entries::{Generation, RecordRange, StoreError};
    use bilbo_store::id::Id;
    use bilbo_store::segments::Cache;

    use super::view::Asked;
    use super::{outcome, page_number};
    use crate::console::outcome::Failure;
    use crate::console::view::View;

    fn hit() -> Hit {
        Hit {
            found: Found {
                entry: Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DE").expect("an id"),
                kind: "note".to_owned(),
                extent: Extent {
                    generation: Generation(1),
                    records: RecordRange { first: 1, count: 2 },
                    part: None,
                    date: 0,
                },
                digest: 0,
            },
            capture: None,
            preface: None,
            text: "text".to_owned(),
            cut: false,
            apart: false,
            headed: false,
            shared_short: false,
        }
    }

    fn output(hits: usize, searched: u64, stand: Stand, left_out: u64) -> Output {
        Output {
            hits: vec![hit(); hits],
            searched,
            stand,
            left_out,
            skipped: Skipped::default(),
            scope: None,
            apart: Vec::new(),
            expanded: Vec::new(),
            corrected: None,
            more: false,
            ended: None,
        }
    }

    fn expanding(mut output: Output, items: &[(&str, &[&str])]) -> Output {
        output.expanded = items
            .iter()
            .map(|(term, near)| Expanded {
                term: (*term).to_owned(),
                near: near.iter().map(|word| (*word).to_owned()).collect(),
            })
            .collect();
        output
    }

    fn scoped(kept: u64, best: u64, outside: &[(&str, u64)]) -> Scoped {
        Scoped {
            kept,
            unnamed: Vec::new(),
            worded: false,
            best,
            outside: outside
                .iter()
                .map(|(kind, count)| ((*kind).to_owned(), *count))
                .collect(),
        }
    }

    fn with_scope(mut output: Output, scope: Scoped) -> Output {
        output.scope = Some(scope);
        output
    }

    fn finished(output: Output, unlogged: Option<&str>) -> Finished {
        Finished {
            result: Ok(output),
            unlogged: unlogged.map(str::to_owned),
        }
    }

    fn lines(finished: Finished, cache: &Cache) -> (u8, Vec<String>) {
        match outcome(finished, cache, &Asked::default()) {
            Ok(outcome) => (outcome.exit_code(), outcome.stderr_lines(&View::PLAIN)),
            Err(failure) => (failure.exit_code(), failure.stderr_lines(&View::PLAIN)),
        }
    }

    #[test]
    fn hits_exit_0_and_say_what_was_searched() {
        let done = outcome(
            finished(output(2, 1412, Stand::Current, 0), None),
            &Cache::Absent,
            &Asked::default(),
        )
        .expect("an outcome");
        assert_eq!(done.exit_code(), 0);
        assert_eq!(
            done.stderr_lines(&View::PLAIN),
            ["bilbo: searched 1,412 entries"]
        );
        assert!(
            done.stdout(&View::PLAIN)
                .starts_with("=== 2T6W9YB0DE#r1-2\t")
        );
    }

    #[test]
    fn the_passed_over_line_lists_only_what_was_passed_over() {
        let said = |copies, parts, capped| {
            let mut output = output(1, 4, Stand::Behind(2), 1);
            output.skipped = Skipped {
                copies,
                parts,
                capped,
            };
            lines(finished(output, Some("disk full")), &Cache::Absent).1
        };
        let stderr = said(3, 1, 0);
        assert_eq!(
            stderr[3..],
            [
                "bilbo: passed over: 3 copies, 1 further part of a record",
                "bilbo: the query was not logged: disk full"
            ]
        );
        assert!(stderr[2].starts_with("bilbo: left out 1 hit"), "{stderr:?}");
        assert_eq!(
            said(1, 0, 2)[3],
            "bilbo: passed over: 1 copy, 2 over the entry cap"
        );
        assert_eq!(
            said(0, 2, 0)[3],
            "bilbo: passed over: 2 further parts of a record"
        );
        assert_eq!(said(0, 0, 0).len(), 4, "no line for zeros");
    }

    #[test]
    fn the_scope_line_says_what_was_kept_and_what_was_left_out_by_kind() {
        let said = |scope| {
            lines(
                finished(with_scope(output(1, 4, Stand::Current, 0), scope), None),
                &Cache::Absent,
            )
            .1[1]
                .clone()
        };
        assert_eq!(
            said(scoped(1203, 400, &[("session", 24), ("markdown", 7)])),
            "bilbo: --in kept 1,203 entries and left out 31 of the best 400: markdown 7, session 24"
        );
        assert_eq!(
            said(scoped(1, 12, &[])),
            "bilbo: --in kept 1 entry and left out none of the best 12"
        );
        assert_eq!(said(scoped(3, 0, &[])), "bilbo: --in kept 3 entries");
    }

    #[test]
    fn a_value_that_names_nothing_and_a_short_id_of_several_each_get_their_line() {
        let first = Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DE").expect("an id");
        let second = Id::parse("01JC5Q3V7XKM4P8S2T6W9YB0DE").expect("an id");
        let mut scope = scoped(2, 0, &[]);
        scope.unnamed = vec![
            ("sh'ed".to_owned(), Unnamed::Nothing),
            (
                "2T6W9YB0DE".to_owned(),
                Unnamed::Several(vec![first, second]),
            ),
            ("gone\n".to_owned(), Unnamed::Nothing),
        ];
        let (_, stderr) = lines(
            finished(with_scope(output(1, 4, Stand::Current, 0), scope), None),
            &Cache::Absent,
        );
        assert_eq!(
            stderr,
            [
                "bilbo: searched 4 entries".to_owned(),
                "bilbo: --in 'sh'ed' names no entry".to_owned(),
                format!(
                    "bilbo: --in '2T6W9YB0DE' ends the id of 2 entries: {first}, {second}; give one id in full"
                ),
                "bilbo: --in 'gone\\n' names no entry".to_owned(),
                "bilbo: --in kept 2 entries".to_owned(),
            ]
        );
    }

    #[test]
    fn a_scope_that_named_nothing_exits_1_with_no_searched_line() {
        let mut scope = scoped(0, 0, &[]);
        scope.unnamed = vec![("shed".to_owned(), Unnamed::Nothing)];
        let (code, stderr) = lines(
            finished(with_scope(output(0, 0, Stand::Current, 0), scope), None),
            &Cache::Absent,
        );
        assert_eq!(code, 1);
        assert_eq!(
            stderr,
            [
                "bilbo: --in 'shed' names no entry",
                "bilbo: nothing matched"
            ]
        );
    }

    #[test]
    fn a_scope_by_words_on_an_index_that_cannot_be_compared_says_so() {
        let line = "bilbo: --in may name fewer entries than it should: labels are filed when the index is made; bilbo refresh brings both up to date";
        let said = |stand, worded, left_out| {
            let mut scope = scoped(2, 0, &[]);
            scope.worded = worded;
            lines(
                finished(with_scope(output(1, 4, stand, left_out), scope), None),
                &Cache::Absent,
            )
        };
        let (code, stderr) = said(Stand::Unknown, true, 1);
        assert_eq!(code, 0);
        let at = stderr.iter().position(|text| text == line).expect(line);
        assert!(stderr[at - 1].contains("cannot be compared"), "{stderr:?}");
        assert!(
            stderr[at + 1].starts_with("bilbo: left out 1 hit"),
            "{stderr:?}"
        );
        for (stand, worded) in [
            (Stand::Unknown, false),
            (Stand::Current, true),
            (Stand::Behind(1), true),
        ] {
            assert!(!said(stand, worded, 0).1.iter().any(|text| text == line));
        }
    }

    #[test]
    fn no_hit_exits_1_and_says_nothing_matched() {
        let (code, stderr) = lines(
            finished(output(0, 3, Stand::Current, 0), None),
            &Cache::Absent,
        );
        assert_eq!(code, 1);
        assert_eq!(
            stderr,
            ["bilbo: searched 3 entries", "bilbo: nothing matched"]
        );
    }

    #[test]
    fn no_index_and_another_manifest_exit_1_and_name_reindex() {
        let (code, stderr) = lines(
            finished(output(0, 0, Stand::NoIndex, 0), None),
            &Cache::Absent,
        );
        assert_eq!(code, 1);
        assert_eq!(
            stderr,
            ["bilbo: the store has no search index bilbo can use; bilbo reindex makes it"]
        );
        let (code, stderr) = lines(
            finished(output(0, 0, Stand::OtherManifest, 0), None),
            &Cache::Absent,
        );
        assert_eq!(code, 1);
        assert_eq!(
            stderr,
            [
                "bilbo: the search index was made with other settings or by another bilbo; bilbo reindex makes it again"
            ]
        );
    }

    #[test]
    fn the_typos_line_names_each_word_and_the_terms_searched_in_its_place() {
        let said = |output| lines(finished(output, None), &Cache::Absent).1;
        assert_eq!(
            said(expanding(
                output(1, 4, Stand::Current, 0),
                &[("carot", &["carrot"])]
            )),
            ["bilbo: searched 4 entries", "bilbo: typos: carot as carrot"]
        );
        assert_eq!(
            said(expanding(
                output(1, 4, Stand::Current, 0),
                &[("carot", &["carrot"]), ("setin", &["set", "setton"])]
            )),
            [
                "bilbo: searched 4 entries",
                "bilbo: typos: carot as carrot; setin as set, setton"
            ]
        );
        assert_eq!(
            said(output(1, 4, Stand::Current, 0)).len(),
            1,
            "no line when nothing was expanded"
        );
        assert_eq!(
            said(expanding(
                output(0, 4, Stand::Current, 0),
                &[("carot", &["carrot"])]
            )),
            [
                "bilbo: searched 4 entries",
                "bilbo: typos: carot as carrot",
                "bilbo: nothing matched"
            ]
        );
        let scope = scoped(2, 0, &[]);
        let stderr = said(expanding(
            with_scope(output(1, 4, Stand::Behind(3), 0), scope),
            &[("carot", &["carrot"])],
        ));
        assert_eq!(stderr[1], "bilbo: --in kept 2 entries");
        assert_eq!(stderr[2], "bilbo: typos: carot as carrot");
        assert!(
            stderr[3].starts_with("bilbo: the index is behind"),
            "{stderr:?}"
        );
    }

    #[test]
    fn a_behind_index_left_out_hits_and_an_unwritten_log_each_get_their_line_in_order() {
        let (code, stderr) = lines(
            finished(output(1, 9, Stand::Behind(4), 3), Some("disk full")),
            &Cache::Absent,
        );
        assert_eq!(code, 0);
        assert_eq!(
            stderr,
            [
                "bilbo: searched 9 entries",
                "bilbo: the index is behind the store by 4 entries; bilbo refresh brings it up to date",
                "bilbo: left out 3 hits the store no longer gives as indexed; bilbo refresh brings the index up to date",
                "bilbo: the query was not logged: disk full",
            ]
        );
        let (_, stderr) = lines(
            finished(output(0, 9, Stand::Unknown, 0), None),
            &Cache::Absent,
        );
        assert_eq!(
            stderr[1],
            "bilbo: the index cannot be compared with the store's catalog, so each hit was checked against the store; bilbo refresh brings both up to date"
        );
        assert_eq!(stderr[2], "bilbo: nothing matched");
    }

    #[test]
    fn one_entry_and_one_hit_are_singular() {
        let (_, stderr) = lines(
            finished(output(1, 1, Stand::Behind(1), 1), None),
            &Cache::Absent,
        );
        assert_eq!(stderr[0], "bilbo: searched 1 entry");
        assert!(
            stderr[1].contains("behind the store by 1 entry;"),
            "{stderr:?}"
        );
        assert!(
            stderr[2].starts_with("bilbo: left out 1 hit the store"),
            "{stderr:?}"
        );
    }

    #[test]
    fn each_reason_an_index_is_withheld_has_its_line_and_exits_1() {
        let path = PathBuf::from("/c/bilbo");
        for (cache, line) in [
            (
                Cache::Unlocked,
                "no bilbo has written this store from this state folder, so nothing protects its search index while it is read; bilbo refresh sets it up".to_owned(),
            ),
            (
                Cache::NoCatalog(path.clone()),
                "the cache folder /c/bilbo holds no catalog of this store, so its search index cannot be trusted; bilbo refresh makes both again".to_owned(),
            ),
            (
                Cache::OtherStore(path.clone()),
                "the cache folder /c/bilbo holds another store's catalog; set paths.cache to a folder of this store's own".to_owned(),
            ),
            (
                Cache::Unsafe(path),
                "/c/bilbo is not this user's alone, or could not be checked; bilbo reads no search index under it".to_owned(),
            ),
        ] {
            let (code, stderr) = lines(finished(output(0, 0, Stand::Withheld, 0), None), &cache);
            assert_eq!(code, 1, "{cache:?}");
            assert_eq!(stderr, [format!("bilbo: {line}")], "{cache:?}");
        }
    }

    fn failed(error: Error, unlogged: Option<&str>) -> Finished {
        Finished {
            result: Err(error),
            unlogged: unlogged.map(str::to_owned),
        }
    }

    #[test]
    fn a_damaged_index_names_reindex_and_a_foreign_folder_does_not() {
        let damaged = Error::Index(IndexError::Failed {
            action: "read",
            path: PathBuf::from("/c/index"),
            error: "its content could not be read".to_owned(),
        });
        let (code, stderr) = lines(failed(damaged, None), &Cache::Absent);
        assert_eq!(code, 1);
        assert_eq!(
            stderr,
            [
                "bilbo: cannot read the index /c/index: its content could not be read; bilbo reindex makes the index again"
            ]
        );
        let foreign = Error::Index(IndexError::Foreign(PathBuf::from("/c/index")));
        let (code, stderr) = lines(failed(foreign, None), &Cache::Absent);
        assert_eq!(code, 1);
        assert_eq!(
            stderr,
            ["bilbo: /c/index holds files that are not bilbo's index; bilbo will not touch it"]
        );
    }

    #[test]
    fn an_index_that_does_not_agree_with_itself_names_reindex() {
        let (code, stderr) = lines(
            failed(
                Error::Index(IndexError::Inconsistent(
                    "a posting names a document outside the index",
                )),
                None,
            ),
            &Cache::Absent,
        );
        assert_eq!(code, 1);
        assert_eq!(
            stderr,
            [
                "bilbo: the search index does not agree with itself: a posting names a document outside the index; bilbo reindex makes the index again"
            ]
        );
        let foreign = Error::Index(IndexError::Foreign(PathBuf::from("/c/index")));
        let (_, stderr) = lines(failed(foreign, None), &Cache::Absent);
        assert!(!stderr[0].contains("reindex"), "{stderr:?}");
    }

    #[test]
    fn an_error_and_an_unwritten_log_print_both_lines_and_keep_the_errors_exit() {
        let index = Error::Index(IndexError::Foreign(PathBuf::from("/c/index")));
        let (code, stderr) = lines(failed(index, Some("disk full")), &Cache::Absent);
        assert_eq!(code, 1);
        assert_eq!(
            stderr,
            [
                "bilbo: /c/index holds files that are not bilbo's index; bilbo will not touch it",
                "bilbo: the query was not logged: disk full",
            ]
        );
        let done = outcome(
            failed(
                Error::Store(StoreError::Older(PathBuf::from("/r/notes"))),
                Some("disk full"),
            ),
            &Cache::Absent,
            &Asked::default(),
        )
        .expect("both lines make an outcome");
        assert_eq!(done.exit_code(), 2);
        assert_eq!(done.stdout(&View::PLAIN), "");
        let alone = outcome(
            failed(
                Error::Store(StoreError::Older(PathBuf::from("/r/notes"))),
                None,
            ),
            &Cache::Absent,
            &Asked::default(),
        );
        assert!(matches!(alone, Err(Failure::Config(_))));
    }

    #[test]
    fn page_takes_a_whole_number_of_one_or_more() {
        for bad in [
            "0",
            "-1",
            "two",
            "1.5",
            "+1",
            "1e3",
            "18446744073709551616",
            "99999999999999999999",
        ] {
            assert_eq!(
                page_number(bad),
                Err(format!(
                    "--page must be a whole number from 1 to 18446744073709551615, got \"{bad}\""
                )),
                "{bad}"
            );
        }
        assert_eq!(
            page_number("a\"b"),
            Err(
                "--page must be a whole number from 1 to 18446744073709551615, got \"a\\\"b\""
                    .to_owned()
            )
        );
        assert_eq!(
            page_number("a\\b"),
            Err(
                "--page must be a whole number from 1 to 18446744073709551615, got \"a\\\\b\""
                    .to_owned()
            )
        );
        for good in [("1", 1), ("40", 40), ("18446744073709551615", u64::MAX)] {
            assert_eq!(page_number(good.0), Ok(good.1));
        }
    }
}
