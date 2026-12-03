use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bilbo_entries::cite::draft::Citation;
use bilbo_entries::cite::{Detail, Options, Outcome, Reason, Verdict, fetch, judge};
use bilbo_entries::read::Error;
use bilbo_entries::read::refs::Target;
use bilbo_entries::reader::{Passage, Reader};
use bilbo_store::entries::{
    Capture, CaptureError, Captured, Change, Cursor, Entries, Generation, Head, Meta, RecordRange,
    StoreError,
};
use bilbo_store::id::{Id, Short};
use bilbo_store::labels::CaptureLabel;

use crate::fakes::id;
use crate::read::{Lines, Shelf};

const ONE: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE";
const TWO: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DF";
const NONE: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DG";

const BEDS: &str = "the beds were turned and mulched last week";
const NORTH: &str = "the beans went in along the north fence";
const SOUTH: &str = "the beans went in along the south fence";
const PEAS: &str = "peas follow the beans in the shaded rows";
const CARROTS: &str = "carrots come last in the cold frame";
const OLDER: &[&str] = &[BEDS, SOUTH, PEAS];
const NEWER: &[&str] = &[BEDS, NORTH, PEAS, CARROTS];
const FENCE: &[&str] = &[
    "user: plant the beans along the fence",
    "assistant: on it right away today",
];

const OPTIONS: Options = Options {
    least_words: 6,
    hint_width: 300,
};

fn short() -> String {
    Id::parse(ONE).expect("an id").short().to_string()
}

fn shelf() -> Shelf {
    Shelf::default()
        .with_generations(
            Id::parse(ONE).expect("an id"),
            "lines",
            None,
            &[OLDER, NEWER],
        )
        .with_id(Id::parse(TWO).expect("an id"), "lines", None, FENCE)
        .with(3, "pdf", Some("/h/a.pdf"), &["x"])
        .with(4, "lines", None, &[])
        .with_generations(id(5), "lines", None, &[])
}

fn readers() -> Vec<Box<dyn Reader>> {
    vec![Box::new(Lines)]
}

struct Counted(Arc<AtomicUsize>);

impl Reader for Counted {
    fn kind(&self) -> &'static str {
        "lines"
    }

    fn passages(&self, records: &[&[u8]]) -> Vec<Passage> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Lines.passages(records)
    }

    fn appends_only(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Call {
    Short,
    Meta,
    Newest,
    Asked,
    Read,
}

struct Scripted<'a> {
    inner: &'a Shelf,
    id: Id,
    no_meta: bool,
    no_extent: bool,
    fails: Option<Call>,
    asked: RefCell<Vec<(Id, Option<u32>)>>,
    listed: RefCell<Vec<(Id, u32)>>,
}

impl<'a> Scripted<'a> {
    fn of(inner: &'a Shelf, id: &str) -> Scripted<'a> {
        Scripted {
            inner,
            id: Id::parse(id).expect("an id"),
            no_meta: false,
            no_extent: false,
            fails: None,
            asked: RefCell::new(Vec::new()),
            listed: RefCell::new(Vec::new()),
        }
    }
}

impl Scripted<'_> {
    fn broken(&self, call: Call) -> Result<(), StoreError> {
        if self.fails == Some(call) {
            return Err(StoreError::Missing("the store failed".to_owned()));
        }
        Ok(())
    }
}

