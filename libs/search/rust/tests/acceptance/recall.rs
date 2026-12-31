use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Duration;

use bilbo_entries::reader::{Passage, Piece, Reader};
use bilbo_search::analyze::{Detect, Language, MAX_LABEL_WORDS, Omit, label_words};
use bilbo_search::bm25::Bm25;
use bilbo_search::chunk::Size;
use bilbo_search::index::IndexError;
use bilbo_search::lookup::Lookup;
use bilbo_search::position::Manifest;
use bilbo_search::rank::{Candidate, Expanded, Query, Ranked, Ranker};
use bilbo_search::recall::hit::Hit;
use bilbo_search::recall::log::QueryLog;
use bilbo_search::recall::scope::Unnamed;
use bilbo_search::recall::select::{Limits, Skipped};
use bilbo_search::recall::{
    Access, Corrected, Error, Finished, Output, Reads, Request, Scoped, Solo, Stand, run,
};
use bilbo_search::reindex;
use bilbo_search::tokenizer::Tokenizer;
use bilbo_search::typo;
use bilbo_search::update::{self, Plan};
use bilbo_search::work::Request as Work;
use bilbo_store::entries::RecordRange;
use bilbo_store::id::Id;
use bilbo_store::labels::CaptureLabel;

use crate::digest::counted;
use crate::fakes::{
    Broken, Bytes, Dated, Docs, Failing, Fenced, Joined, Lines, Log, Logged, Never, Says, Scripted,
    at, id,
};

const CHAT: &str = "chat";

const SIZE: Size = Size {
    tokens: 64,
    overlap: 8,
};

const SHOWN_HEADER: usize = 4 + 26 + 1;

const OFF: Limits = Limits {
    per_entry: 0,
    per_record: 0,
    copy_share: 0.0,
    copy_words: 5,
};

const PASS: Limits = Limits {
    per_entry: 0,
    per_record: 2,
    copy_share: 0.5,
    copy_words: 5,
};

fn manifest() -> Manifest {
    Manifest::new(SIZE, "bytes/1", "lines/1")
}

fn tokenizer() -> Tokenizer {
    Tokenizer {
        tokens: Box::new(Bytes),
        id: "bytes/1",
    }
}

fn readers() -> Vec<Box<dyn Reader>> {
    vec![
        Box::new(Lines("note")),
        Box::new(Dated("session")),
        Box::new(Lines("memo")),
        Box::new(Fenced("fenced")),
        Box::new(Joined("joined")),
        Box::new(Sourced("sourced")),
        Box::new(Dated(CHAT)),
    ]
}

struct Sourced(&'static str);

impl Reader for Sourced {
    fn kind(&self) -> &'static str {
        self.0
    }

    fn passages(&self, records: &[&[u8]]) -> Vec<Passage> {
        (1..)
            .zip(records)
            .map(|(record, bytes)| {
                let line = String::from_utf8_lossy(bytes);
                let (head, body) = line.trim_end_matches('\n').split_once('|').expect("a head");
                let text = format!("{head}\n{body}");
                Passage {
                    range: RecordRange {
                        first: record,
                        count: 1,
                    },
                    pieces: vec![Piece {
                        start: head.len() + 1,
                        label: "line:".to_owned(),
                    }],
                    ends: vec![text.len()],
                    text,
                    at: None,
                    outline: None,
                }
            })
            .collect()
    }

    fn appends_only(&self) -> bool {
        true
    }
}

fn work_request() -> Work {
    Work {
        chunk: SIZE,
        render: "lines/1".to_owned(),
        workers: 1,
        label_batch: 512,
        kept_unread: Vec::new(),
    }
}

fn index_of(log: &Log) -> Docs {
    let mut index = Docs::default();
    reindex::run(
        &work_request(),
        log,
        log,
        &readers(),
        &tokenizer(),
        &mut index,
    )
    .expect("a run");
    log.reads.borrow_mut().clear();
    index
}

fn request(text: &str) -> Request {
    Request {
        query: Query {
            text: text.to_owned(),
            kinds: Vec::new(),
            apart: Vec::new(),
            entries: None,
        },
        manifest: manifest(),
        chunk: SIZE,
        candidates: 400,
        limits: OFF,
        scope: Vec::new(),
        budget: 100_000,
        apart_budget: 0,
        page: 1,
        at: at(1_700_000_000),
        solo: None,
    }
}

fn of_kinds(text: &str, kinds: &[&str]) -> Request {
    let mut request = request(text);
    request.query.kinds = kinds.iter().map(|kind| (*kind).to_owned()).collect();
    request
}

fn shown(hit: &Hit) -> String {
    if hit.apart {
        format!(
            "=== {}\t{} lines\t{}\n{}",
            hit.found.entry,
            hit.text.lines().count(),
            hit.found.kind,
            hit.text
        )
    } else {
        format!("=== {}\n{}", hit.found.entry, hit.text)
    }
}

fn apart_header(lines: usize) -> usize {
    SHOWN_HEADER + format!("\t{lines} lines\tjoined").len()
}

fn ask_with(
    log: &Log,
    lookup: &dyn Lookup,
    request: &Request,
    kept: &mut dyn QueryLog,
) -> Finished {
    ask_with_rule(log, lookup, request, kept, typo::Rule::OFF)
}

fn default_rule() -> typo::Rule {
    let section = bilbo_search::recall::keys::defaults();
    typo::Rule {
        terms: section.typo_terms.value,
        letters: section.typo_letters.value,
        max_letters: section.typo_max_letters.value,
        two_edits: section.typo_two_edits.value,
    }
}

fn ask_with_rule(
    log: &Log,
    lookup: &dyn Lookup,
    request: &Request,
    kept: &mut dyn QueryLog,
    typos: typo::Rule,
) -> Finished {
    ask_weighted(log, lookup, request, kept, typos, 0.0)
}

fn ask_weighted(
    log: &Log,
    lookup: &dyn Lookup,
    request: &Request,
    kept: &mut dyn QueryLog,
    typos: typo::Rule,
    pair_weight: f64,
) -> Finished {
    run(
        request,
        &Reads {
            entries: log,
            labels: log,
        },
        &readers(),
        &Bytes,
        Access::Read {
            index: lookup,
            rank: &|index, query, limit| {
                let bm25 = Bm25 {
                    index,
                    k1: 1.2,
                    b: 0.75,
                    omit: Omit::default(),
                    batch: 4096,
                    typos,
                    pair_weight,
                };
                Ok(vec![bm25.rank(query, limit)?])
            },
        },
        &shown,
        kept,
    )
}

fn ranks<'a>(
    rankers: &'a [&'a dyn Ranker],
) -> impl Fn(&dyn Lookup, &Query, usize) -> Result<Vec<Ranked>, IndexError> + 'a {
    move |_, query, limit| {
        rankers
            .iter()
            .map(|ranker| ranker.rank(query, limit))
            .collect()
    }
}

fn ask(log: &Log, index: &Docs, request: &Request) -> (Output, Logged) {
    let mut kept = Logged::default();
    let finished = ask_with(log, index, request, &mut kept);
    assert_eq!(finished.unlogged, None);
    (finished.result.expect("a run"), kept)
}

fn fields(kept: &Logged) -> Vec<String> {
    assert_eq!(kept.0.len(), 1, "one line a query: {:?}", kept.0);
    let line = kept.0[0].strip_suffix('\n').expect("a whole line");
    let fields: Vec<String> = line.split('\t').map(str::to_owned).collect();
    assert_eq!(fields.len(), 12, "{line:?}");
    assert_eq!(fields[0], "q5");
    assert_eq!(fields[3], "1234", "whole milliseconds: {line:?}");
    fields
}

fn entries_of(output: &Output) -> Vec<Id> {
    output.hits.iter().map(|hit| hit.found.entry).collect()
}

fn texts(output: &Output) -> Vec<&str> {
    output.hits.iter().map(|hit| hit.text.as_str()).collect()
}

const RELEASE: &str = "release checklist tag the build and publish";
const OTHER: &str = "grocery list bread milk eggs and butter";

fn shelf_of_six() -> Log {
    let mut log = Log::new();
    log.put(1, "note", &[OTHER]);
    log.put(
        2,
        "note",
        &["decided bilbo index format two with a digest field"],
    );
    log.put(3, "note", &["standup moved to thursday morning"]);
    log.put(4, "note", &["the dog needs a walk after lunch today"]);
    log.put(5, "note", &["flight to lisbon leaves at nine"]);
    log.put(6, "note", &["rust borrow checker lifetimes explained"]);
    log
}

fn candidates(index: &Docs, docs: &[u32]) -> Vec<Candidate> {
    Lookup::found(index, docs)
        .expect("rows")
        .into_iter()
        .zip(0..)
        .map(|(found, place)| Candidate {
            found,
            score: 10.0 - place as f32,
        })
        .collect()
}

#[test]
fn last_months_decision_is_found() {
    let log = shelf_of_six();
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &request("bilbo index format"));
    assert_eq!(output.stand, Stand::Current);
    assert_eq!(output.searched, 6);
    assert_eq!(output.left_out, 0);
    assert_eq!(entries_of(&output)[0], id(2));
    assert_eq!(
        output.hits[0].text,
        "decided bilbo index format two with a digest field"
    );
    assert_eq!(output.hits[0].preface, None);
    assert!(!output.hits[0].cut);
}

#[test]
fn a_note_and_a_session_come_back_under_their_kinds() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "session", &[RELEASE]);
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &request("release checklist"));
    let mut kinds: Vec<(&str, Id)> = output
        .hits
        .iter()
        .map(|hit| (hit.found.kind.as_str(), hit.found.entry))
        .collect();
    kinds.sort();
    assert_eq!(kinds, [("note", id(1)), ("session", id(2))]);
    assert!(output.hits.iter().all(|hit| hit.text == RELEASE));
}

#[test]
fn only_a_hit_of_a_kind_that_can_change_as_it_grows_carries_its_capture_label() {
    let mut log = Log::new();
    log.put(1, "fenced", &[RELEASE]);
    log.put(2, "session", &[RELEASE]);
    log.put(3, "note", &[RELEASE]);
    log.put(4, "fenced", &[RELEASE]);
    log.label(1, "file:/home/me/notes/release.md");
    log.label(2, "file:/home/me/sessions/release.jsonl");
    log.label(3, "derive:release");
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &request("release checklist"));
    let mut found: Vec<(Id, Option<&str>)> = output
        .hits
        .iter()
        .map(|hit| {
            let label = hit.capture.as_ref().map(CaptureLabel::as_str);
            (hit.found.entry, label)
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            (id(1), Some("file:/home/me/notes/release.md")),
            (id(2), None),
            (id(3), None),
            (id(4), None),
        ]
    );
}

#[test]
fn a_kind_narrows_the_hits_and_two_kinds_widen_them() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "session", &[RELEASE]);
    log.put(3, "memo", &[RELEASE]);
    log.put(4, "note", &[OTHER]);
    let index = index_of(&log);
    let kinds = |kinds: &[&str]| {
        let (output, _) = ask(&log, &index, &of_kinds("release checklist", kinds));
        let mut found: Vec<String> = output
            .hits
            .iter()
            .map(|hit| hit.found.kind.clone())
            .collect();
        found.sort();
        found
    };
    assert_eq!(kinds(&["note"]), ["note"]);
    assert_eq!(kinds(&["note", "session"]), ["note", "session"]);
    assert_eq!(kinds(&[]), ["memo", "note", "session"]);
    assert!(kinds(&["nothing-of-this-kind"]).is_empty());
}

#[test]
fn a_query_that_matches_nothing_ends_with_no_hit_and_the_count_searched() {
    let log = shelf_of_six();
    let index = index_of(&log);
    for text in ["zzzzzz", "the and of", "what"] {
        let (output, kept) = ask(&log, &index, &request(text));
        assert_eq!(
            output,
            Output {
                hits: Vec::new(),
                searched: 6,
                stand: Stand::Current,
                left_out: 0,
                skipped: Skipped::default(),
                scope: None,
                apart: Vec::new(),
                expanded: Vec::new(),
                corrected: None,
                more: false,
                ended: None,
            },
            "{text}"
        );
        assert_eq!(fields(&kept)[2], "nothing");
    }
}

#[test]
fn a_sessions_hit_opens_with_its_kinds_preface_and_a_notes_with_none() {
    let mut log = Log::new();
    log.put(
        1,
        "session",
        &["unrelated opening line", RELEASE, "closing remark here"],
    );
    log.put(2, "note", &[RELEASE]);
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &request("release checklist"));
    let preface = |entry: Id| {
        output
            .hits
            .iter()
            .find(|hit| hit.found.entry == entry)
            .map(|hit| hit.preface.clone())
    };
    assert_eq!(preface(id(1)), Some(Some("3 records:".to_owned())));
    assert_eq!(preface(id(2)), Some(None));
}

#[test]
fn a_store_with_no_index_is_not_searched() {
    let mut log = shelf_of_six();
    log.changes_fail = true;
    let scripted = Scripted::new(Vec::new());
    let mut kept = Logged::default();
    let finished = run(
        &request("release"),
        &Reads {
            entries: &log,
            labels: &log,
        },
        &readers(),
        &Bytes,
        Access::Read {
            index: &Docs::default(),
            rank: &ranks(&[&scripted]),
        },
        &shown,
        &mut kept,
    );
    let output = finished.result.expect("a run");
    assert_eq!(
        output,
        Output {
            hits: Vec::new(),
            searched: 0,
            stand: Stand::NoIndex,
            left_out: 0,
            skipped: Skipped::default(),
            scope: None,
            apart: Vec::new(),
            expanded: Vec::new(),
            corrected: None,
            more: false,
            ended: None,
        }
    );
    assert_eq!(scripted.calls.get(), 0);
    assert_eq!(fields(&kept)[2], "no-index");
}

#[test]
fn no_index_by_the_callers_word_is_the_no_index_answer_and_the_query_is_logged() {
    let mut log = shelf_of_six();
    log.changes_fail = true;
    let mut kept = Logged::default();
    let finished = run(
        &request("release"),
        &Reads {
            entries: &log,
            labels: &log,
        },
        &[Box::new(Never) as Box<dyn Reader>],
        &Bytes,
        Access::NoIndex,
        &shown,
        &mut kept,
    );
    assert_eq!(finished.unlogged, None);
    assert_eq!(
        finished.result.expect("a run"),
        Output {
            hits: Vec::new(),
            searched: 0,
            stand: Stand::NoIndex,
            left_out: 0,
            skipped: Skipped::default(),
            scope: None,
            apart: Vec::new(),
            expanded: Vec::new(),
            corrected: None,
            more: false,
            ended: None,
        }
    );
    assert!(log.reads.borrow().is_empty());
    assert_eq!(fields(&kept)[2], "no-index");
}

#[test]
fn an_index_of_another_manifest_is_refused_before_any_search() {
    let mut log = shelf_of_six();
    let index = index_of(&log);
    log.changes_fail = true;
    let scripted = Scripted::new(Vec::new());
    let mut other = request("release");
    other.manifest = Manifest::new(
        Size {
            tokens: 32,
            overlap: 8,
        },
        "bytes/1",
        "lines/1",
    );
    let mut kept = Logged::default();
    let finished = run(
        &other,
        &Reads {
            entries: &log,
            labels: &log,
        },
        &readers(),
        &Bytes,
        Access::Read {
            index: &index,
            rank: &ranks(&[&scripted]),
        },
        &shown,
        &mut kept,
    );
    let output = finished.result.expect("a run");
    assert_eq!(output.stand, Stand::OtherManifest);
    assert!(output.hits.is_empty());
    assert_eq!(output.searched, 0);
    assert_eq!(scripted.calls.get(), 0);
    assert_eq!(fields(&kept)[2], "other-manifest");
    other.manifest = Manifest::new(SIZE, "bytes/2", "lines/1");
    let again = run(
        &other,
        &Reads {
            entries: &log,
            labels: &log,
        },
        &readers(),
        &Bytes,
        Access::Read {
            index: &index,
            rank: &ranks(&[&scripted]),
        },
        &shown,
        &mut Logged::default(),
    );
    assert_eq!(again.result.expect("a run").stand, Stand::OtherManifest);
}

#[test]
fn an_index_behind_the_store_is_searched_and_says_by_how_many_entries() {
    let mut log = shelf_of_six();
    let index = index_of(&log);
    log.put(7, "note", &["a newer note about the bilbo release"]);
    log.append(2, &["and a second line about the same format"]);
    log.append(2, &["and a third one"]);
    let (output, _) = ask(&log, &index, &request("bilbo index format"));
    assert_eq!(output.stand, Stand::Behind(2));
    assert_eq!(output.searched, 6);
    assert_eq!(entries_of(&output)[0], id(2));
    assert_eq!(output.left_out, 0);
}

#[test]
fn an_index_of_another_catalog_is_searched_and_every_hit_checked() {
    let mut log = shelf_of_six();
    let index = index_of(&log);
    log.catalog = [9; 16];
    let (output, _) = ask(&log, &index, &request("bilbo index format"));
    assert_eq!(output.stand, Stand::Unknown);
    assert_eq!(entries_of(&output), [id(2)]);
    log.retouch(2, |held| {
        held.generations[0][0] = "decided something else entirely".to_owned();
    });
    let (output, _) = ask(&log, &index, &request("bilbo index format"));
    assert_eq!(output.stand, Stand::Unknown);
    assert!(output.hits.is_empty());
    assert_eq!(output.left_out, 1);
}

#[test]
fn a_session_that_grew_since_still_gives_its_indexed_chunks() {
    let mut log = Log::new();
    log.put(1, "session", &[RELEASE, "second record of this session"]);
    let index = index_of(&log);
    log.append(1, &["a third record that came later on"]);
    let (output, _) = ask(&log, &index, &request("release checklist"));
    assert_eq!(output.stand, Stand::Behind(1));
    assert_eq!(output.left_out, 0);
    assert_eq!(texts(&output), [RELEASE]);
}

#[test]
fn a_note_that_grew_in_place_is_left_out_not_shown_with_other_text() {
    let mut log = Log::new();
    log.put(
        1,
        "fenced",
        &["release checklist opens here", "and goes on"],
    );
    log.put(2, "fenced", &["release checklist of another note"]);
    let index = index_of(&log);
    log.append(1, &["!close"]);
    let (output, _) = ask(&log, &index, &request("release checklist"));
    assert_eq!(output.stand, Stand::Behind(1));
    assert_eq!(entries_of(&output), [id(2)]);
    assert_eq!(output.left_out, 1);
    assert!(output.hits.iter().all(|hit| !hit.text.contains("closed")));
}

#[test]
fn a_hit_of_a_superseded_generation_is_left_out() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &[RELEASE]);
    let index = index_of(&log);
    log.rewrite(1, &[RELEASE]);
    let (output, _) = ask(&log, &index, &request("release checklist"));
    assert_eq!(output.stand, Stand::Behind(1));
    assert_eq!(entries_of(&output), [id(2)]);
    assert_eq!(output.left_out, 1);
}

#[test]
fn a_hit_whose_entry_is_gone_or_whose_kind_no_reader_reads_is_left_out() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &[RELEASE]);
    log.put(3, "unread", &[RELEASE]);
    log.put(4, "note", &[RELEASE]);
    let mut index = Docs::default();
    let mut every = readers();
    every.push(Box::new(Lines("unread")));
    reindex::run(
        &work_request(),
        &log,
        &log,
        &every,
        &tokenizer(),
        &mut index,
    )
    .expect("a run");
    log.remove(1);
    let mut kept = Logged::default();
    let finished = ask_with(&log, &index, &request("release checklist"), &mut kept);
    let output = finished.result.expect("a run");
    assert_eq!(entries_of(&output), [id(2), id(4)]);
    assert_eq!(output.left_out, 2);
}

#[test]
fn an_entry_the_store_cannot_read_back_is_left_out_and_the_rest_come() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &[RELEASE]);
    log.put(3, "note", &[RELEASE]);
    let index = index_of(&log);
    log.retouch(2, |held| held.damaged = true);
    let (output, _) = ask(&log, &index, &request("release checklist"));
    assert_eq!(entries_of(&output), [id(1), id(3)]);
    assert_eq!(output.left_out, 1);
}

#[test]
fn a_hit_that_shows_its_label_is_left_out_when_the_store_cannot_give_it() {
    let mut log = Log::new();
    log.put(1, "fenced", &[RELEASE]);
    log.put(2, "fenced", &[RELEASE]);
    log.put(3, "note", &[RELEASE]);
    let index = index_of(&log);
    log.meta_fails = Some(id(1));
    let (output, _) = ask(&log, &index, &request("release checklist"));
    assert_eq!(entries_of(&output), [id(2), id(3)]);
    assert_eq!(output.left_out, 1);
}

#[test]
fn left_out_hits_make_room_for_the_next_candidates() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &[RELEASE]);
    log.put(3, "note", &[RELEASE]);
    let index = index_of(&log);
    log.retouch(1, |held| held.damaged = true);
    let mut one_hit = request("release checklist");
    one_hit.budget = SHOWN_HEADER + RELEASE.len();
    let (output, _) = ask(&log, &index, &one_hit);
    assert_eq!(entries_of(&output), [id(2)]);
    assert_eq!(output.left_out, 1);
    assert!(!output.hits[0].cut);
}

#[test]
fn a_row_with_impossible_coordinates_is_left_out_and_the_rest_come() {
    let mut log = Log::new();
    for n in 1..=3 {
        log.put(n, "note", &[RELEASE]);
    }
    let mut index = index_of(&log);
    index.rows.sort();
    index.rows[0].first = u64::MAX;
    index.rows[0].count = 2;
    index.rows[0].text = "release checklist release checklist release".to_owned();
    let mut kept = Logged::default();
    let finished = ask_with(&log, &index, &request("release checklist"), &mut kept);
    let output = finished.result.expect("a run");
    assert_eq!(entries_of(&output), [id(2), id(3)]);
    assert_eq!(output.left_out, 1);
    assert_eq!(fields(&kept)[2], "hits");
}

#[test]
fn two_hits_of_one_entry_read_it_once() {
    let mut log = Log::new();
    log.put(
        1,
        "note",
        &[
            "release checklist first part of this note, long enough",
            "release checklist second part of this note, long enough",
        ],
    );
    let index = index_of(&log);
    assert_eq!(index.rows.len(), 2);
    let (output, _) = ask(&log, &index, &request("release checklist"));
    assert_eq!(output.hits.len(), 2);
    assert_eq!(log.reads.borrow().as_slice(), [id(1)]);
}

#[test]
fn only_as_many_entries_are_read_as_the_budget_needs() {
    let mut log = Log::new();
    for n in 1..=5 {
        log.put(n, "note", &[RELEASE]);
    }
    let index = index_of(&log);
    let mut two = request("release checklist");
    two.budget = 2 * (SHOWN_HEADER + RELEASE.len());
    let (output, _) = ask(&log, &index, &two);
    assert_eq!(output.hits.len(), 2);
    assert!(output.hits.iter().all(|hit| !hit.cut));
    assert_eq!(log.reads.borrow().len(), 2);
    log.reads.borrow_mut().clear();
    two.budget += SHOWN_HEADER + 5;
    let (output, _) = ask(&log, &index, &two);
    assert_eq!(output.hits.len(), 3);
    assert!(output.hits[2].cut);
    assert_eq!(log.reads.borrow().len(), 3);
}

#[test]
fn the_cap_and_the_candidates_bound_what_is_read() {
    let mut log = Log::new();
    log.put(
        1,
        "note",
        &[
            "release checklist one of three, long enough to stand alone",
            "release checklist two of three, long enough to stand alone",
            "release checklist three of three, long enough to stand alone",
        ],
    );
    log.put(2, "note", &[RELEASE]);
    let index = index_of(&log);
    assert_eq!(index.rows.len(), 4);
    let scripted = Scripted::new(candidates(&index, &[0, 1, 2, 3]));
    let mut bounded = request("release checklist");
    bounded.limits.per_entry = 1;
    bounded.candidates = 7;
    let mut kept = Logged::default();
    let finished = run(
        &bounded,
        &Reads {
            entries: &log,
            labels: &log,
        },
        &readers(),
        &Bytes,
        Access::Read {
            index: &index,
            rank: &ranks(&[&scripted]),
        },
        &shown,
        &mut kept,
    );
    let output = finished.result.expect("a run");
    assert_eq!(entries_of(&output), [id(1), id(2)]);
    assert_eq!(scripted.limits.borrow().as_slice(), [7]);
    assert_eq!(log.reads.borrow().len(), 2);
    bounded.limits.per_entry = 2;
    let finished = run(
        &bounded,
        &Reads {
            entries: &log,
            labels: &log,
        },
        &readers(),
        &Bytes,
        Access::Read {
            index: &index,
            rank: &ranks(&[&scripted]),
        },
        &shown,
        &mut Logged::default(),
    );
    assert_eq!(
        entries_of(&finished.result.expect("a run")),
        [id(1), id(1), id(2)]
    );
}

#[test]
fn two_rankers_are_fused_in_order() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &[RELEASE]);
    log.put(3, "note", &[RELEASE]);
    let index = index_of(&log);
    let first = Scripted::new(candidates(&index, &[2, 0]));
    let second = Scripted::new(candidates(&index, &[0, 1, 2]));
    let mut kept = Logged::default();
    let finished = run(
        &request("release"),
        &Reads {
            entries: &log,
            labels: &log,
        },
        &readers(),
        &Bytes,
        Access::Read {
            index: &index,
            rank: &ranks(&[&first, &second]),
        },
        &shown,
        &mut kept,
    );
    let output = finished.result.expect("a run");
    assert_eq!(entries_of(&output), [id(3), id(1), id(2)]);
    assert_eq!((first.calls.get(), second.calls.get()), (1, 1));
}

#[test]
fn every_query_is_logged_also_one_that_matches_nothing() {
    let log = shelf_of_six();
    let index = index_of(&log);
    let mut cases = Vec::new();

    let (_, kept) = ask(&log, &index, &request("bilbo index format"));
    cases.push(("hits", kept));
    let (_, kept) = ask(&log, &index, &request("zzzzzz"));
    cases.push(("nothing", kept));

    let mut kept = Logged::default();
    let finished = ask_with(&log, &Docs::default(), &request("index"), &mut kept);
    finished.result.expect("a run");
    cases.push(("no-index", kept));

    let mut other = request("index");
    other.chunk = Size {
        tokens: 128,
        overlap: 8,
    };
    other.manifest = Manifest::new(other.chunk, "bytes/1", "lines/1");
    let mut kept = Logged::default();
    ask_with(&log, &index, &other, &mut kept)
        .result
        .expect("a run");
    cases.push(("other-manifest", kept));

    let mut kept = Logged::default();
    let finished = run(
        &request("index"),
        &Reads {
            entries: &log,
            labels: &log,
        },
        &readers(),
        &Bytes,
        Access::Withheld,
        &shown,
        &mut kept,
    );
    finished.result.expect("a run");
    cases.push(("withheld", kept));

    for (ended, kept) in &cases {
        let fields = fields(kept);
        assert_eq!(&fields[2], ended);
        assert_eq!(fields[1], "1700000000");
    }
    assert_eq!(fields(&cases[0].1)[4], "6");
    assert_eq!(fields(&cases[1].1)[4], "6");
    assert_eq!(fields(&cases[2].1)[4], "0");
    assert!(fields(&cases[0].1)[9].starts_with(&id(2).to_string()));
    assert_eq!(fields(&cases[1].1)[9], "-");
}