impl Entries for Scripted<'_> {
    fn capture(&mut self, _input: &Capture<'_>) -> Result<Captured, CaptureError> {
        panic!("a check must not call capture")
    }

    fn set_meta(&mut self, _id: Id, _meta: &Meta) -> Result<u64, StoreError> {
        panic!("a check must not call set_meta")
    }

    fn read(
        &self,
        id: Id,
        generation: Generation,
        records: RecordRange,
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        self.listed.borrow_mut().push((id, generation.0));
        if id == self.id {
            self.broken(Call::Read)?;
        }
        self.inner.read(id, generation, records)
    }

    fn meta(&self, id: Id) -> Result<Option<Meta>, StoreError> {
        if id == self.id {
            self.broken(Call::Meta)?;
        }
        if self.no_meta && id == self.id {
            return Ok(None);
        }
        self.inner.meta(id)
    }

    fn changes(&self, _since: &Cursor) -> Result<(Vec<Change>, Cursor), StoreError> {
        panic!("a check must not call changes")
    }

    fn by_capture(&self, label: &CaptureLabel) -> Result<Option<Head>, StoreError> {
        self.inner.by_capture(label)
    }

    fn extent(
        &self,
        id: Id,
        generation: Option<Generation>,
    ) -> Result<Option<(Generation, u64)>, StoreError> {
        self.asked
            .borrow_mut()
            .push((id, generation.map(|found| found.0)));
        if id == self.id {
            self.broken(if generation.is_none() {
                Call::Newest
            } else {
                Call::Asked
            })?;
        }
        if self.no_extent && id == self.id && generation.is_none() {
            return Ok(None);
        }
        self.inner.extent(id, generation)
    }

    fn captures_with(&self, part: &str) -> Result<Vec<(Id, CaptureLabel)>, StoreError> {
        self.inner.captures_with(part)
    }

    fn by_shorts(&self, shorts: &[Short]) -> Result<Vec<Id>, StoreError> {
        self.broken(Call::Short)?;
        self.inner.by_shorts(shorts)
    }
}

struct Refusing;

impl Refusing {
    fn asked<T>() -> T {
        panic!("a ref that is no id asks the store nothing")
    }
}

impl Entries for Refusing {
    fn capture(&mut self, _input: &Capture<'_>) -> Result<Captured, CaptureError> {
        panic!("a check must not call capture")
    }

    fn set_meta(&mut self, _id: Id, _meta: &Meta) -> Result<u64, StoreError> {
        panic!("a check must not call set_meta")
    }

    fn read(
        &self,
        _id: Id,
        _generation: Generation,
        _records: RecordRange,
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        Self::asked()
    }

    fn meta(&self, _id: Id) -> Result<Option<Meta>, StoreError> {
        Self::asked()
    }

    fn changes(&self, _since: &Cursor) -> Result<(Vec<Change>, Cursor), StoreError> {
        panic!("a check must not call changes")
    }

    fn by_capture(&self, _label: &CaptureLabel) -> Result<Option<Head>, StoreError> {
        Self::asked()
    }

    fn extent(
        &self,
        _id: Id,
        _generation: Option<Generation>,
    ) -> Result<Option<(Generation, u64)>, StoreError> {
        Self::asked()
    }

    fn captures_with(&self, _part: &str) -> Result<Vec<(Id, CaptureLabel)>, StoreError> {
        Self::asked()
    }

    fn by_shorts(&self, _shorts: &[Short]) -> Result<Vec<Id>, StoreError> {
        Self::asked()
    }
}

fn cite(entry: &str, anchor: Option<&str>, quote: &str) -> Citation {
    Citation {
        entry: entry.to_owned(),
        anchor: anchor.map(str::to_owned),
        quote: quote.to_owned(),
        line: 1,
    }
}

fn judged_with(entries: &dyn Entries, citations: &[Citation], options: &Options) -> Vec<Outcome> {
    let readers = readers();
    let fetched = fetch(citations, entries, &readers, 5).expect("fetched");
    judge(&fetched, options)
}

fn judged(entries: &dyn Entries, citations: &[Citation]) -> Vec<Outcome> {
    judged_with(entries, citations, &OPTIONS)
}

fn one(entries: &dyn Entries, entry: &str, anchor: Option<&str>, quote: &str) -> Outcome {
    let mut outcomes = judged(entries, &[cite(entry, anchor, quote)]);
    assert_eq!(outcomes.len(), 1, "one citation, one outcome");
    outcomes.remove(0)
}

fn reason(outcome: &Outcome) -> String {
    match &outcome.detail {
        Detail::Locator {
            reason: Reason::Anchor(malformed),
            ..
        } => malformed.to_string(),
        Detail::Locator {
            reason: Reason::Entry(error),
            ..
        } => error.to_string(),
        other => panic!("{other:?}"),
    }
}