#[test]
fn a_log_that_cannot_be_written_changes_neither_hits_nor_outcome() {
    let log = shelf_of_six();
    let index = index_of(&log);
    let asked = request("bilbo index format");
    let kept = ask_with(&log, &index, &asked, &mut Logged::default());
    let broken = ask_with(&log, &index, &asked, &mut Broken);
    assert_eq!(kept.unlogged, None);
    assert_eq!(broken.unlogged.as_deref(), Some("the disk is full"));
    assert_eq!(kept.result.expect("a run"), broken.result.expect("a run"));
}

#[test]
fn a_failed_append_is_reported_beside_an_index_error() {
    let log = shelf_of_six();
    let index = index_of(&log);
    let failing = Failing(&index, "postings");
    let finished = ask_with(&log, &failing, &request("bilbo index format"), &mut Broken);
    assert!(matches!(finished.result, Err(Error::Index(_))));
    assert_eq!(finished.unlogged.as_deref(), Some("the disk is full"));
}

#[test]
fn an_index_that_fails_at_any_read_ends_the_run_with_its_error_and_a_logged_line() {
    let log = shelf_of_six();
    let index = index_of(&log);
    for method in ["position", "totals", "postings", "holding", "found"] {
        let failing = Failing(&index, method);
        let mut kept = Logged::default();
        let finished = ask_with(
            &log,
            &failing,
            &of_kinds("bilbo index format", &["note"]),
            &mut kept,
        );
        let Err(Error::Index(error)) = finished.result else {
            panic!("{method}: an index error");
        };
        assert!(
            error.to_string().contains(&format!("{method} failed")),
            "{method}"
        );
        assert_eq!(finished.unlogged, None);
        let fields = fields(&kept);
        assert_eq!(fields[1], "1700000000", "{method}");
        assert_eq!(fields[2], "failed", "{method}");
        assert_eq!(fields[4], "0", "{method}");
        assert_eq!(fields[9], "-", "{method}");
        assert_eq!(fields[10], "-", "{method}");
        assert_eq!(fields[11], "bilbo index format", "{method}");
    }
    let mut unreadable = shelf_of_six();
    let index = index_of(&unreadable);
    unreadable.changes_fail = true;
    let mut kept = Logged::default();
    let finished = ask_with(&unreadable, &index, &request("index"), &mut kept);
    assert!(matches!(finished.result, Err(Error::Store(_))));
    assert_eq!(fields(&kept)[2], "failed");
}

#[test]
fn an_index_the_caller_withholds_is_not_read_and_the_query_is_logged() {
    let mut log = shelf_of_six();
    log.changes_fail = true;
    let scripted = Scripted::new(Vec::new());
    let mut kept = Logged::default();
    let finished = run(
        &request("release\tchecklist"),
        &Reads {
            entries: &log,
            labels: &log,
        },
        &readers(),
        &Bytes,
        Access::Withheld,
        &shown,
        &mut kept,
    );
    assert_eq!(finished.unlogged, None);
    assert_eq!(
        finished.result.expect("a run"),
        Output {
            hits: Vec::new(),
            searched: 0,
            stand: Stand::Withheld,
            left_out: 0,
            skipped: Skipped::default(),
            scope: None,
            apart: Vec::new(),
            expanded: Vec::new(),
            corrected: None,
            more: false,
            ended: None,
        }
    );
    assert_eq!(scripted.calls.get(), 0);
    assert!(log.reads.borrow().is_empty());
    let fields = fields(&kept);
    assert_eq!(fields[2], "withheld");
    assert_eq!(fields[11], "release\\tchecklist");
}

#[test]
fn the_same_store_and_query_give_the_same_hits_whatever_built_the_index() {
    let mut log = Log::new();
    log.put(1, "session", &[RELEASE, "second record of this session"]);
    log.put(2, "note", &["release notes for the bilbo checklist"]);
    log.put(3, "note", &[OTHER]);
    let mut grown = Docs::default();
    let steps = |log: &Log, index: &mut Docs| {
        let manifest = manifest();
        let Plan::Work(job) = update::plan(&manifest, 3, log, index).expect("a plan") else {
            return;
        };
        update::apply(
            job,
            &work_request(),
            log,
            log,
            &readers(),
            &tokenizer(),
            index,
        )
        .expect("a run");
    };
    steps(&log, &mut grown);
    log.append(1, &["release checklist again, a third record here"]);
    steps(&log, &mut grown);
    log.put(4, "memo", &["checklist for the release of memo kind"]);
    log.rewrite(3, &["grocery list release checklist bread"]);
    steps(&log, &mut grown);
    log.append(2, &["one more line on the release checklist"]);
    steps(&log, &mut grown);
    let rebuilt = index_of(&log);
    assert_eq!(grown.sorted(), rebuilt.sorted());
    for text in [
        "release checklist",
        "bilbo",
        "grocery bread",
        "memo kind release",
    ] {
        let (from_grown, _) = ask(&log, &grown, &request(text));
        let (from_rebuilt, _) = ask(&log, &rebuilt, &request(text));
        assert_eq!(from_grown, from_rebuilt, "{text}");
        assert!(!from_grown.hits.is_empty(), "{text}");
    }
}

#[test]
fn the_use_case_reads_no_clock() {
    let log = shelf_of_six();
    let index = index_of(&log);
    let mut early = request("bilbo index format");
    early.at = at(42);
    let (_, kept) = ask(&log, &index, &early);
    assert_eq!(fields(&kept)[1], "42");
    let mut late = request("bilbo index format");
    late.at = at(4_000_000_000);
    let (_, kept) = ask(&log, &index, &late);
    assert_eq!(fields(&kept)[1], "4000000000");
}

#[test]
fn the_logged_milliseconds_are_asked_for_after_the_hits_are_read() {
    struct Read<'a>(&'a Log, Logged);
    impl QueryLog for Read<'_> {
        fn elapsed(&self) -> Duration {
            Duration::from_millis(self.0.reads.borrow().len() as u64)
        }

        fn append(&mut self, line: &str) -> std::io::Result<()> {
            self.1.append(line)
        }
    }
    let log = shelf_of_six();
    let index = index_of(&log);
    log.reads.borrow_mut().clear();
    let mut kept = Read(&log, Logged::default());
    let finished = ask_with(&log, &index, &request("bilbo index format"), &mut kept);
    assert!(!finished.result.expect("a run").hits.is_empty());
    let reads = log.reads.borrow().len();
    assert!(reads > 0);
    assert_eq!(kept.1.0[0].split('\t').nth(3), Some(&*reads.to_string()));
}

#[test]
fn a_portuguese_query_ranks_by_its_content_words() {
    let mut log = Log::new();
    log.put(1, "note", &["a tarifa da luz subiu"]);
    log.put(2, "note", &["que pelo nas que pelo nas"]);
    log.put(3, "note", &[OTHER]);
    let index = index_of(&log);
    let hits = |languages: &[Language], detect: Option<&dyn Detect>| {
        let bm25 = Bm25 {
            index: &index,
            k1: 1.2,
            b: 0.75,
            omit: Omit {
                words: &[],
                languages,
                detect,
            },
            batch: 4096,
            typos: typo::Rule::OFF,
            pair_weight: 0.0,
        };
        let mut kept = Logged::default();
        let finished = run(
            &request("que pelo nas sobre a tarifa luz"),
            &Reads {
                entries: &log,
                labels: &log,
            },
            &readers(),
            &Bytes,
            Access::Read {
                index: &index,
                rank: &ranks(&[&bm25]),
            },
            &shown,
            &mut kept,
        );
        entries_of(&finished.result.expect("a run"))
    };
    let language = Language::of("pt").expect("a Portuguese language");
    let portuguese = [language];
    let says = Says(Some(language));
    assert!(hits(&portuguese, None).contains(&id(2)));
    assert_eq!(hits(&portuguese, Some(&says)), [id(1)]);
    assert!(hits(&portuguese, Some(&Says(None))).contains(&id(2)));
    assert!(hits(&[], Some(&says)).contains(&id(2)));
}

fn passed(copies: u64, parts: u64, capped: u64) -> Skipped {
    Skipped {
        copies,
        parts,
        capped,
    }
}

fn words(prefix: &str, count: usize) -> String {
    (1..=count)
        .map(|n| {
            if n % 3 == 1 {
                format!("release {prefix}{n:02}")
            } else {
                format!("{prefix}{n:02}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn what_was_passed_over_is_counted_by_reason() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &[RELEASE]);
    log.put(3, "note", &[&words("a", 20)]);
    let index = index_of(&log);
    assert_eq!(
        index.rows.iter().filter(|row| row.entry == id(3)).count(),
        3
    );
    let mut limited = request("release checklist");
    limited.limits = PASS;
    let (output, _) = ask(&log, &index, &limited);
    assert_eq!(output.skipped, passed(1, 1, 0));
    assert_eq!(output.hits.len(), 3);
}

#[test]
fn an_equal_chunk_is_passed_over_and_its_entry_never_read() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &[RELEASE]);
    let index = index_of(&log);
    let mut limited = request("release checklist");
    limited.limits = PASS;
    let (output, _) = ask(&log, &index, &limited);
    assert_eq!(entries_of(&output), [id(1)]);
    assert_eq!(log.reads.borrow().as_slice(), [id(1)]);
    assert_eq!(output.skipped.copies, 1);
}

#[test]
fn a_hit_passed_over_makes_room_for_the_next_candidate() {
    let mut log = Log::new();
    let later = [
        "release checklist for the quarterly planning review meeting agenda",
        "release checklist for the yearly budget review meeting minutes",
    ];
    for n in 1..=3 {
        log.put(n, "note", &[RELEASE]);
    }
    log.put(4, "note", &[later[0]]);
    log.put(5, "note", &[later[1]]);
    let index = index_of(&log);
    let mut limited = request("release checklist");
    limited.limits = PASS;
    limited.budget = 3 * SHOWN_HEADER + RELEASE.len() + later[0].len() + later[1].len();
    let (output, _) = ask(&log, &index, &limited);
    let mut found = entries_of(&output);
    found.sort();
    assert_eq!(found, [id(1), id(4), id(5)]);
    assert!(output.hits.iter().all(|hit| !hit.cut));
    assert_eq!(output.skipped.copies, 2);
}

#[test]
fn a_cut_hit_that_repeats_a_hit_above_is_not_printed_and_the_next_is_tried() {
    let a = "a1 b2 c3 d4 e5 f6";
    let b = "a1 b2 c3 d4 e5 f6 x1 y1 z1 x2 y2 z2 x3 y3 z3 x4 y4 z4 x5 y5";
    let c = "u1 v2 w3 q4 r5 s6";
    let mut log = Log::new();
    log.put(1, "note", &[a]);
    log.put(2, "note", &[b]);
    log.put(3, "note", &[c]);
    let index = index_of(&log);
    let scripted = Scripted::new(candidates(&index, &[0, 1, 2]));
    let mut limited = request("unused");
    limited.limits = PASS;
    limited.budget = 2 * SHOWN_HEADER + a.len() + 24;
    let finished = run(
        &limited,
        &Reads {
            entries: &log,
            labels: &log,
        },
        &readers(),
        &Bytes,
        Access::Read {
            index: &index,
            rank: &ranks(&[&scripted]),
        },
        &shown,
        &mut Logged::default(),
    );
    let output = finished.result.expect("a run");
    assert_eq!(entries_of(&output), [id(1), id(3)]);
    assert_eq!(output.skipped, passed(1, 0, 0));
}

#[test]
fn no_record_is_in_more_than_two_hits_of_its_entry() {
    let long = words("l", 22);
    let records = [words("a", 9), long, words("c", 9)];
    let mut log = Log::new();
    log.put(
        1,
        "joined",
        &[
            records[0].as_str(),
            records[1].as_str(),
            records[2].as_str(),
        ],
    );
    let index = index_of(&log);
    let ranges: Vec<(u64, u64)> = index
        .rows
        .iter()
        .map(|row| (row.first, row.first + row.count - 1))
        .collect();
    assert!(
        ranges.contains(&(1, 2)) && ranges.contains(&(2, 2)) && ranges.contains(&(2, 3)),
        "{ranges:?}"
    );
    let mut limited = request("release");
    limited.limits = PASS;
    let (output, _) = ask(&log, &index, &limited);
    for record in 1..=3 {
        let holding = output
            .hits
            .iter()
            .filter(|hit| {
                let range = hit.found.extent.records;
                (range.first..range.first + range.count).contains(&record)
            })
            .count();
        assert!(holding <= 2, "record {record} is in {holding} hits");
    }
    assert!(output.skipped.parts > 0);
}

#[test]
fn a_hit_whose_short_id_another_entry_shares_is_marked() {
    let mut first = [0u8; 16];
    first[0] = 1;
    first[15] = 5;
    let mut second = first;
    second[0] = 2;
    let mut log = Log::new();
    log.put_id(Id::from_bytes(first), "note", &["release checklist one"]);
    log.put_id(Id::from_bytes(second), "note", &["release checklist two"]);
    log.put(6, "note", &["release checklist three"]);
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &request("release checklist"));
    assert_eq!(output.hits.len(), 3);
    for hit in &output.hits {
        let shares = hit.found.entry != id(6);
        assert_eq!(hit.shared_short, shares, "{}", hit.found.entry);
    }
}

#[test]
fn a_hit_apart_whose_short_id_another_entry_shares_is_marked() {
    let mut first = [0u8; 16];
    first[0] = 1;
    first[15] = 5;
    let mut second = first;
    second[0] = 2;
    let mut log = Log::new();
    log.put_id(Id::from_bytes(first), "joined", &["release checklist one"]);
    log.put_id(Id::from_bytes(second), "joined", &["release checklist two"]);
    log.put(6, "joined", &["release checklist three"]);
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &with_apart("release checklist"));
    assert_eq!(output.apart.len(), 3);
    for hit in &output.apart {
        let shares = hit.found.entry != id(6);
        assert_eq!(hit.shared_short, shares, "{}", hit.found.entry);
    }
}

#[test]
fn an_entry_apart_that_ends_in_a_hits_short_id_makes_its_ref_whole_and_moves_nothing_else() {
    let mut picked = [0u8; 16];
    picked[0] = 1;
    picked[15] = 5;
    let mut alike = picked;
    alike[0] = 2;
    let log_of = |apart: bool| {
        let mut log = Log::new();
        log.put_id(Id::from_bytes(picked), "note", &["release checklist one"]);
        log.put(6, "note", &["release checklist two and more"]);
        log.put(7, "note", &["release checklist three"]);
        if apart {
            log.put_id(Id::from_bytes(alike), "joined", &["unrelated words only"]);
        }
        log
    };
    let ranked = |index: &Docs| {
        let bm25 = Bm25 {
            index,
            k1: 1.2,
            b: 0.75,
            omit: Omit::default(),
            batch: 4096,
            typos: typo::Rule::OFF,
            pair_weight: 0.0,
        };
        let found = bm25
            .rank(&with_apart("release checklist").query, 10)
            .expect("a ranking")
            .candidates;
        found
            .iter()
            .map(|candidate| {
                (
                    candidate.found.entry,
                    candidate.found.extent,
                    candidate.score.to_bits(),
                )
            })
            .collect::<Vec<_>>()
    };
    let without = log_of(false);
    let with = log_of(true);
    let (index_without, index_with) = (index_of(&without), index_of(&with));
    assert_eq!(ranked(&index_without), ranked(&index_with));
    let (before, _) = ask(&without, &index_without, &with_apart("release checklist"));
    let (after, _) = ask(&with, &index_with, &with_apart("release checklist"));
    assert_eq!(before.hits.len(), 3);
    assert_eq!(before.hits.len(), after.hits.len());
    assert!(after.apart.is_empty());
    for (one, other) in before.hits.iter().zip(&after.hits) {
        assert_eq!(
            (&one.found, &one.preface, &one.text, one.cut),
            (&other.found, &other.preface, &other.text, other.cut)
        );
        assert!(!one.apart && !other.apart);
        assert!(!one.shared_short);
        assert_eq!(
            other.shared_short,
            other.found.entry == Id::from_bytes(picked)
        );
    }
}

#[test]
fn the_short_ids_are_looked_up_once_a_recall_and_never_with_no_candidate() {
    let mut log = Log::new();
    for n in 1..=5u8 {
        let records: Vec<String> = (0..4)
            .map(|k| format!("release checklist {}", words(&format!("e{n}k{k}"), 4)))
            .collect();
        let records: Vec<&str> = records.iter().map(String::as_str).collect();
        log.put(n, "note", &records);
    }
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &request("release checklist"));
    assert_eq!(output.hits.len(), 20);
    assert_eq!(log.shorts.borrow().as_slice(), [5]);
    log.shorts.borrow_mut().clear();
    let (output, _) = ask(&log, &index, &request("zzzzqqqq"));
    assert!(output.hits.is_empty());
    assert!(log.shorts.borrow().is_empty());
}

fn scoped(text: &str, values: &[&str]) -> Request {
    let mut request = request(text);
    request.scope = values.iter().map(|value| (*value).to_owned()).collect();
    request
}

fn shelf_of_places() -> Log {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &[RELEASE]);
    log.put(3, "session", &[RELEASE]);
    log.put(4, "memo", &[RELEASE]);
    log.label(1, "file:/home/me/src/shed");
    log.label(2, "file:/home/me/src/garden");
    log.label(3, "file:/home/me/src/shed");
    log
}

#[test]
fn a_scope_narrows_the_hits_to_the_entries_it_names() {
    let log = shelf_of_places();
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &scoped("release checklist", &["garden"]));
    assert_eq!(entries_of(&output), [id(2)]);
    let (output, _) = ask(
        &log,
        &index,
        &scoped("release checklist", &["shed", "garden"]),
    );
    let mut found = entries_of(&output);
    found.sort();
    assert_eq!(found, [id(1), id(2), id(3)]);
    let (output, _) = ask(&log, &index, &request("release checklist"));
    assert_eq!(output.hits.len(), 4);
    assert_eq!(output.scope, None);
}

#[test]
fn recall_in_a_tag_keeps_the_search_to_its_carriers_when_the_index_cannot_be_compared() {
    let mut log = Log::new();
    for n in 1..=4 {
        log.put(n, "note", &[RELEASE]);
    }
    log.tag(1, "shed");
    log.tag(2, "shed");
    log.belong(3, 1);
    log.label(4, "file:/home/me/src/shed");
    let index = index_of(&log);
    log.catalog = [9; 16];
    let (output, _) = ask(&log, &index, &scoped("release checklist", &["tag:shed"]));
    assert_eq!(output.stand, Stand::Unknown);
    let mut found = entries_of(&output);
    found.sort();
    assert_eq!(found, [id(1), id(2), id(3)]);
    let scope = output.scope.expect("a scope");
    assert_eq!(scope.kept, 3);
    assert!(!scope.worded);
}

#[test]
fn recall_in_a_tag_and_in_words_add_up() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &[RELEASE]);
    log.put(3, "note", &[RELEASE]);
    log.tag(1, "shed");
    log.label(2, "file:/home/me/src/garden");
    let index = index_of(&log);
    let (output, _) = ask(
        &log,
        &index,
        &scoped("release checklist", &["tag:shed", "garden"]),
    );
    let mut found = entries_of(&output);
    found.sort();
    assert_eq!(found, [id(1), id(2)]);
}

#[test]
fn a_scope_that_names_nothing_searches_nothing() {
    let log = shelf_of_places();
    let index = index_of(&log);
    let scripted = Scripted::new(candidates(&index, &[0, 1]));
    let mut kept = Logged::default();
    let finished = run(
        &scoped("release", &["greenhouse"]),
        &Reads {
            entries: &log,
            labels: &log,
        },
        &readers(),
        &Bytes,
        Access::Read {
            index: &index,
            rank: &ranks(&[&scripted]),
        },
        &shown,
        &mut kept,
    );
    let output = finished.result.expect("a run");
    assert_eq!(scripted.calls.get(), 0);
    assert!(output.hits.is_empty());
    assert_eq!(output.searched, 0);
    assert_eq!(
        output.scope,
        Some(Scoped {
            kept: 0,
            unnamed: vec![("greenhouse".to_owned(), Unnamed::Nothing)],
            worded: true,
            best: 0,
            outside: BTreeMap::new(),
        })
    );
    assert_eq!(fields(&kept)[2], "nothing");
}

#[test]
fn a_label_is_found_by_its_first_64_words_and_a_longer_value_names_nothing() {
    let words = |count: usize| {
        (0..count)
            .map(|n| format!("w{n}"))
            .collect::<Vec<_>>()
            .join("/")
    };
    let long = words(70);
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.label(1, &long);
    let index = index_of(&log);
    assert_eq!(
        log.filed.borrow()[&id(1)],
        [(long.clone(), label_words(&long)[..MAX_LABEL_WORDS].to_vec())]
    );
    let (output, _) = ask(&log, &index, &scoped("release checklist", &[&long]));
    assert!(output.hits.is_empty());
    assert_eq!(
        output.scope,
        Some(Scoped {
            kept: 0,
            unnamed: vec![(long.clone(), Unnamed::Nothing)],
            worded: true,
            best: 0,
            outside: BTreeMap::new(),
        })
    );
    assert_eq!(log.asked_words.borrow().last().map(Vec::len), Some(70));
    let (output, _) = ask(
        &log,
        &index,
        &scoped("release checklist", &[&words(MAX_LABEL_WORDS)]),
    );
    assert_eq!(entries_of(&output), [id(1)]);
}

#[test]
fn the_best_matches_outside_a_scope_are_counted_by_kind() {
    let log = shelf_of_places();
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &scoped("release checklist", &["garden"]));
    let scope = output.scope.expect("a scope");
    assert_eq!((scope.kept, scope.best), (1, 4));
    assert_eq!(
        scope.outside,
        BTreeMap::from([
            ("memo".to_owned(), 1),
            ("note".to_owned(), 1),
            ("session".to_owned(), 1)
        ])
    );
    let (output, _) = ask(&log, &index, &scoped("release checklist", &["shed"]));
    let scope = output.scope.expect("a scope");
    assert_eq!((scope.kept, scope.best), (2, 4));
    assert_eq!(
        scope.outside,
        BTreeMap::from([("memo".to_owned(), 1), ("note".to_owned(), 1)])
    );
}

#[test]
fn a_kind_narrows_a_scope() {
    let log = shelf_of_places();
    let index = index_of(&log);
    let mut both = scoped("release checklist", &["shed", &id(4).to_string()]);
    both.query.kinds = vec!["note".to_owned()];
    let (output, _) = ask(&log, &index, &both);
    assert_eq!(entries_of(&output), [id(1)]);
    let scope = output.scope.expect("a scope");
    assert_eq!((scope.kept, scope.best), (3, 2));
    assert_eq!(scope.outside, BTreeMap::from([("note".to_owned(), 1)]));
}

#[test]
fn an_id_takes_a_sessions_subagents() {
    let mut log = shelf_of_places();
    log.put(5, "session", &[RELEASE]);
    log.put(6, "session", &[RELEASE]);
    log.belong(5, 3);
    log.belong(6, 5);
    let index = index_of(&log);
    let (output, _) = ask(
        &log,
        &index,
        &scoped("release checklist", &[&id(3).to_string()]),
    );
    let mut found = entries_of(&output);
    found.sort();
    assert_eq!(found, [id(3), id(5), id(6)]);
    assert_eq!(log.asked_belonging.borrow().as_slice(), [vec![id(3)]]);
}

#[test]
fn a_scope_says_whether_words_were_asked() {
    let log = shelf_of_places();
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &scoped("release checklist", &["garden"]));
    assert!(output.scope.expect("a scope").worded);
    let (output, _) = ask(
        &log,
        &index,
        &scoped("release checklist", &[&id(2).to_string()]),
    );
    assert!(!output.scope.expect("a scope").worded);
}

#[test]
fn the_query_log_holds_the_values_and_how_many_entries_they_named() {
    let log = shelf_of_places();
    let index = index_of(&log);
    let (_, kept) = ask(
        &log,
        &index,
        &scoped("release checklist", &["shed", "garden"]),
    );
    let line = fields(&kept);
    assert_eq!(line[6], "shed,garden");
    assert_eq!(line[7], "3");
    let (_, kept) = ask(&log, &index, &scoped("release checklist", &["nowhere"]));
    let line = fields(&kept);
    assert_eq!(
        (line[2].as_str(), line[6].as_str(), line[7].as_str()),
        ("nothing", "nowhere", "0")
    );
    let (_, kept) = ask(&log, &index, &request("release checklist"));
    let line = fields(&kept);
    assert_eq!((line[6].as_str(), line[7].as_str()), ("-", "-"));
    let mut kept = Logged::default();
    let finished = run(
        &scoped("release checklist", &["shed", "garden"]),
        &Reads {
            entries: &log,
            labels: &log,
        },
        &readers(),
        &Bytes,
        Access::NoIndex,
        &shown,
        &mut kept,
    );
    assert!(finished.result.is_ok());
    let line = fields(&kept);
    assert_eq!(
        (line[2].as_str(), line[6].as_str(), line[7].as_str()),
        ("no-index", "shed,garden", "-")
    );
}

#[test]
fn a_store_that_fails_while_a_scope_resolves_ends_the_run_logged() {
    let log = shelf_of_places();
    let index = index_of(&log);
    log.labels_fail.set(true);
    let mut kept = Logged::default();
    let finished = ask_with(
        &log,
        &index,
        &scoped("release checklist", &["shed"]),
        &mut kept,
    );
    assert!(matches!(finished.result, Err(Error::Store(_))));
    let line = fields(&kept);
    assert_eq!(
        (line[2].as_str(), line[6].as_str(), line[7].as_str()),
        ("failed", "shed", "-")
    );
}

#[test]
fn a_word_taken_for_a_typo_is_in_the_output_and_in_the_log() {
    let mut log = Log::new();
    log.put(1, "note", &["carrot soup for the dinner"]);
    log.put(2, "note", &[OTHER]);
    let index = index_of(&log);
    let mut kept = Logged::default();
    let finished = ask_with_rule(
        &log,
        &index,
        &request("carot soup"),
        &mut kept,
        default_rule(),
    );
    let output = finished.result.expect("a run");
    assert_eq!(entries_of(&output), [id(1)]);
    assert_eq!(
        output.expanded,
        [Expanded {
            term: "carot".to_owned(),
            near: vec!["carrot".to_owned()],
        }]
    );
    let line = fields(&kept);
    assert_eq!(line[2], "hits");
    assert_eq!(line[10], "carot>carrot");
    assert_eq!(line[11], "carot soup");
    let mut kept = Logged::default();
    let finished = ask_with_rule(
        &log,
        &index,
        &request("carrot soup"),
        &mut kept,
        default_rule(),
    );
    assert_eq!(finished.result.expect("a run").expanded, []);
    assert_eq!(fields(&kept)[10], "-");
    let mut kept = Logged::default();
    let finished = ask_with_rule(
        &log,
        &index,
        &request("carot soup"),
        &mut kept,
        typo::Rule::OFF,
    );
    assert_eq!(finished.result.expect("a run").expanded, []);
    assert_eq!(fields(&kept)[10], "-");
}