fn lacks(entries: &dyn Entries, citations: &[Citation]) -> bool {
    fetch(citations, entries, &readers(), 5)
        .expect("fetched")
        .lacks_an_entry()
}

fn said(outcome: &Outcome) -> String {
    match &outcome.detail {
        Detail::Found(locator) | Detail::Elsewhere(locator) => locator.to_string(),
        Detail::Nearest(Some(run)) => format!("{} {}", run.locator, run.words),
        Detail::Nearest(None) => "no run".to_owned(),
        Detail::Locator { place, .. } => place.map_or("no place".to_owned(), |at| at.to_string()),
        Detail::Short { words, least } => format!("{words} of {least}"),
        Detail::Entry(error) => error.to_string(),
        Detail::Malformed => "malformed".to_owned(),
    }
}

#[test]
fn a_quote_in_the_cited_records_is_ok_with_its_records() {
    let shelf = shelf();
    let across = "mulched last week the beans went in along";
    let table = [
        (ONE.to_owned(), Some("r2"), NORTH, "#r2"),
        (ONE.to_owned(), Some("r1-3"), across, "#r1-2"),
        (ONE.to_owned(), None, NORTH, "#r2"),
        (short(), None, NORTH, "#r2"),
        (ONE.to_owned(), Some("g1"), SOUTH, "#g1:r2"),
        (ONE.to_owned(), Some("g1:r2"), SOUTH, "#g1:r2"),
    ];
    for (entry, anchor, quote, expected) in table {
        let outcome = one(&shelf, &entry, anchor, quote);
        assert_eq!(outcome.verdict(), Verdict::Ok, "{anchor:?}");
        assert_eq!(said(&outcome), expected, "{anchor:?}");
    }
}

#[test]
fn a_quote_outside_the_cited_records_is_elsewhere_with_its_records() {
    let shelf = shelf();
    let table = [
        (Some("r1"), NORTH, "#r2"),
        (Some("g1:r1"), SOUTH, "#g1:r2"),
        (Some("r1-3"), CARROTS, "#r4"),
    ];
    for (anchor, quote, expected) in table {
        let outcome = one(&shelf, ONE, anchor, quote);
        assert_eq!(outcome.verdict(), Verdict::Elsewhere, "{anchor:?}");
        assert!(outcome.verdict().passes());
        assert_eq!(said(&outcome), expected, "{anchor:?}");
    }
}

#[test]
fn a_changed_word_is_missing_with_the_nearest_run() {
    let shelf = shelf();
    let changed = "the beans went in across the north fence";
    let whole = one(&shelf, ONE, None, changed);
    assert_eq!(whole.verdict(), Verdict::NotFound);
    assert_eq!(said(&whole), format!("#r2 {NORTH}"));
    let cited = one(&shelf, ONE, Some("r3"), changed);
    assert_eq!(cited.verdict(), Verdict::NotFound);
    assert_eq!(said(&cited), format!("#r3 {PEAS}"));
}

#[test]
fn a_short_quote_of_a_sound_citation_is_too_short_wherever_it_stands() {
    let shelf = shelf();
    let renders = Arc::new(AtomicUsize::new(0));
    let readers: Vec<Box<dyn Reader>> = vec![Box::new(Counted(Arc::clone(&renders)))];
    let mut citations = [
        cite(ONE, Some("r2"), "the beans"),
        cite(ONE, Some("r1"), "the beans"),
        cite(ONE, Some("r1"), "zzz yyy"),
    ];
    for (at, citation) in citations.iter_mut().enumerate() {
        citation.line = at + 1;
    }
    let fetched = fetch(&citations, &shelf, &readers, 5).expect("fetched");
    let outcomes = judge(&fetched, &OPTIONS);
    let seen: Vec<(usize, Verdict, String)> = outcomes
        .iter()
        .map(|outcome| (outcome.citation.line, outcome.verdict(), said(outcome)))
        .collect();
    assert_eq!(
        seen,
        [
            (1, Verdict::TooShort, "2 of 6".to_owned()),
            (2, Verdict::TooShort, "2 of 6".to_owned()),
            (3, Verdict::TooShort, "2 of 6".to_owned()),
        ]
    );
    assert!(outcomes.iter().all(|outcome| !outcome.verdict().passes()));
    assert_eq!(renders.load(Ordering::SeqCst), 0);
    let looser = Options {
        least_words: 3,
        hint_width: 300,
    };
    let citations = [cite(ONE, Some("r2"), "the beans went")];
    let fetched = fetch(&citations, &shelf, &readers, 5).expect("fetched");
    let outcomes = judge(&fetched, &looser);
    assert_eq!(outcomes[0].verdict(), Verdict::Ok);
    assert_eq!(renders.load(Ordering::SeqCst), 1);
}