#[test]
fn a_near_that_fails_ends_the_run_as_failed() {
    let mut log = Log::new();
    log.put(1, "note", &["carrot soup for the dinner"]);
    let index = index_of(&log);
    let failing = Failing(&index, "near");
    let mut kept = Logged::default();
    let finished = ask_with_rule(&log, &failing, &request("carot"), &mut kept, default_rule());
    let Err(Error::Index(error)) = finished.result else {
        panic!("an index error");
    };
    assert!(error.to_string().contains("near failed"));
    let line = fields(&kept);
    assert_eq!(line[2], "failed");
    assert_eq!(line[10], "-");
    assert_eq!(line[11], "carot");
    let mut kept = Logged::default();
    let finished = ask_with_rule(
        &log,
        &failing,
        &request("carrot"),
        &mut kept,
        default_rule(),
    );
    assert!(finished.result.is_ok());
}

fn pair_shelf() -> Log {
    let mut log = Log::new();
    log.put(1, "note", &["beta alpha"]);
    log.put(2, "note", &["alpha beta filler"]);
    log.put(3, "note", &[OTHER]);
    log.put(4, "note", &[RELEASE]);
    log
}

#[test]
fn words_in_a_row_come_first_when_the_pair_weight_is_set() {
    let log = pair_shelf();
    let index = index_of(&log);
    let order = |weight: f64| {
        let mut kept = Logged::default();
        let finished = ask_weighted(
            &log,
            &index,
            &request("alpha beta"),
            &mut kept,
            typo::Rule::OFF,
            weight,
        );
        entries_of(&finished.result.expect("a run"))
    };
    assert_eq!(order(0.0), [id(1), id(2)]);
    assert!(index.pairs_asked.borrow().is_empty());
    assert_eq!(order(0.25), [id(2), id(1)]);
    assert_eq!(
        index.pairs_asked.borrow().as_slice(),
        [("alpha".to_owned(), "beta".to_owned())]
    );
}

#[test]
fn a_pairs_that_fails_ends_the_run_as_failed() {
    let log = pair_shelf();
    let index = index_of(&log);
    let failing = Failing(&index, "pairs");
    let mut kept = Logged::default();
    let finished = ask_weighted(
        &log,
        &failing,
        &request("alpha beta"),
        &mut kept,
        typo::Rule::OFF,
        0.25,
    );
    let Err(Error::Index(error)) = finished.result else {
        panic!("an index error");
    };
    assert!(error.to_string().contains("pairs failed"));
    let line = fields(&kept);
    assert_eq!(line[2], "failed");
    assert_eq!(line[11], "alpha beta");
    let mut kept = Logged::default();
    let finished = ask_weighted(
        &log,
        &failing,
        &request("alpha beta"),
        &mut kept,
        typo::Rule::OFF,
        0.0,
    );
    assert!(finished.result.is_ok());
}

const ALONE: [&str; 2] = ["release checklist alpha", "second line here release"];

fn with_apart(text: &str) -> Request {
    let mut request = request(text);
    request.query.apart = vec!["joined".to_owned()];
    request.apart_budget = 100_000;
    request
}

fn apart_entries(output: &Output) -> Vec<Id> {
    output.apart.iter().map(|hit| hit.found.entry).collect()
}

fn cost(hits: &[Hit]) -> usize {
    hits.iter().map(|hit| shown(hit).len()).sum()
}

fn notes_and_apart(notes: u8, apart: u8) -> Log {
    let mut log = Log::new();
    for n in 1..=notes {
        log.put(n, "note", &[RELEASE]);
    }
    for n in 1..=apart {
        log.put(10 + n, "joined", &ALONE);
    }
    log
}

#[test]
fn a_kind_listed_apart_is_answered_in_a_second_list_with_its_own_room() {
    let log = notes_and_apart(2, 2);
    let index = index_of(&log);
    let mut asked = with_apart("release checklist");
    asked.budget = 2 * (SHOWN_HEADER + RELEASE.len());
    asked.apart_budget = 2 * (apart_header(2) + ALONE.join("\n").len());
    let (output, _) = ask(&log, &index, &asked);
    assert_eq!(entries_of(&output), [id(1), id(2)]);
    assert_eq!(apart_entries(&output), [id(11), id(12)]);
    assert!(output.hits.iter().all(|hit| !hit.apart));
    assert!(output.apart.iter().all(|hit| hit.apart));
    assert!(output.hits.iter().all(|hit| hit.found.kind == "note"));
    assert!(output.apart.iter().all(|hit| hit.found.kind == "joined"));
    assert!(cost(&output.hits) <= asked.budget);
    assert!(cost(&output.apart) <= asked.apart_budget);
}

#[test]
fn documents_apart_never_move_the_main_list_and_are_ranked_among_themselves() {
    const MAIN: [&str; 3] = [
        "release qa qb qc qd",
        "release zeta zeta qa",
        "release release zeta zeta qa",
    ];
    const APART: [&str; 3] = [
        "release release release zeta qa qb qc qd qe",
        "release release zeta qa qb qc qd",
        "release release release zeta qa",
    ];
    let log_of = |main: bool, apart: bool| {
        let mut log = Log::new();
        if main {
            for (n, text) in MAIN.iter().enumerate() {
                log.put(n as u8 + 1, "note", &[text]);
            }
        }
        if apart {
            for (n, text) in APART.iter().enumerate() {
                log.put(n as u8 + 11, "joined", &[text]);
            }
        }
        log
    };
    let run = |log: &Log| {
        let index = index_of(log);
        ask(log, &index, &with_apart("release zeta")).0
    };
    let both = run(&log_of(true, true));
    let main = run(&log_of(true, false));
    let apart = run(&log_of(false, true));
    assert_eq!(entries_of(&main), [id(2), id(3), id(1)]);
    assert_eq!(apart_entries(&apart), [id(13), id(11), id(12)]);
    assert_eq!(both.hits, main.hits);
    assert_eq!(both.apart, apart.apart);
}

#[test]
fn a_length_that_fails_ends_the_run_as_failed() {
    let log = notes_and_apart(2, 2);
    let index = index_of(&log);
    let failing = Failing(&index, "length");
    let mut kept = Logged::default();
    let finished = ask_with(&log, &failing, &with_apart("release checklist"), &mut kept);
    let Err(Error::Index(error)) = finished.result else {
        panic!("an index error");
    };
    assert!(error.to_string().contains("length failed"));
    assert_eq!(fields(&kept)[2], "failed");
}

#[test]
fn a_kind_not_listed_apart_stays_in_the_one_list() {
    let log = notes_and_apart(2, 2);
    let index = index_of(&log);
    let mut asked = request("release checklist");
    asked.apart_budget = 100_000;
    let (output, _) = ask(&log, &index, &asked);
    assert_eq!(output.hits.len(), 4);
    assert!(output.apart.is_empty());
    assert!(output.hits.iter().all(|hit| !hit.apart));
}

#[test]
fn the_main_list_takes_the_room_apart_when_nothing_apart_matches() {
    let one = SHOWN_HEADER + RELEASE.len();
    let rooms = |mut asked: Request| {
        asked.budget = one;
        asked.apart_budget = 2 * one;
        asked
    };
    let run = |log: &Log, asked: Request| ask(log, &index_of(log), &rooms(asked)).0;
    let both = notes_and_apart(5, 2);
    let mut main_kind = with_apart("release checklist");
    main_kind.query.kinds = vec!["note".to_owned()];
    for output in [
        run(&notes_and_apart(5, 0), with_apart("release checklist")),
        run(&notes_and_apart(5, 0), request("release checklist")),
        run(&both, with_apart("build publish")),
        run(&both, main_kind),
    ] {
        assert_eq!(output.hits.len(), 3);
        assert!(output.apart.is_empty());
        assert_eq!(cost(&output.hits), 3 * one);
    }
    let some_matching = run(&both, with_apart("release checklist"));
    assert_eq!(some_matching.hits.len(), 1);
    assert!(!some_matching.apart.is_empty());
    let mut left_out = notes_and_apart(5, 1);
    let index = index_of(&left_out);
    left_out.retouch(11, |held| held.damaged = true);
    let (output, _) = ask(&left_out, &index, &rooms(with_apart("release checklist")));
    assert_eq!(output.hits.len(), 1);
    assert!(output.apart.is_empty());
    assert_eq!(output.left_out, 1);
}

#[test]
fn the_room_of_one_list_never_moves_to_the_other_while_both_have_candidates() {
    let log = notes_and_apart(12, 12);
    let index = index_of(&log);
    let run = |budget: usize, apart_budget: usize| {
        let mut asked = with_apart("release checklist");
        asked.budget = budget;
        asked.apart_budget = apart_budget;
        ask(&log, &index, &asked).0
    };
    let main = run(256, 256).hits;
    assert!(!main.is_empty());
    for apart_budget in [256, 2500, 100_000] {
        assert_eq!(run(256, apart_budget).hits, main, "{apart_budget}");
    }
    let apart = run(256, 256).apart;
    assert!(!apart.is_empty());
    for budget in [256, 100_000] {
        assert_eq!(run(budget, 256).apart, apart, "{budget}");
    }
}

#[test]
fn the_last_hit_of_each_list_is_cut_to_its_own_room() {
    let log = notes_and_apart(5, 5);
    let index = index_of(&log);
    let mut asked = with_apart("release checklist");
    asked.budget = 2 * (SHOWN_HEADER + RELEASE.len()) + SHOWN_HEADER + 5;
    asked.apart_budget =
        2 * (apart_header(2) + ALONE.join("\n").len()) + apart_header(2) + ALONE[0].len() + 3;
    let (output, _) = ask(&log, &index, &asked);
    assert_eq!(output.hits.len(), 3);
    assert_eq!(output.apart.len(), 3);
    assert_eq!(
        output.hits.iter().map(|hit| hit.cut).collect::<Vec<_>>(),
        [false, false, true]
    );
    assert_eq!(
        output.apart.iter().map(|hit| hit.cut).collect::<Vec<_>>(),
        [false, false, true]
    );
    assert_eq!(cost(&output.hits), asked.budget);
    assert_eq!(cost(&output.apart), asked.apart_budget);
}

#[test]
fn an_apart_budget_of_zero_reads_nothing_apart_and_keeps_it_out_of_the_main_list() {
    let log = notes_and_apart(2, 2);
    let index = index_of(&log);
    let mut asked = with_apart("release checklist");
    asked.apart_budget = 0;
    let (output, _) = ask(&log, &index, &asked);
    assert!(output.apart.is_empty());
    assert_eq!(entries_of(&output), [id(1), id(2)]);
    assert!(
        log.reads
            .borrow()
            .iter()
            .all(|read| *read != id(11) && *read != id(12))
    );
}

#[test]
fn a_hit_apart_that_repeats_a_hit_above_it_is_passed_over() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "joined", &["zzz", RELEASE]);
    let index = index_of(&log);
    let mut asked = with_apart("release checklist");
    asked.limits = PASS;
    let (output, _) = ask(&log, &index, &asked);
    assert_eq!(entries_of(&output), [id(1)]);
    assert!(output.apart.is_empty());
    assert_eq!(output.skipped.copies, 1);

    let mut log = Log::new();
    log.put(1, "joined", &["zzz", RELEASE]);
    log.put(2, "joined", &["zzz", RELEASE]);
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &asked);
    assert!(output.hits.is_empty());
    assert_eq!(apart_entries(&output), [id(1)]);
    assert_eq!(output.skipped.copies, 1);

    let mut log = Log::new();
    log.put(
        1,
        "joined",
        &["zzz", "release alpha beta gamma delta epsilon"],
    );
    log.put(2, "joined", &["zzz", "release eta theta iota kappa lambda"]);
    let index = index_of(&log);
    let (output, _) = ask(&log, &index, &asked);
    assert_eq!(apart_entries(&output), [id(1), id(2)]);
    assert_eq!(output.skipped.copies, 0);
}

#[test]
fn the_caps_count_an_entry_apart_as_its_own_entry() {
    let long = "release checklist and release checklist and release checklist and release checklist and release checklist and release checklist";
    let mut log = Log::new();
    log.put(
        1,
        "note",
        &[
            "release checklist first part of this note, long enough",
            "release checklist second part of this note, long enough",
        ],
    );
    log.put(2, "joined", &[long, long]);
    let index = index_of(&log);
    let windows = index.rows.iter().filter(|row| row.entry == id(2)).count();
    assert!(windows > 1);
    let mut asked = with_apart("release checklist");
    asked.limits.per_entry = 1;
    let (output, _) = ask(&log, &index, &asked);
    assert_eq!(entries_of(&output), [id(1)]);
    assert_eq!(apart_entries(&output), [id(2)]);
    assert_eq!(output.skipped.capped, 1 + (windows as u64 - 1));
}