#[test]
fn an_entry_that_is_none_several_or_unread_has_its_own_verdict() {
    let alike = "11JC5Q3V7XKM4P8R2T6W9YB0DE";
    let both = shelf().with_id(Id::parse(alike).expect("an id"), "lines", None, FENCE);
    let outcome = one(&both, &short(), None, NORTH);
    assert_eq!(outcome.verdict(), Verdict::SeveralEntries);
    match &outcome.detail {
        Detail::Entry(error) => assert!(
            matches!(&**error, Error::Ambiguous { entries, .. } if entries.len() == 2),
            "{error:?}"
        ),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        said(&outcome),
        format!(
            "{} names 2 entries: {ONE}, {alike}; give the id of one",
            short()
        )
    );

    let shelf = shelf();
    for entry in [NONE, "0000000000"] {
        let outcome = one(&shelf, entry, None, NORTH);
        assert_eq!(outcome.verdict(), Verdict::NoEntry, "{entry}");
        assert!(
            matches!(&outcome.detail, Detail::Entry(error) if matches!(&**error, Error::NoEntry(_)))
        );
    }
    let lower = one(&shelf, &ONE.to_lowercase(), None, NORTH);
    assert_eq!(lower.verdict(), Verdict::NotAnId);
    assert!(matches!(lower.detail, Detail::Malformed));
    for entry in ["5c3a9e1f-0b7d-4c2e-9a41-7f2d8e6b1c03", "recall"] {
        let outcome = one(&Refusing, entry, None, NORTH);
        assert_eq!(outcome.verdict(), Verdict::NotAnId, "{entry}");
        assert!(matches!(outcome.detail, Detail::Malformed), "{entry}");
    }
    let unread = one(&shelf, &id(3).to_string(), None, NORTH);
    assert_eq!(unread.verdict(), Verdict::UnreadKind);
    assert!(
        matches!(&unread.detail, Detail::Entry(error) if matches!(&**error, Error::UnreadKind { .. }))
    );

    let mut bare = Scripted::of(&shelf, ONE);
    bare.no_meta = true;
    let outcome = one(&bare, &short(), None, NORTH);
    assert_eq!(outcome.verdict(), Verdict::NoEntry);
    assert_eq!(said(&outcome), format!("no entry {ONE}"));
    assert!(bare.asked.borrow().is_empty());
    assert!(bare.listed.borrow().is_empty());

    let mut headless = Scripted::of(&shelf, ONE);
    headless.no_extent = true;
    let outcome = one(&headless, ONE, None, NORTH);
    assert_eq!(outcome.verdict(), Verdict::NoEntry);
    assert_eq!(said(&outcome), format!("no entry {ONE}"));
    assert!(
        matches!(&outcome.detail, Detail::Entry(error) if matches!(&**error, Error::NoEntry(Target::Entry(_))))
    );
}

#[test]
fn an_anchor_is_no_locator_or_is_outside_the_entry() {
    let shelf = shelf();
    let forms = "use #r<a>, #r<a>-<b>, #g<n> or #g<n>:r<a>-<b>";
    let table = [
        (
            "Planting beds > Spring",
            Verdict::NotALocator,
            format!("'#Planting beds > Spring' is not a locator: {forms}"),
        ),
        (
            "r0",
            Verdict::NotALocator,
            "records are numbered from 1".to_owned(),
        ),
        (
            "g0",
            Verdict::NotALocator,
            "generations are numbered from 1".to_owned(),
        ),
        (
            "r7-3",
            Verdict::NotALocator,
            "#r7-3 ends before it starts".to_owned(),
        ),
        (
            "g1:",
            Verdict::NotALocator,
            format!("'#g1:' is not a locator: {forms}"),
        ),
        (
            "g9",
            Verdict::OutsideTheEntry,
            format!("entry {ONE} has no generation 9"),
        ),
        (
            "r99",
            Verdict::OutsideTheEntry,
            format!("entry {ONE} has 4 records: #r99 is outside it"),
        ),
    ];
    for (anchor, verdict, expected) in table {
        let found = one(&shelf, ONE, Some(anchor), NORTH);
        assert_eq!(found.verdict(), verdict, "{anchor}");
        assert_eq!(said(&found), "#r2", "{anchor}");
        assert_eq!(reason(&found), expected, "{anchor}");
        let absent = one(&shelf, ONE, Some(anchor), "zzz yyy xxx www vvv uuu");
        assert_eq!(absent.verdict(), verdict, "{anchor}");
        assert_eq!(said(&absent), "no place", "{anchor}");
    }
}

#[test]
fn the_ten_outcomes_have_ten_verdicts_and_two_pass() {
    let shelf = shelf();
    let alike = "11JC5Q3V7XKM4P8R2T6W9YB0DE";
    let both = shelf.with_id(Id::parse(alike).expect("an id"), "lines", None, FENCE);
    let unread = id(3).to_string();
    let lower = ONE.to_lowercase();
    let short = short();
    let citations = [
        cite(ONE, Some("r2"), NORTH),
        cite(ONE, Some("r1"), NORTH),
        cite(ONE, None, "the beans went in across the north fence"),
        cite(ONE, None, "the beans"),
        cite(&lower, None, NORTH),
        cite(NONE, None, NORTH),
        cite(&short, None, NORTH),
        cite(&unread, None, NORTH),
        cite(ONE, Some("not a locator"), NORTH),
        cite(ONE, Some("r99"), NORTH),
    ];
    let outcomes = judged(&both, &citations);
    let seen: Vec<Verdict> = outcomes.iter().map(Outcome::verdict).collect();
    let expected = [
        Verdict::Ok,
        Verdict::Elsewhere,
        Verdict::NotFound,
        Verdict::TooShort,
        Verdict::NotAnId,
        Verdict::NoEntry,
        Verdict::SeveralEntries,
        Verdict::UnreadKind,
        Verdict::NotALocator,
        Verdict::OutsideTheEntry,
    ];
    assert_eq!(seen, expected);
    let passing: Vec<Verdict> = seen.iter().copied().filter(|v| v.passes()).collect();
    assert_eq!(passing, [Verdict::Ok, Verdict::Elsewhere]);
}

#[test]
fn one_citation_has_one_verdict_by_the_order_of_its_parts() {
    let shelf = shelf();
    let wrong = one(&shelf, NONE, Some("g9"), NORTH);
    assert_eq!(wrong.verdict(), Verdict::NoEntry);
    let place = one(&shelf, ONE, Some("r99"), "fence");
    assert_eq!(place.verdict(), Verdict::OutsideTheEntry);
    assert_eq!(said(&place), "#r2");
    let short = one(&shelf, ONE, None, "zzz");
    assert_eq!(short.verdict(), Verdict::TooShort);
}

#[test]
fn an_elided_quote_is_ok_inside_the_cited_records() {
    let shelf = shelf();
    let quote = "the beds were turned ... along the north fence";
    let outcome = one(&shelf, ONE, Some("r1-2"), quote);
    assert_eq!(outcome.verdict(), Verdict::Ok);
    assert_eq!(said(&outcome), "#r1-2");
    let elsewhere = one(&shelf, ONE, Some("r2-3"), quote);
    assert_eq!(elsewhere.verdict(), Verdict::Elsewhere);
    assert_eq!(said(&elsewhere), "#r1-2");
}