#[test]
fn a_scope_keeps_both_lists_to_the_entries_named_and_counts_the_main_ranking() {
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &[RELEASE]);
    log.put(3, "joined", &ALONE);
    log.put(4, "joined", &ALONE);
    log.label(1, "file:/home/me/src/garden");
    log.label(2, "file:/home/me/src/shed");
    log.label(3, "file:/home/me/src/garden");
    log.label(4, "file:/home/me/src/shed");
    let index = index_of(&log);
    let mut asked = with_apart("release checklist");
    asked.scope = vec!["garden".to_owned()];
    let (output, _) = ask(&log, &index, &asked);
    assert_eq!(entries_of(&output), [id(1)]);
    assert_eq!(apart_entries(&output), [id(3)]);
    let scope = output.scope.expect("a scope");
    assert_eq!((scope.kept, scope.best), (2, 2));
    assert_eq!(scope.outside, BTreeMap::from([("note".to_owned(), 1)]));
}

#[test]
fn a_hit_in_either_list_is_hits_and_none_in_both_is_nothing() {
    let mut log = Log::new();
    log.put(1, "joined", &ALONE);
    let index = index_of(&log);
    let (output, kept) = ask(&log, &index, &with_apart("release checklist"));
    assert!(output.hits.is_empty());
    assert_eq!(apart_entries(&output), [id(1)]);
    let logged = fields(&kept);
    assert_eq!(logged[2], "hits");
    assert!(logged[9].starts_with(&id(1).to_string()), "{logged:?}");
    let (output, kept) = ask(&log, &index, &with_apart("zzzzzz"));
    assert!(output.hits.is_empty() && output.apart.is_empty());
    assert_eq!(fields(&kept)[2], "nothing");
}

#[test]
fn a_hit_apart_that_cannot_be_read_back_is_left_out_and_counted() {
    let mut log = notes_and_apart(1, 2);
    let index = index_of(&log);
    log.retouch(11, |held| held.damaged = true);
    let (output, _) = ask(&log, &index, &with_apart("release checklist"));
    assert_eq!(apart_entries(&output), [id(12)]);
    assert_eq!(output.left_out, 1);
}

#[test]
fn a_position_stands_against_a_manifest_and_a_store() {
    use bilbo_search::position::Position;
    use bilbo_search::recall::stand;
    use bilbo_store::entries::Cursor;

    let mut log = Log::new();
    log.entries = Vec::new();
    log.log = Vec::new();
    let held = |cursor: Cursor, manifest: Manifest| Position {
        manifest,
        cursor,
        failed: Vec::new(),
    };
    let other = Manifest::new(SIZE, "bytes/1", "other/1");
    assert_eq!(
        stand(None, &manifest(), &log).expect("a stand"),
        Stand::NoIndex
    );
    assert_eq!(
        stand(Some(&held(log.cursor(), other)), &manifest(), &log).expect("a stand"),
        Stand::OtherManifest
    );
    let current = held(log.cursor(), manifest());
    assert_eq!(
        stand(Some(&current), &manifest(), &log).expect("a stand"),
        Stand::Current
    );
    log.log.push(bilbo_store::entries::Change::Meta(id(1)));
    log.log.push(bilbo_store::entries::Change::Meta(id(2)));
    assert_eq!(
        stand(Some(&current), &manifest(), &log).expect("a stand"),
        Stand::Behind(2)
    );
    let elsewhere = held(Cursor::at([5; 16], 0), manifest());
    assert_eq!(
        stand(Some(&elsewhere), &manifest(), &log).expect("a stand"),
        Stand::Unknown
    );
}

struct Lists {
    chunks: Vec<Candidate>,
    apart: Vec<Candidate>,
}

impl Ranker for Lists {
    fn rank(&self, _query: &Query, _limit: usize) -> Result<Ranked, IndexError> {
        Ok(Ranked {
            candidates: self.chunks.clone(),
            unscoped: Vec::new(),
            apart: self.apart.clone(),
            expanded: Vec::new(),
        })
    }
}

fn docs_of(index: &Docs, entries: &[u8]) -> Vec<u32> {
    entries
        .iter()
        .map(|n| {
            let place = index
                .rows
                .iter()
                .position(|row| row.entry == id(*n))
                .expect("a row");
            u32::try_from(place).expect("a small index")
        })
        .collect()
}

fn lists(index: &Docs, chunks: &[u8], apart: &[u8]) -> Lists {
    Lists {
        chunks: candidates(index, &docs_of(index, chunks)),
        apart: candidates(index, &docs_of(index, apart)),
    }
}

fn ask_lists(log: &Log, index: &Docs, lists: &Lists, request: &Request) -> (Output, Logged) {
    let mut kept = Logged::default();
    let finished = run(
        request,
        &Reads {
            entries: log,
            labels: log,
        },
        &readers(),
        &Bytes,
        Access::Read {
            index,
            rank: &ranks(&[lists]),
        },
        &shown,
        &mut kept,
    );
    assert_eq!(finished.unlogged, None);
    (finished.result.expect("a run"), kept)
}

fn on_page(request: &Request, page: u64) -> Request {
    Request {
        page,
        ..request.clone()
    }
}

fn one_page_of(texts: &[String]) -> usize {
    SHOWN_HEADER + texts[0].len()
}

fn items(count: u8) -> (Log, Vec<String>) {
    let texts: Vec<String> = (1..=count)
        .map(|n| format!("release checklist item {n}"))
        .collect();
    let mut log = Log::new();
    for (n, text) in (1..=count).zip(&texts) {
        log.put(n, "note", &[text]);
    }
    (log, texts)
}

#[test]
fn page_one_is_the_answer_of_today() {
    let log = notes_and_apart(3, 2);
    let index = index_of(&log);
    let asked = with_apart("release checklist");
    assert_eq!(asked.page, 1);
    let (output, _) = ask(&log, &index, &asked);
    assert_eq!(entries_of(&output), [id(1), id(2), id(3)]);
    assert_eq!(apart_entries(&output), [id(11), id(12)]);
    assert!(!output.more);
    assert_eq!(output.ended, None);
    assert_eq!(output.skipped, Skipped::default());
}

#[test]
fn a_page_is_what_the_rounds_before_it_left() {
    let texts: Vec<String> = (1..=6)
        .map(|n| format!("k{n}a k{n}b k{n}c k{n}d k{n}e k{n}f"))
        .collect();
    let mut log = Log::new();
    for (n, text) in (1..=6u8).zip(&texts) {
        let text = if n == 3 { &texts[0] } else { text };
        log.put(n, "note", &[text]);
    }
    let index = index_of(&log);
    let ranked = lists(&index, &[1, 2, 3, 4, 5, 6], &[]);
    let mut big = request("unused");
    big.limits = PASS;
    let mut asked = big.clone();
    asked.budget = 2 * (SHOWN_HEADER + texts[0].len());
    let (whole, _) = ask_lists(&log, &index, &ranked, &big);
    let mut joined = Vec::new();
    let mut more = Vec::new();
    let mut copies = Vec::new();
    let mut pages = Vec::new();
    for page in 1..=3 {
        let (output, _) = ask_lists(&log, &index, &ranked, &on_page(&asked, page));
        pages.push(entries_of(&output));
        joined.extend(entries_of(&output));
        more.push(output.more);
        copies.push(output.skipped.copies);
    }
    assert_eq!(pages, [vec![id(1), id(2)], vec![id(4), id(5)], vec![id(6)]]);
    assert_eq!(joined, entries_of(&whole));
    assert_eq!(joined, [id(1), id(2), id(4), id(5), id(6)]);
    assert_eq!(more, [true, true, false]);
    assert_eq!(copies, [0, 1, 1]);
}

#[test]
fn a_later_page_passes_over_what_an_earlier_one_showed() {
    const UNLIKE: &str = "gallery stationed pen big chair our penguin";
    const OTHER_ONE: &str = "bridge marble copper velvet swan oven plume";
    assert_eq!(UNLIKE.len(), RELEASE.len());
    assert_eq!(OTHER_ONE.len(), RELEASE.len());
    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &[RELEASE]);
    let index = index_of(&log);
    let ranked = lists(&index, &[1, 2], &[]);
    let mut asked = request("unused");
    asked.limits = PASS;
    asked.budget = SHOWN_HEADER + RELEASE.len();
    let (first, _) = ask_lists(&log, &index, &ranked, &asked);
    assert_eq!(entries_of(&first), [id(1)]);
    assert_eq!(first.skipped.copies, 0);
    let (second, _) = ask_lists(&log, &index, &ranked, &on_page(&asked, 2));
    assert!(second.hits.is_empty());
    assert_eq!(second.skipped.copies, 1);
    assert_eq!(second.ended, Some(1));

    let mut log = Log::new();
    log.put(1, "note", &[RELEASE]);
    log.put(2, "note", &["standup moved to thursday morning"]);
    log.put(3, "joined", &["zzz", UNLIKE]);
    log.put(4, "joined", &["zzz", RELEASE]);
    log.put(5, "joined", &["zzz", UNLIKE]);
    let index = index_of(&log);
    let ranked = lists(&index, &[1, 2], &[3, 4, 5]);
    let mut asked = with_apart("unused");
    asked.limits = PASS;
    asked.budget = SHOWN_HEADER + RELEASE.len();
    asked.apart_budget = apart_header(2) + 4 + UNLIKE.len();
    let (first, _) = ask_lists(&log, &index, &ranked, &asked);
    assert_eq!(entries_of(&first), [id(1)]);
    assert_eq!(apart_entries(&first), [id(3)]);
    assert_eq!(first.skipped.copies, 0);
    let (second, _) = ask_lists(&log, &index, &ranked, &on_page(&asked, 2));
    assert_eq!(entries_of(&second), [id(2)]);
    assert!(second.apart.is_empty());
    assert_eq!(second.skipped.copies, 2);
}

#[test]
fn a_chunk_is_never_passed_over_for_a_note_of_an_earlier_page() {
    const UNLIKE: &str = "gallery stationed pen big chair our penguin";
    let mut log = Log::new();
    log.put(1, "note", &[UNLIKE]);
    log.put(2, "note", &[RELEASE]);
    log.put(3, "joined", &["zzz", RELEASE]);
    let index = index_of(&log);
    let mut asked = with_apart("unused");
    asked.limits = PASS;
    asked.budget = SHOWN_HEADER + RELEASE.len();
    asked.apart_budget = apart_header(2) + 4 + RELEASE.len();
    let with_notes = lists(&index, &[1, 2], &[3]);
    let (first, _) = ask_lists(&log, &index, &with_notes, &asked);
    assert_eq!(entries_of(&first), [id(1)]);
    assert_eq!(apart_entries(&first), [id(3)]);
    let (second, _) = ask_lists(&log, &index, &with_notes, &on_page(&asked, 2));
    assert_eq!(entries_of(&second), [id(2)]);
    assert_eq!(second.skipped.copies, 0);

    let mut alone = asked.clone();
    alone.apart_budget = 0;
    let without = lists(&index, &[1, 2], &[]);
    for page in 1..=2 {
        let (with, _) = ask_lists(&log, &index, &with_notes, &on_page(&asked, page));
        let (none, _) = ask_lists(&log, &index, &without, &on_page(&alone, page));
        assert_eq!(entries_of(&with), entries_of(&none), "{page}");
    }
}

#[test]
fn each_list_pages_in_its_own_room() {
    let mut log = Log::new();
    for n in 1..=4 {
        log.put(n, "note", &[RELEASE]);
        log.put(10 + n, "joined", &ALONE);
    }
    let index = index_of(&log);
    let ranked = lists(&index, &[1, 2, 3, 4], &[11, 12, 13, 14]);
    let mut asked = with_apart("unused");
    asked.budget = 2 * (SHOWN_HEADER + RELEASE.len());
    asked.apart_budget = 2 * (apart_header(2) + ALONE.join("\n").len());
    let (second, _) = ask_lists(&log, &index, &ranked, &on_page(&asked, 2));
    assert_eq!(entries_of(&second), [id(3), id(4)]);
    assert_eq!(apart_entries(&second), [id(13), id(14)]);
    assert_eq!(cost(&second.hits), asked.budget);
    assert_eq!(cost(&second.apart), asked.apart_budget);
    assert!(second.hits.iter().chain(&second.apart).all(|hit| !hit.cut));

    let mut log = Log::new();
    for n in 1..=8 {
        log.put(n, "note", &[RELEASE]);
    }
    let index = index_of(&log);
    let ranked = lists(&index, &[1, 2, 3, 4, 5, 6, 7, 8], &[]);
    let mut asked = with_apart("unused");
    asked.budget = 2 * (SHOWN_HEADER + RELEASE.len());
    asked.apart_budget = 2 * (SHOWN_HEADER + RELEASE.len());
    let (first, _) = ask_lists(&log, &index, &ranked, &asked);
    let (second, _) = ask_lists(&log, &index, &ranked, &on_page(&asked, 2));
    assert_eq!(entries_of(&first), [id(1), id(2), id(3), id(4)]);
    assert_eq!(entries_of(&second), [id(5), id(6), id(7), id(8)]);
}

#[test]
fn more_is_said_while_a_list_has_not_ended() {
    let mut log = Log::new();
    for n in 1..=2 {
        log.put(n, "note", &[RELEASE]);
        log.put(10 + n, "joined", &ALONE);
    }
    let index = index_of(&log);
    let one_chunk = SHOWN_HEADER + RELEASE.len();
    let one_apart = apart_header(2) + ALONE.join("\n").len();
    let table = [
        (&[1, 2][..], &[][..], 100_000, 100_000, 1, false),
        (&[1][..], &[11, 12][..], 100_000, one_apart, 1, true),
        (&[1, 2][..], &[11][..], one_chunk, 100_000, 1, true),
        (&[1][..], &[11, 12][..], 100_000, one_apart, 5, false),
        (&[1][..], &[11, 12][..], 100_000, 0, 1, false),
        (&[1, 2][..], &[11, 12][..], one_chunk, one_apart, 1, true),
        (&[1, 2][..], &[11, 12][..], one_chunk, one_apart, 2, false),
    ];
    for (chunks, apart, budget, apart_budget, page, more) in table {
        let ranked = lists(&index, chunks, apart);
        let mut asked = with_apart("unused");
        asked.budget = budget;
        asked.apart_budget = apart_budget;
        asked.page = page;
        let (output, _) = ask_lists(&log, &index, &ranked, &asked);
        assert_eq!(output.more, more, "{chunks:?} {apart:?} {page}");
    }
}