#[test]
fn each_thing_is_asked_once() {
    let shelf = shelf();
    let scripted = Scripted::of(&shelf, ONE);
    let renders = Arc::new(AtomicUsize::new(0));
    let readers: Vec<Box<dyn Reader>> = vec![Box::new(Counted(Arc::clone(&renders)))];
    let short = short();
    let mut citations = [
        cite(ONE, None, NORTH),
        cite(&short, None, NORTH),
        cite(&short, Some("r2"), NORTH),
        cite(ONE, Some("g1"), SOUTH),
        cite(ONE, Some("g1:r2"), SOUTH),
        cite(ONE, Some("g2"), NORTH),
    ];
    for (at, citation) in citations.iter_mut().enumerate() {
        citation.line = at + 1;
    }
    let fetched = fetch(&citations, &scripted, &readers, 5).expect("fetched");
    let outcomes = judge(&fetched, &OPTIONS);
    assert_eq!(outcomes.len(), citations.len());
    for (outcome, citation) in outcomes.iter().zip(&citations) {
        assert_eq!(outcome.verdict(), Verdict::Ok, "{}", citation.line);
        assert_eq!(outcome.citation.line, citation.line);
        assert_eq!(outcome.citation.quote, citation.quote);
    }
    assert_eq!(shelf.shorts.get(), 1);
    assert_eq!(shelf.metas.get(), 3);
    assert_eq!(scripted.asked.borrow().len(), 2);
    assert_eq!(shelf.reads.get(), 2);
    assert_eq!(renders.load(Ordering::SeqCst), 2);
}

#[test]
fn a_check_never_writes() {
    let shelf = shelf();
    let short = short();
    let citations = [
        cite(ONE, None, NORTH),
        cite(&short, Some("r1"), CARROTS),
        cite(ONE, Some("r99"), NORTH),
        cite(NONE, None, NORTH),
        cite(ONE, None, "zzz"),
        cite(&id(4).to_string(), None, NORTH),
        cite(&id(5).to_string(), Some("g1"), NORTH),
    ];
    assert_eq!(judged(&shelf, &citations).len(), citations.len());
}

#[test]
fn an_error_of_the_store_ends_the_fetch() {
    let shelf = shelf();
    let mut failing = Scripted::of(&shelf, TWO);
    failing.fails = Some(Call::Read);
    let citations = [
        cite(ONE, None, NORTH),
        cite(TWO, None, "plant the beans along the fence"),
    ];
    let error = fetch(&citations, &failing, &readers(), 5)
        .err()
        .expect("the store's error");
    assert!(
        matches!(&error, StoreError::Missing(text) if text == "the store failed"),
        "{error:?}"
    );
    assert_eq!(failing.listed.borrow().len(), 2);
}

#[test]
fn an_error_of_the_store_at_a_lookup_ends_the_fetch() {
    let shelf = shelf();
    let fence = "plant the beans along the fence";
    let short = short();
    let table = [
        (Call::Short, cite(&short, None, NORTH)),
        (Call::Meta, cite(ONE, None, NORTH)),
        (Call::Newest, cite(ONE, None, NORTH)),
        (Call::Asked, cite(ONE, Some("g1"), SOUTH)),
    ];
    for (at, (call, citation)) in table.into_iter().enumerate() {
        let mut failing = Scripted::of(&shelf, ONE);
        failing.fails = Some(call);
        let citations = [cite(TWO, None, fence), citation];
        let error = fetch(&citations, &failing, &readers(), 5)
            .err()
            .unwrap_or_else(|| panic!("row {at} gives the store's error"));
        assert!(
            matches!(&error, StoreError::Missing(text) if text == "the store failed"),
            "{error:?}"
        );
        assert!(failing.listed.borrow().is_empty());
    }
}

#[test]
fn a_generation_with_no_record_has_no_text() {
    let shelf = shelf();
    let empty = id(4).to_string();
    let six = "one two three four five six";
    for anchor in [None, Some("g1")] {
        let missing = one(&shelf, &empty, anchor, six);
        assert_eq!(missing.verdict(), Verdict::NotFound, "{anchor:?}");
        assert_eq!(said(&missing), "no run");
        let short = one(&shelf, &empty, anchor, "two words");
        assert_eq!(short.verdict(), Verdict::TooShort, "{anchor:?}");
    }
    for anchor in ["r1", "g1:r1"] {
        let outcome = one(&shelf, &empty, Some(anchor), six);
        assert_eq!(outcome.verdict(), Verdict::OutsideTheEntry, "{anchor}");
        assert_eq!(said(&outcome), "no place");
        assert_eq!(
            reason(&outcome),
            format!("entry {empty} has 0 records: #r1 is outside it")
        );
    }
}