#[test]
fn a_page_past_the_end_names_the_last_page_that_showed_a_hit() {
    let (log, texts) = items(3);
    let index = index_of(&log);
    let ranked = lists(&index, &[1, 2, 3], &[]);
    let mut asked = request("unused");
    asked.budget = 2 * one_page_of(&texts);
    asked.page = 5;
    let (output, _) = ask_lists(&log, &index, &ranked, &asked);
    assert!(output.hits.is_empty() && output.apart.is_empty());
    assert!(!output.more);
    assert_eq!(output.ended, Some(2));

    let mut nothing = request("zzzzzz");
    nothing.page = 2;
    let (output, _) = ask(&log, &index, &nothing);
    assert_eq!(output.ended, None);
    assert!(!output.more);
}

#[test]
fn a_later_pages_counts_are_of_the_whole_walk_and_its_log_line_of_its_own_hits() {
    const TEXTS: [&str; 4] = [
        RELEASE,
        "gallery stationed pen big chair our penguin",
        "bridge marble copper velvet swan oven plume",
        "harbors wombat quartz juniper elm ink raven",
    ];
    for text in TEXTS {
        assert_eq!(text.len(), RELEASE.len());
    }
    let mut log = Log::new();
    let held = ["damaged one", "damaged two", "damaged three"];
    let of = [
        TEXTS[0], TEXTS[0], held[0], TEXTS[0], TEXTS[1], TEXTS[1], held[1], held[2], TEXTS[2],
        TEXTS[3],
    ];
    for (n, text) in (1..=10u8).zip(of) {
        log.put(n, "note", &[text]);
    }
    let index = index_of(&log);
    log.retouch(3, |held| held.damaged = true);
    log.retouch(7, |held| held.damaged = true);
    log.retouch(8, |held| held.damaged = true);
    let ranked = lists(&index, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10], &[]);
    let mut asked = request("unused");
    asked.limits = PASS;
    asked.budget = 2 * (SHOWN_HEADER + RELEASE.len());
    let (first, _) = ask_lists(&log, &index, &ranked, &asked);
    assert_eq!(entries_of(&first), [id(1), id(5)]);
    assert_eq!((first.skipped.copies, first.left_out), (2, 1));
    let (second, kept) = ask_lists(&log, &index, &ranked, &on_page(&asked, 2));
    assert_eq!(entries_of(&second), [id(9), id(10)]);
    assert_eq!((second.skipped.copies, second.left_out), (3, 3));
    let hits = &fields(&kept)[9];
    assert!(hits.contains(&id(9).to_string()) && hits.contains(&id(10).to_string()));
    assert!(!hits.contains(&id(1).to_string()) && !hits.contains(&id(5).to_string()));
}

#[test]
fn a_list_ends_at_a_note_no_room_can_show() {
    let long = "s".repeat(50);
    let mut log = Log::new();
    log.put(1, "sourced", &[&format!("{long}|body")]);
    log.put(2, "sourced", &["s|b"]);
    log.put(3, "note", &["standup moved to thursday morning"]);
    let index = index_of(&log);
    let mut asked = request("unused");
    asked.query.apart = vec!["sourced".to_owned()];
    let short = lists(&index, &[], &[2]);
    let (output, _) = ask_lists(&log, &index, &short, &asked_with_room(&asked, 100_000));
    let room = shown(&output.apart[0]).len() + 3;

    let stuck = lists(&index, &[], &[1, 2]);
    let narrow = asked_with_room(&asked, room);
    let (page_one, _) = ask_lists(&log, &index, &stuck, &narrow);
    assert!(page_one.hits.is_empty() && page_one.apart.is_empty());
    assert!(!page_one.more);
    let (page_two, _) = ask_lists(&log, &index, &stuck, &on_page(&narrow, 2));
    assert!(page_two.hits.is_empty() && page_two.apart.is_empty());
    assert_eq!(page_two.ended, None);

    let with_chunk = lists(&index, &[3], &[1, 2]);
    let (shown_one, _) = ask_lists(&log, &index, &with_chunk, &narrow);
    assert_eq!(entries_of(&shown_one), [id(3)]);
    assert!(shown_one.apart.is_empty());
    assert!(!shown_one.more);
}

fn asked_with_room(request: &Request, apart_budget: usize) -> Request {
    Request {
        apart_budget,
        ..request.clone()
    }
}

#[test]
fn a_note_that_waited_is_judged_again_against_the_chunks_of_its_page() {
    let mut log = Log::new();
    log.put(
        1,
        "note",
        &["alpha bravo charlie delta echo foxtrot golf hotel india juliet"],
    );
    log.put(2, "joined", &["2026-11-07 14:30", "beds weeded"]);
    log.put(
        3,
        "sourced",
        &["n1 head line|many words of its own here that make this note long enough to count"],
    );
    log.put(4, "sourced", &["2026-11-07 14:30|beds weeded"]);
    log.put(5, "sourced", &["n3 head line|short words"]);
    let index = index_of(&log);
    let ranked = lists(&index, &[1, 2], &[3, 4, 5]);
    assert_eq!(ranked.chunks[1].found.digest, ranked.apart[1].found.digest);
    let mut asked = with_apart("unused");
    let (whole, _) = ask_lists(&log, &index, &ranked, &asked);
    assert_eq!(entries_of(&whole), [id(1), id(2)]);
    assert_eq!(apart_entries(&whole), [id(3), id(4), id(5)]);
    let cost_of = |hits: &[Hit], entry: u8| {
        let found: Vec<Hit> = hits
            .iter()
            .filter(|hit| hit.found.entry == id(entry))
            .cloned()
            .collect();
        assert_eq!(found.len(), 1);
        cost(&found)
    };
    asked.limits = PASS;
    asked.budget = cost_of(&whole.hits, 1);
    asked.apart_budget = cost_of(&whole.apart, 3) + 1;
    assert!(cost_of(&whole.hits, 2) <= asked.budget);
    assert!(cost_of(&whole.apart, 4) <= asked.apart_budget);
    assert!(cost_of(&whole.apart, 5) <= asked.apart_budget);

    let (first, _) = ask_lists(&log, &index, &ranked, &asked);
    assert_eq!(entries_of(&first), [id(1)]);
    assert_eq!(apart_entries(&first), [id(3)]);
    assert!(first.more);
    assert_eq!(first.skipped.copies, 0);
    let (second, _) = ask_lists(&log, &index, &ranked, &on_page(&asked, 2));
    assert_eq!(entries_of(&second), [id(2)]);
    assert_eq!(apart_entries(&second), [id(5)]);
    assert_eq!(second.skipped.copies, 1);

    let mut log = Log::new();
    log.put(
        1,
        "note",
        &["alpha bravo charlie delta echo foxtrot golf hotel india juliet"],
    );
    log.put(
        3,
        "sourced",
        &["n1 head line|many words of its own here that make this note long enough to count"],
    );
    log.put(5, "sourced", &["n3 head line|short words"]);
    let index = index_of(&log);
    let ranked = lists(&index, &[1], &[3, 5]);
    let mut asked = with_apart("unused");
    let (whole, _) = ask_lists(&log, &index, &ranked, &asked);
    assert_eq!(entries_of(&whole), [id(1)]);
    assert_eq!(apart_entries(&whole), [id(3), id(5)]);
    let cost_of = |hits: &[Hit], entry: u8| {
        let found: Vec<Hit> = hits
            .iter()
            .filter(|hit| hit.found.entry == id(entry))
            .cloned()
            .collect();
        assert_eq!(found.len(), 1);
        cost(&found)
    };
    asked.limits = PASS;
    asked.budget = cost_of(&whole.hits, 1);
    asked.apart_budget = cost_of(&whole.apart, 3) + 1;
    assert!(cost_of(&whole.apart, 3) + cost_of(&whole.apart, 5) > asked.apart_budget);
    assert!(cost_of(&whole.apart, 5) <= asked.apart_budget);
    let (first, _) = ask_lists(&log, &index, &ranked, &asked);
    assert_eq!(entries_of(&first), [id(1)]);
    assert_eq!(apart_entries(&first), [id(3)]);
    assert!(
        first.more,
        "the last note of its list waited: the page after it is not empty"
    );
    let (second, _) = ask_lists(&log, &index, &ranked, &on_page(&asked, 2));
    assert_eq!(entries_of(&second), Vec::<Id>::new());
    assert_eq!(apart_entries(&second), [id(5)]);
}

const FROM_A_SESSION: &str = "meeting moved to thursday at nine in the small room";
const FROM_A_CHAT: &str = "bring the red ladder and the blue bucket to the yard";

fn mixed(others: bool, notes: bool, chats: bool) -> (Log, Docs) {
    let mut log = Log::new();
    let mut deleted = Vec::new();
    if chats {
        log.put(
            1,
            CHAT,
            &[
                "mangueira nova in the shed",
                "who took the garden hose reel",
                "the garden hose is behind the door",
            ],
        );
        log.put(2, CHAT, &[FROM_A_SESSION]);
        log.put(3, CHAT, &[FROM_A_CHAT]);
        log.put(4, CHAT, &["carrot carat carat soup", "a carat ring"]);
        log.put(5, CHAT, &["garden garden hose"]);
        log.put(6, CHAT, &["garden hose chat that was removed"]);
        log.put(7, CHAT, &[&words("c", 30)]);
        log.label(1, "file:/home/me/chats/shed");
        deleted.push(6);
    }
    if others {
        log.put(
            21,
            "session",
            &[
                "garden hose reel by the shed door",
                "the shed key hangs behind the garden hose",
                "water the garden with the hose on saturday",
            ],
        );
        log.put(22, "session", &["carrot soup recipe for the garden party"]);
        log.put(23, "session", &[FROM_A_SESSION]);
        log.put(24, "session", &[FROM_A_CHAT]);
        log.put(29, "session", &[FROM_A_SESSION]);
        log.put(25, "session", &["garden hose session that was removed"]);
        log.put(26, "session", &[&words("s", 30)]);
        log.put(27, "session", &["gutter cleared before the autumn rain"]);
        log.put(28, "session", &["gutter guard fitted on the north side"]);
        log.put(31, "memo", &["garden hose notes and the spare reel"]);
        log.put(
            32,
            "memo",
            &["lisbon flights and the hotel list for the garden tour"],
        );
        log.put(
            33,
            "memo",
            &["a long memo about the garden shed paint colours and the hose"],
        );
        log.put(34, "memo", &["removed memo of the garden hose"]);
        log.put(35, "memo", &["gutter measurements and the ladder height"]);
        log.label(21, "file:/home/me/src/shed");
        log.label(31, "file:/home/me/src/shed");
        deleted.extend([25, 34]);
    }
    if notes {
        log.put(41, "note", &["decided the garden hose stays in the shed"]);
        log.put(42, "note", &["carrot beds go by the fence"]);
        log.put(43, "note", &["removed note about the garden hose"]);
        deleted.push(43);
    }
    let mut index = index_of(&log);
    for n in deleted {
        index.delete_documents(id(n));
    }
    (log, index)
}

fn with_solo(text: &str) -> Request {
    let mut request = request(text);
    request.query.apart = vec!["note".to_owned()];
    request.apart_budget = 100_000;
    request.solo = Some(Solo {
        kind: CHAT.to_owned(),
        budget: 100_000,
    });
    request
}

fn without_solo(request: &Request) -> Request {
    Request {
        solo: None,
        ..request.clone()
    }
}

fn passes(log: &Log, lookup: &dyn Lookup, request: &Request) -> (Output, Vec<Ranked>, String) {
    let ranked = RefCell::new(Vec::new());
    let mut kept = Logged::default();
    let finished = run(
        request,
        &Reads {
            entries: log,
            labels: log,
        },
        &readers(),
        &Bytes,
        Access::Read {
            index: lookup,
            rank: &|index, query, limit| {
                let bm25 = Bm25 {
                    index,
                    k1: 1.2,
                    b: 0.75,
                    omit: Omit::default(),
                    batch: 4096,
                    typos: default_rule(),
                    pair_weight: 0.25,
                };
                let each = bm25.rank(query, limit)?;
                ranked.borrow_mut().push(each.clone());
                Ok(vec![each])
            },
        },
        &shown,
        &mut kept,
    );
    let output = finished.result.expect("a run");
    (output, ranked.into_inner(), kept.0.concat())
}

fn chats_of(output: &Output) -> Vec<&Hit> {
    output
        .apart
        .iter()
        .filter(|hit| hit.found.kind == CHAT)
        .collect()
}