#[test]
fn the_outcomes_come_in_the_drafts_order() {
    let shelf = shelf();
    let fence = "plant the beans along the fence";
    let mut citations = vec![
        cite(ONE, Some("g1"), SOUTH),
        cite(TWO, None, fence),
        cite(ONE, Some("r1"), CARROTS),
        cite(TWO, None, "plant the beans along the gate"),
    ];
    for (at, citation) in citations.iter_mut().enumerate() {
        citation.line = at + 1;
    }
    let scripted = Scripted::of(&shelf, ONE);
    let outcomes = judged(&scripted, &citations);
    let first = Id::parse(ONE).expect("an id");
    let second = Id::parse(TWO).expect("an id");
    assert_eq!(
        *scripted.listed.borrow(),
        [(first, 1), (first, 2), (second, 1)]
    );
    let seen: Vec<(usize, Verdict)> = outcomes
        .iter()
        .map(|outcome| (outcome.citation.line, outcome.verdict()))
        .collect();
    assert_eq!(
        seen,
        [
            (1, Verdict::Ok),
            (2, Verdict::Ok),
            (3, Verdict::Elsewhere),
            (4, Verdict::NotFound)
        ]
    );
}

#[test]
fn the_store_is_asked_the_same_whatever_the_quote() {
    let shelf = shelf();
    let quotes = [NORTH, "the beans", "..."];
    let first = Id::parse(ONE).expect("an id");
    for (anchor, extents, read) in [
        (None, vec![None], 2),
        (Some("r2"), vec![None], 2),
        (Some("not a locator"), vec![None], 2),
        (Some("g9"), vec![None, Some(9)], 2),
        (Some("g1:r99"), vec![None, Some(1)], 1),
        (Some("r99"), vec![None], 2),
    ] {
        for quote in quotes {
            let scripted = Scripted::of(&shelf, ONE);
            fetch(&[cite(ONE, anchor, quote)], &scripted, &readers(), 5).expect("fetched");
            let wanted: Vec<(Id, Option<u32>)> =
                extents.iter().map(|&asked| (first, asked)).collect();
            assert_eq!(*scripted.asked.borrow(), wanted, "{anchor:?} {quote}");
            assert_eq!(
                *scripted.listed.borrow(),
                [(first, read)],
                "{anchor:?} {quote}"
            );
        }
    }
    let mut headless = Scripted::of(&shelf, ONE);
    headless.no_extent = true;
    for quote in quotes {
        let outcome = one(&headless, ONE, Some("not a locator"), quote);
        assert_eq!(outcome.verdict(), Verdict::NoEntry, "{quote}");
        assert_eq!(said(&outcome), format!("no entry {ONE}"), "{quote}");
    }
    let mut failing = Scripted::of(&shelf, ONE);
    failing.fails = Some(Call::Read);
    for quote in quotes {
        let error = fetch(&[cite(ONE, Some("r99"), quote)], &failing, &readers(), 5)
            .err()
            .expect("the store's error");
        assert!(matches!(error, StoreError::Missing(_)), "{quote}");
    }
}