#[test]
fn a_solo_kind_changes_nothing_of_the_other_lists_on_any_page() {
    let queries = [
        "garden hose reel",
        "the garden hose in the shed",
        "mangueira",
        "mangueira hose",
        "carot soup",
        "mangeira shed",
        "lisbn hotel",
        "meeting moved thursday",
        "red ladder blue bucket",
        "gutter",
        "release",
        "zzzz",
    ];
    let tight = Limits {
        per_entry: 1,
        per_record: 1,
        copy_share: 0.5,
        copy_words: 5,
    };
    let rooms = [
        (100_000, 100_000, 100_000),
        (150, 100, 100),
        (100_000, 100_000, 0),
    ];
    let scopes: [&[&str]; 2] = [&[], &["shed"]];
    let kinds: [&[&str]; 7] = [
        &[],
        &["session"],
        &["note"],
        &[CHAT],
        &["session", CHAT],
        &["note", CHAT],
        &["memo", "session"],
    ];
    let mut cases = Vec::new();
    for limits in [OFF, PASS, tight] {
        for room in rooms {
            for page in 1..=4 {
                cases.push((limits, room, scopes[0], kinds[0], page));
            }
        }
    }
    for scope in scopes {
        for named in kinds {
            for page in 1..=2 {
                cases.push((PASS, rooms[1], scope, named, page));
            }
        }
    }
    let (mut followed, mut later_pages, mut capped, mut parts, mut copies) = (0, 0, 0, 0, 0);
    for notes in [false, true] {
        let (with_log, with_index) = mixed(true, notes, true);
        let (bare_log, bare_index) = mixed(true, notes, false);
        for text in queries {
            for (limits, (budget, apart_budget, solo_budget), scope, named, page) in cases.clone() {
                let case = format!(
                    "{text}, {limits:?}, {budget}/{apart_budget}/{solo_budget}, \
                     {scope:?}, {named:?}, page {page}, notes {notes}"
                );
                let mut asked = with_solo(text);
                asked.limits = limits;
                asked.budget = budget;
                asked.apart_budget = apart_budget;
                asked.solo.as_mut().expect("a solo").budget = solo_budget;
                asked.scope = scope.iter().map(|each| (*each).to_owned()).collect();
                asked.query.kinds = named.iter().map(|each| (*each).to_owned()).collect();
                asked.page = page;

                let (mut base, ..) = passes(&bare_log, &bare_index, &without_solo(&asked));
                if named == [CHAT] {
                    base.expanded.clear();
                }
                let (bare, ..) = passes(&bare_log, &bare_index, &asked);
                assert_eq!(bare, base, "{case}");
                let (with, ..) = passes(&with_log, &with_index, &asked);

                assert_eq!(with.hits, base.hits, "{case}");
                assert!(with.apart.starts_with(&base.apart), "{case}");
                let followers = &with.apart[base.apart.len()..];
                assert!(followers.iter().all(|hit| hit.found.kind == CHAT), "{case}");
                assert_eq!(with.skipped, base.skipped, "{case}");
                if named == [CHAT] {
                    assert_eq!(with.expanded, [], "{case}");
                } else {
                    assert_eq!(with.expanded, base.expanded, "{case}");
                }
                assert_eq!(with.left_out, 0, "{case}");
                assert_eq!(base.left_out, 0, "{case}");
                assert_eq!(with.stand, base.stand, "{case}");
                assert_eq!(with.searched, base.searched + 6, "{case}");
                let beside = |output: &Output| {
                    output
                        .scope
                        .clone()
                        .map(|scoped| Scoped { kept: 0, ..scoped })
                };
                if named != [CHAT] {
                    assert_eq!(beside(&with), beside(&base), "{case}");
                }
                assert!(with.more || !base.more, "{case}");
                let out = solo_budget == 0 || !(named.is_empty() || named.contains(&CHAT));
                if out {
                    assert!(followers.is_empty(), "{case}");
                    assert_eq!(with.corrected, None, "{case}");
                }
                followed += usize::from(!followers.is_empty());
                later_pages += usize::from(page > 1 && !with.hits.is_empty());
                capped += with.skipped.capped;
                parts += with.skipped.parts;
                copies += with.skipped.copies;
            }
        }
    }
    assert!(followed > 0 && later_pages > 0);
    assert!(capped > 0 && parts > 0 && copies > 0);
}

#[test]
fn each_pass_scores_as_an_index_that_holds_its_documents_alone() {
    let (with_log, with_index) = mixed(true, true, true);
    let (bare_log, bare_index) = mixed(true, true, false);
    let (chat_log, chat_index) = mixed(false, false, true);
    let mut moved = 0;
    for text in [
        "garden hose reel",
        "the garden hose in the shed",
        "carot soup",
        "mangeira shed",
        "lisbn hotel",
    ] {
        for scope in [&[][..], &["shed"]] {
            let mut asked = with_solo(text);
            asked.scope = scope.iter().map(|each: &&str| (*each).to_owned()).collect();
            let (_, with, _) = passes(&with_log, &with_index, &asked);
            let (_, bare, _) = passes(&bare_log, &bare_index, &without_solo(&asked));
            let (_, chat, _) = passes(&chat_log, &chat_index, &without_solo(&asked));
            assert_eq!((with.len(), bare.len(), chat.len()), (2, 1, 1), "{text}");
            assert_eq!(with[0], bare[0], "{text} {scope:?}");
            assert_eq!(with[1].candidates, chat[0].candidates, "{text} {scope:?}");
            assert_eq!(with[1].expanded, chat[0].expanded, "{text} {scope:?}");
            assert!(with[1].apart.is_empty());

            let (_, whole, _) = passes(&with_log, &with_index, &without_solo(&asked));
            let score = |ranked: &Ranked| {
                ranked
                    .candidates
                    .iter()
                    .find(|candidate| candidate.found.entry == id(21))
                    .map(|candidate| candidate.score)
            };
            moved += usize::from(score(&whole[0]) != score(&bare[0]));
        }
    }
    assert!(
        moved > 0,
        "over the whole index the chats would move scores"
    );
}

#[test]
fn a_solo_kind_is_judged_among_its_own_hits() {
    let mut log = Log::new();
    log.put(21, "session", &[FROM_A_SESSION]);
    log.put(1, CHAT, &[FROM_A_SESSION]);
    log.put(2, CHAT, &["beds weeded on monday by the whole team"]);
    log.put(3, CHAT, &["beds weeded on monday by the whole team"]);
    log.put(
        4,
        CHAT,
        &[
            "beds by the north wall need a lot of fresh compost",
            "beds under the window are planted with winter leeks",
            "beds near the gate were flooded twice during the storm",
        ],
    );
    log.put(5, CHAT, &[&words("a", 20)]);
    let index = index_of(&log);
    let mut asked = with_solo("meeting beds release");
    asked.limits = PASS;
    let from = |output: &Output, entry: u8| {
        chats_of(output)
            .iter()
            .filter(|hit| hit.found.entry == id(entry))
            .count()
    };

    let (output, ..) = passes(&log, &index, &asked);
    assert_eq!(entries_of(&output), [id(21)]);
    assert_eq!(from(&output, 1), 1, "a session's copy does not remove it");
    assert_eq!(from(&output, 2) + from(&output, 3), 1, "a chat's copy does");
    assert_eq!(from(&output, 4), 3);
    assert_eq!(from(&output, 5), 2, "the record cap");
    assert_eq!(
        output.skipped,
        Skipped::default(),
        "what a solo pass passes over is not counted"
    );

    asked.limits.per_entry = 1;
    let (output, ..) = passes(&log, &index, &asked);
    assert_eq!(from(&output, 4), 1, "the entry cap");
    assert_eq!(from(&output, 5), 1);
    assert_eq!(output.skipped, Skipped::default());
}

#[test]
fn a_solo_hit_whose_short_id_another_entry_shares_is_marked() {
    let mut first = [0u8; 16];
    first[0] = 1;
    first[15] = 5;
    let mut second = first;
    second[0] = 2;
    let mut log = Log::new();
    log.put_id(Id::from_bytes(first), CHAT, &["release checklist one"]);
    log.put_id(Id::from_bytes(second), CHAT, &["release checklist two"]);
    log.put(6, CHAT, &["release checklist three"]);
    let index = index_of(&log);
    let (output, ..) = passes(&log, &index, &with_solo("release checklist"));
    assert_eq!(output.apart.len(), 3);
    for hit in &output.apart {
        let shares = hit.found.entry != id(6);
        assert_eq!(hit.shared_short, shares, "{}", hit.found.entry);
    }
}

#[test]
fn a_solo_hit_that_is_gone_is_left_out() {
    let mut log = Log::new();
    log.put(21, "session", &[RELEASE]);
    log.put(1, CHAT, &[RELEASE]);
    let index = index_of(&log);
    log.remove(1);
    let (output, ..) = passes(&log, &index, &with_solo("release checklist"));
    assert_eq!(entries_of(&output), [id(21)]);
    assert!(output.apart.is_empty());
    assert_eq!(output.left_out, 1);
}

#[test]
fn a_solo_hit_has_its_kinds_preface_on_a_later_page_and_when_cut() {
    let mut log = Log::new();
    log.put(1, CHAT, &[RELEASE]);
    log.put(2, CHAT, &["release checklist for the yearly budget review"]);
    let index = index_of(&log);
    let mut asked = with_solo("release checklist");
    asked.solo.as_mut().expect("a solo").budget = SHOWN_HEADER + 25;
    for page in [1, 2] {
        let (output, ..) = passes(&log, &index, &on_page(&asked, page));
        assert_eq!(output.apart.len(), 1, "page {page}");
        assert!(output.apart[0].cut, "page {page}");
        assert_eq!(output.apart[0].preface.as_deref(), Some("1 records:"));
    }
}

#[test]
fn a_correction_made_for_the_solo_kind_alone_is_said_apart() {
    let corrected = |memo: &str, chat: &str, text: &str| {
        let mut log = Log::new();
        log.put(21, "memo", &[memo]);
        log.put(1, CHAT, &[chat]);
        let index = index_of(&log);
        let (output, _, line) = passes(&log, &index, &with_solo(text));
        (output.expanded, output.corrected, line)
    };
    let as_near = |term: &str, near: &str| Expanded {
        term: term.to_owned(),
        near: vec![near.to_owned()],
    };
    let apart = |expanded: Vec<Expanded>| {
        Some(Corrected {
            kind: CHAT.to_owned(),
            expanded,
        })
    };

    let (first, second, line) =
        corrected("carrot soup", "carrot cake, a lisbon trip", "carot lisbn");
    assert_eq!(first, [as_near("carot", "carrot")]);
    assert_eq!(second, apart(vec![as_near("lisbn", "lisbon")]));
    assert!(line.contains("carot>carrot"), "{line}");
    assert!(!line.contains("lisbn>"), "{line}");

    let (first, second, _) = corrected("carrot soup", "carrot cake", "carot");
    assert_eq!(first, [as_near("carot", "carrot")]);
    assert_eq!(second, None, "both passes made it");

    let (first, second, _) = corrected("carrot soup", "carat ring", "carot");
    assert_eq!(first, [as_near("carot", "carrot")]);
    assert_eq!(second, apart(vec![as_near("carot", "carat")]));
}

#[test]
fn the_query_log_names_the_solo_hits_after_the_others() {
    let mut log = Log::new();
    log.put(21, "session", &[RELEASE]);
    log.put(41, "note", &[RELEASE]);
    log.put(1, CHAT, &[RELEASE]);
    let index = index_of(&log);
    let (output, _, line) = passes(&log, &index, &with_solo("release checklist"));
    assert_eq!(output.searched, 3);
    let place = |n: u8| line.find(&id(n).to_string()).expect("a reference");
    assert!(place(21) < place(41) && place(41) < place(1), "{line}");
}

#[test]
fn each_pass_runs_only_when_it_can_list_something() {
    let (log, index) = mixed(true, true, true);
    let run = |named: &[&str], budget: usize| {
        let mut asked = with_solo("garden hose");
        asked.query.kinds = named.iter().map(|each| (*each).to_owned()).collect();
        asked.solo.as_mut().expect("a solo").budget = budget;
        let (output, ranked, _) = passes(&log, &index, &asked);
        (output, ranked.len())
    };
    let (both, made) = run(&[], 100_000);
    assert_eq!(made, 2);
    assert!(!both.hits.is_empty() && !chats_of(&both).is_empty());
    let (alone, made) = run(&[CHAT], 100_000);
    assert_eq!(made, 1);
    assert!(alone.hits.is_empty());
    assert_eq!(chats_of(&alone).len(), alone.apart.len());
    assert!(!alone.apart.is_empty());
    for (named, budget) in [(&[][..], 0), (&["session"], 100_000)] {
        let (output, made) = run(named, budget);
        assert_eq!(made, 1, "{named:?}");
        assert!(chats_of(&output).is_empty(), "{named:?}");
    }
    let (nothing, made) = run(&[CHAT], 0);
    assert_eq!(made, 0);
    assert!(nothing.hits.is_empty() && nothing.apart.is_empty());

    let (log, index) = mixed(true, true, false);
    let mut asked = with_solo("gardne hose");
    asked.query.kinds = vec![CHAT.to_owned()];
    let (output, ranked, _) = passes(&log, &index, &asked);
    assert_eq!(ranked.len(), 0);
    assert!(output.expanded.is_empty() && output.corrected.is_none());
}

#[test]
fn an_index_with_nothing_of_the_solo_kind_is_asked_two_things_more() {
    let (log, index) = mixed(true, true, false);
    let mut asked = with_solo("carot the garden hose");
    asked.scope = vec!["shed".to_owned()];
    let calls = |request: &Request| {
        let counting = counted(&index, None);
        passes(&log, &counting, request);
        let mut calls = counting.calls.take();
        calls.sort();
        calls
    };
    let today = calls(&without_solo(&asked));
    let mut wanted = today.clone();
    wanted.extend(["holding".to_owned(), "length".to_owned()]);
    wanted.sort();
    assert_eq!(calls(&asked), wanted);
    assert!(today.iter().any(|call| call.starts_with("near:")));
}