#[test]
fn what_was_fetched_says_whether_an_entry_was_not_found() {
    let shelf = shelf();
    let fence = "plant the beans along the fence";
    assert!(lacks(&shelf, &[cite(NONE, None, NORTH)]));
    assert!(lacks(&shelf, &[cite("0000000000", None, NORTH)]));
    let sound = [cite(ONE, None, NORTH), cite(TWO, None, fence)];
    assert!(!lacks(&shelf, &sound));
    let last = [sound[0].clone(), sound[1].clone(), cite(NONE, None, NORTH)];
    assert!(lacks(&shelf, &last));
    let mut bare = Scripted::of(&shelf, ONE);
    bare.no_meta = true;
    assert!(lacks(&bare, &[cite(&short(), None, NORTH)]));
    let mut headless = Scripted::of(&shelf, ONE);
    headless.no_extent = true;
    assert!(lacks(&headless, &[cite(ONE, None, NORTH)]));

    let alike = "11JC5Q3V7XKM4P8R2T6W9YB0DE";
    let both = shelf.with_id(Id::parse(alike).expect("an id"), "lines", None, FENCE);
    assert!(!lacks(&both, &[cite(&short(), None, NORTH)]));
    for citation in [
        cite(&ONE.to_lowercase(), None, NORTH),
        cite(&id(3).to_string(), None, NORTH),
        cite(ONE, Some("g9"), NORTH),
        cite(ONE, Some("r99"), NORTH),
    ] {
        assert!(
            !lacks(&both, std::slice::from_ref(&citation)),
            "{citation:?}"
        );
    }
    assert!(!lacks(&both, &[]));
}

#[test]
fn the_entry_is_judged_alone_before_its_locator() {
    let shelf = shelf();
    let unread = id(3).to_string();
    for anchor in ["r999", "no locator"] {
        let outcome = one(&shelf, &unread, Some(anchor), NORTH);
        assert_eq!(outcome.verdict(), Verdict::UnreadKind, "{anchor}");
    }
    assert_eq!(shelf.reads.get(), 0);
    let mut headless = Scripted::of(&shelf, &unread);
    headless.no_extent = true;
    for anchor in ["r999", "no locator"] {
        let outcome = one(&headless, &unread, Some(anchor), NORTH);
        assert_eq!(outcome.verdict(), Verdict::UnreadKind, "{anchor}");
    }
    assert!(headless.asked.borrow().is_empty());
    let unknown = one(&shelf, NONE, Some("no locator"), NORTH);
    assert_eq!(unknown.verdict(), Verdict::NoEntry);
    let past = one(&shelf, ONE, Some("r99"), NORTH);
    assert_eq!(past.verdict(), Verdict::OutsideTheEntry);
    assert_eq!(said(&past), "#r2");
    assert_eq!(shelf.reads.get(), 1);
}

#[test]
fn a_failed_locator_is_taken_whole_or_not_at_all() {
    let shelf = shelf();
    let table = [
        ("g1:r0", SOUTH, "no place"),
        ("g1:r99", SOUTH, "#g1:r2"),
        ("g9", SOUTH, "no place"),
        ("g1:r0", BEDS, "#r1"),
        ("g9", BEDS, "#r1"),
        ("g1:r99", BEDS, "#g1:r1"),
        ("r99", "... ...", "no place"),
    ];
    for (anchor, quote, expected) in table {
        let outcome = one(&shelf, ONE, Some(anchor), quote);
        let verdict = if anchor == "g1:r0" {
            Verdict::NotALocator
        } else {
            Verdict::OutsideTheEntry
        };
        assert_eq!(outcome.verdict(), verdict, "{anchor}");
        assert_eq!(said(&outcome), expected, "{anchor} {quote}");
    }
}

#[test]
fn an_entry_with_no_generation_yet_fails_by_what_it_lacks() {
    let shelf = shelf();
    let bare = id(5).to_string();
    let none = format!("entry {bare} has no generation 1");
    let past = format!("entry {bare} has 0 records: #r1 is outside it");
    for (anchor, expected) in [
        ("g1", none.as_str()),
        ("g1:r1", none.as_str()),
        ("r1", past.as_str()),
    ] {
        let outcome = one(&shelf, &bare, Some(anchor), NORTH);
        assert_eq!(outcome.verdict(), Verdict::OutsideTheEntry, "{anchor}");
        assert_eq!(reason(&outcome), expected, "{anchor}");
    }
    let outcome = one(&shelf, &bare, None, NORTH);
    assert_eq!(outcome.verdict(), Verdict::NotFound);
    assert_eq!(said(&outcome), "no run");
    assert_eq!(shelf.reads.get(), 0);
}
