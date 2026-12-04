use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::Path;

use bilbo_entries::files::Files;
use bilbo_entries::forget::Forgotten;
use bilbo_entries::kind::{Claim, Claims, Kind, Proposal, Refusal};
use bilbo_entries::remember::{Before, Error, Made, MadeAnswer, Tagging, Text, Word, keep_made};
use bilbo_store::entries::{Entries, Generation, Mark, RecordRange, StoreError};
use bilbo_store::id::Id;
use bilbo_store::labels::{CaptureLabel, Tag, Tags};

use crate::fakes::{FakeEntries, Script, Write, id};

struct Ends(Vec<usize>);

impl Kind for Ends {
    fn name(&self) -> &'static str {
        "page"
    }

    fn claims(&self, _files: &dyn Files, _target: &Path) -> Claims {
        Claims::default()
    }

    fn split(&self, _bytes: &[u8]) -> Result<Vec<usize>, Refusal> {
        Ok(self.0.clone())
    }

    fn propose(
        &self,
        _claim: &Claim,
        _bytes: &[u8],
        _kept: &dyn Fn(&Path) -> Option<Id>,
    ) -> Proposal {
        Proposal {
            id: None,
            id_label: None,
        }
    }
}

struct Lines;

impl Kind for Lines {
    fn name(&self) -> &'static str {
        "page"
    }

    fn claims(&self, _files: &dyn Files, _target: &Path) -> Claims {
        Claims::default()
    }

    fn split(&self, bytes: &[u8]) -> Result<Vec<usize>, Refusal> {
        Ok(bytes
            .iter()
            .enumerate()
            .filter(|(_, byte)| **byte == b'\n')
            .map(|(at, _)| at + 1)
            .collect())
    }

    fn propose(
        &self,
        _claim: &Claim,
        _bytes: &[u8],
        _kept: &dyn Fn(&Path) -> Option<Id>,
    ) -> Proposal {
        Proposal {
            id: None,
            id_label: None,
        }
    }
}

fn label() -> CaptureLabel {
    CaptureLabel::new("url:https://example.org/garden/beds".to_owned()).expect("a label")
}

fn fid(n: u8) -> Id {
    id(100 + n)
}

fn tagging(names: &[&str], cap: usize) -> Tagging {
    Tagging {
        tags: names
            .iter()
            .map(|name| Tag::new(name).expect("a tag"))
            .collect::<BTreeSet<_>>(),
        cap,
    }
}

const TEXT: &[u8] = b"head\nbody\nmore\n";

fn gives(bytes: &[u8]) -> impl Fn(Id, Option<&[u8]>) -> Vec<u8> {
    let bytes = bytes.to_vec();
    move |_, _| bytes.clone()
}

fn same_as_held(text: &[u8]) -> impl Fn(Id, Option<&[u8]>) -> Vec<u8> {
    let text = text.to_vec();
    move |_, held| held.map_or_else(|| text.clone(), <[u8]>::to_vec)
}

fn run(
    entries: &mut FakeEntries,
    minted: Id,
    tags: &Tagging,
    text: &Text<'_>,
    labelled: Option<&bilbo_entries::forget::Labelled<'_>>,
) -> MadeAnswer {
    keep_made(
        entries,
        &Made {
            kind: &Lines,
            label: &label(),
            id: minted,
            tags,
            text,
            labelled,
        },
    )
}

fn plain(entries: &mut FakeEntries, text: &[u8]) -> MadeAnswer {
    run(entries, id(1), &Tagging::default(), &gives(text), None)
}

fn forgotten(n: u8) -> Forgotten {
    forgotten_of(n, b"old\n")
}

fn forgotten_of(n: u8, held: &[u8]) -> Forgotten {
    Forgotten {
        id: fid(n),
        held: Mark::of(held),
        had: label(),
    }
}

fn forgotten_entry(
    entries: FakeEntries,
    kind: &str,
    forgotten: &Forgotten,
    generation: u32,
    records: &[&[u8]],
) -> FakeEntries {
    let name = forgotten.label();
    entries.holding(
        &name,
        forgotten.id,
        kind,
        generation,
        records,
        Tags::default(),
    )
}

#[test]
fn a_made_text_under_a_free_label_is_a_new_entry_with_the_minted_id_and_the_kinds_records() {
    let mut entries = FakeEntries::new().reading();
    let MadeAnswer::Kept {
        id: kept,
        word,
        before,
        records,
        taken_back,
        tagged,
        ..
    } = plain(&mut entries, TEXT)
    else {
        panic!("kept");
    };
    assert_eq!((kept, word, before, records), (id(1), Word::New, None, 3));
    assert!(!taken_back && !tagged);
    let seen = &entries.seen[0];
    assert_eq!(seen.ends, [5, 10, 15]);
    assert_eq!(seen.bytes, TEXT);
    assert_eq!((seen.kind.as_str(), seen.id), ("page", Some(id(1))));
    assert_eq!(seen.label, label().as_str());
}

#[test]
fn the_function_is_handed_the_entrys_own_id_and_the_bytes_it_holds() {
    let mut entries = FakeEntries::new()
        .reading()
        .holding(
            &label(),
            id(2),
            "page",
            1,
            &[b"head\n", b"body\n"],
            Tags::default(),
        )
        .on(label().as_str(), Script::Unchanged);
    let called = RefCell::new(Vec::new());
    let text = |id: Id, held: Option<&[u8]>| {
        called.borrow_mut().push((id, held.map(<[u8]>::to_vec)));
        b"head\nbody\n".to_vec()
    };
    let answer = run(&mut entries, id(9), &Tagging::default(), &text, None);
    assert!(matches!(answer, MadeAnswer::Kept { id: kept, .. } if kept == id(2)));
    assert_eq!(*called.borrow(), [(id(2), Some(b"head\nbody\n".to_vec()))]);
    assert_eq!(entries.seen[0].id, None);
}

#[test]
fn bytes_given_back_as_held_are_unchanged_and_write_no_record() {
    let mut entries = FakeEntries::new()
        .reading()
        .holding(
            &label(),
            id(2),
            "page",
            1,
            &[b"head\n", b"body\n"],
            Tags::default(),
        )
        .on(label().as_str(), Script::Unchanged);
    let before = entries.state();
    let answer = run(
        &mut entries,
        id(9),
        &Tagging::default(),
        &same_as_held(b"other\n"),
        None,
    );
    let MadeAnswer::Kept {
        word,
        records,
        raw_bytes,
        ..
    } = answer
    else {
        panic!("kept");
    };
    assert_eq!((word, records, raw_bytes), (Word::Unchanged, 0, 0));
    assert_eq!(entries.seen[0].bytes, b"head\nbody\n");
    assert_eq!(entries.state(), before);
}

#[test]
fn other_bytes_are_a_new_generation_and_the_answer_names_the_one_before() {
    let mut entries = FakeEntries::new()
        .reading()
        .holding(
            &label(),
            id(2),
            "page",
            1,
            &[b"head\n", b"body\n"],
            Tags::default(),
        )
        .on(label().as_str(), Script::NewGeneration);
    let MadeAnswer::Kept {
        word,
        before,
        records,
        ..
    } = plain(&mut entries, b"head\nchanged\n")
    else {
        panic!("kept");
    };
    assert_eq!(entries.seen[0].bytes, b"head\nchanged\n");
    assert_eq!(word, Word::NewGeneration);
    assert_eq!(
        before,
        Some(Before {
            generation: Generation(1),
            held_records: true
        })
    );
    assert_eq!(records, 2);
}

#[test]
fn a_text_that_opens_with_the_records_held_is_appended_and_counts_what_was_added() {
    let held = |entries: FakeEntries| {
        entries.holding(&label(), id(2), "page", 1, &[b"head\n"], Tags::default())
    };
    let mut entries = held(FakeEntries::new().reading());
    let MadeAnswer::Kept {
        word,
        records,
        raw_bytes,
        ..
    } = plain(&mut entries, b"head\nnew\n")
    else {
        panic!("kept");
    };
    assert_eq!((word, records, raw_bytes), (Word::Appended, 1, 4));
    assert_eq!(
        entries.kept[&(id(2), Generation(1))],
        [b"head\n".to_vec(), b"new\n".to_vec()]
    );

    let mut open = held(FakeEntries::new().reading()).on(label().as_str(), Script::Appended);
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        plain(&mut open, b"other\nnew\n")
    }));
    assert!(stopped.is_err(), "a scripted word is held to the store's");

    let mut same = held(FakeEntries::new().reading()).on(label().as_str(), Script::Appended);
    let stopped =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plain(&mut same, b"head\n")));
    assert!(
        stopped.is_err(),
        "the bytes the entry holds are unchanged, never appended"
    );

    let mut joined = FakeEntries::new()
        .reading()
        .holding(&label(), id(2), "page", 1, &[b"a"], Tags::default())
        .on(label().as_str(), Script::NewGeneration);
    let MadeAnswer::Kept { word, .. } = keep_made(
        &mut joined,
        &Made {
            kind: &Ends(vec![2]),
            label: &label(),
            id: id(1),
            tags: &Tagging::default(),
            text: &gives(b"ab"),
            labelled: None,
        },
    ) else {
        panic!("kept");
    };
    assert_eq!(word, Word::NewGeneration);
}

#[test]
fn a_forgotten_entry_of_the_label_is_taken_back_with_its_two_names_and_kept_into() {
    let main = forgotten(1);
    let notes = CaptureLabel::new("notes:main".to_owned()).expect("a label");
    let summary = CaptureLabel::new("summary:main".to_owned()).expect("a label");
    let derived = [
        Forgotten {
            id: fid(2),
            held: Mark::of(b"n\n"),
            had: notes.clone(),
        },
        Forgotten {
            id: fid(3),
            held: Mark::of(b"s\n"),
            had: summary.clone(),
        },
    ];
    let mut entries = forgotten_entry(FakeEntries::new().reading(), "page", &main, 2, &[]);
    for entry in &derived {
        entries = forgotten_entry(entries, "notes", entry, 1, &[]);
    }
    entries = entries.on(label().as_str(), Script::Appended);
    let names = vec![notes.clone(), summary.clone()];
    let labelled = move |_: Id| names.clone();
    let answer = run(
        &mut entries,
        id(9),
        &Tagging::default(),
        &gives(TEXT),
        Some(&labelled),
    );
    let MadeAnswer::Kept {
        id: kept,
        word,
        before,
        taken_back,
        stored_bytes,
        ..
    } = answer
    else {
        panic!("kept");
    };
    assert_eq!((kept, word, taken_back), (main.id, Word::Appended, true));
    assert_eq!(
        before,
        Some(Before {
            generation: Generation(2),
            held_records: false
        })
    );
    assert_eq!(
        entries.writes,
        [
            Write::Meta(fid(2), Some(notes)),
            Write::Meta(fid(3), Some(summary)),
            Write::Meta(main.id, Some(label())),
            Write::Capture(label().to_string()),
        ]
    );
    assert_eq!(entries.seen[0].id, None);
    assert!(stored_bytes >= 3 * crate::fakes::ADOPTED);
}

#[test]
fn a_forgotten_entry_of_another_kind_is_left_and_a_new_entry_made() {
    let other = forgotten(1);
    let mut entries = forgotten_entry(FakeEntries::new().reading(), "other", &other, 2, &[]);
    let MadeAnswer::Kept {
        id: kept,
        word,
        taken_back,
        ..
    } = plain(&mut entries, TEXT)
    else {
        panic!("kept");
    };
    assert_eq!((kept, word, taken_back), (id(1), Word::New, false));
    assert_eq!(entries.writes, [Write::Capture(label().to_string())]);
}

#[test]
fn a_forget_stopped_before_its_capture_answers_what_the_capture_did() {
    for (text, script, word) in [
        (
            b"head\nbody\n".as_slice(),
            Script::Unchanged,
            Word::Unchanged,
        ),
        (
            b"head\nchanged\n".as_slice(),
            Script::NewGeneration,
            Word::NewGeneration,
        ),
    ] {
        let still = forgotten_of(1, b"head\nbody\n");
        let mut entries = forgotten_entry(
            FakeEntries::new().reading(),
            "page",
            &still,
            1,
            &[b"head\n", b"body\n"],
        )
        .on(label().as_str(), script);
        let answer = run(&mut entries, id(9), &Tagging::default(), &gives(text), None);
        assert_eq!(entries.seen[0].bytes, text);
        let MadeAnswer::Kept {
            id: kept,
            word: said,
            before,
            taken_back,
            ..
        } = answer
        else {
            panic!("kept");
        };
        assert_eq!((kept, said, taken_back), (still.id, word, true));
        assert_eq!(
            before,
            Some(Before {
                generation: Generation(1),
                held_records: true
            })
        );
        assert_eq!(entries.seen[0].id, None);
    }
}

#[test]
fn a_way_back_stopped_after_the_labels_write_is_finished_by_the_same_keep() {
    let gone = forgotten(1);
    let mut entries = forgotten_entry(FakeEntries::new().reading(), "page", &gone, 2, &[])
        .on(label().as_str(), Script::Appended);
    entries
        .kept
        .insert((gone.id, Generation(1)), vec![b"old\n".to_vec()]);
    entries.fail_write = Some(2);
    let first = plain(&mut entries, TEXT);
    assert!(matches!(first, MadeAnswer::AtCapture { id: stopped, .. } if stopped == gone.id));
    assert_eq!(entries.writes, [Write::Meta(gone.id, Some(label()))]);
    let MadeAnswer::Kept {
        id: kept,
        word,
        before,
        taken_back,
        ..
    } = plain(&mut entries, TEXT)
    else {
        panic!("kept");
    };
    assert_eq!((kept, word, taken_back), (gone.id, Word::Appended, false));
    assert_eq!(
        before,
        Some(Before {
            generation: Generation(2),
            held_records: false
        })
    );
    assert_eq!(entries.metas.len(), 1);
    let again = entries
        .read(gone.id, Generation(2), RecordRange { first: 1, count: 3 })
        .expect("generation 2 reads back");
    assert_eq!(again.concat(), TEXT);
    assert_eq!(entries.kept[&(gone.id, Generation(1))], [b"old\n".to_vec()]);
}

fn opaque(line: &str) -> Vec<u8> {
    let mut text = "x\n".repeat(8).into_bytes();
    text.extend_from_slice(format!("\"{line}\"\n").as_bytes());
    text
}

#[test]
fn a_record_the_store_would_replace_is_refused_with_its_line_before_any_write() {
    let encoded = opaque(&"Zm9v".repeat(75));
    let mut entries = FakeEntries::new().reading();
    let MadeAnswer::Refused(reason) = plain(&mut entries, &encoded) else {
        panic!("refused");
    };
    assert_eq!(
        reason,
        "the store would keep only a placeholder for line 9 of its text, which it takes for encoded data"
    );
    assert!(entries.writes.is_empty());

    let gone = forgotten(1);
    let mut entries = forgotten_entry(FakeEntries::new().reading(), "page", &gone, 2, &[]);
    let before = entries.state();
    assert!(matches!(
        plain(&mut entries, &encoded),
        MadeAnswer::Refused(_)
    ));
    assert!(entries.writes.is_empty());
    assert_eq!(entries.state(), before);

    let passes = opaque(&"a".repeat(300));
    let mut entries = FakeEntries::new().reading();
    assert!(matches!(
        plain(&mut entries, &passes),
        MadeAnswer::Kept { .. }
    ));
}

#[test]
fn a_tag_past_the_cap_refuses_before_anything_is_written() {
    let full = tagging(&["a", "b", "c"], 2);
    let expected = "its entry would carry more than tag.cap tags (2)";
    let mut free = FakeEntries::new().reading();
    assert!(
        matches!(run(&mut free, id(1), &full, &gives(TEXT), None), MadeAnswer::Refused(reason) if reason == expected)
    );
    assert!(free.writes.is_empty());

    let carried = crate::carried(&[("a", crate::by_person()), ("b", crate::by_person())]);
    let mut kept = FakeEntries::new().reading().holding(
        &label(),
        id(2),
        "page",
        1,
        &[b"head\n"],
        carried.clone(),
    );
    let adding = tagging(&["c"], 2);
    assert!(
        matches!(run(&mut kept, id(1), &adding, &gives(TEXT), None), MadeAnswer::Refused(reason) if reason == expected)
    );
    assert!(kept.writes.is_empty());

    let gone = forgotten(1);
    let mut entries = forgotten_entry(FakeEntries::new().reading(), "page", &gone, 2, &[]);
    entries.metas.get_mut(&gone.id).expect("meta").labels.tags = carried;
    let before = entries.state();
    assert!(
        matches!(run(&mut entries, id(1), &adding, &gives(TEXT), None), MadeAnswer::Refused(reason) if reason == expected)
    );
    assert!(entries.writes.is_empty());
    assert_eq!(entries.state(), before);
}

#[test]
fn tags_are_added_to_an_unchanged_entry() {
    let mut entries = FakeEntries::new()
        .reading()
        .holding(&label(), id(2), "page", 1, &[b"head\n"], Tags::default())
        .on(label().as_str(), Script::Unchanged);
    let tags = tagging(&["library"], 5);
    let answer = run(&mut entries, id(9), &tags, &same_as_held(b"x\n"), None);
    let MadeAnswer::Kept { word, tagged, .. } = answer else {
        panic!("kept");
    };
    assert_eq!((word, tagged), (Word::Unchanged, true));
    let carried: Vec<_> = entries.metas[&id(2)]
        .labels
        .tags
        .carried()
        .map(|(tag, _)| tag.clone())
        .collect();
    assert_eq!(carried, [Tag::new("library").expect("a tag")]);
}

#[test]
fn a_failure_before_the_capture_at_it_and_after_it_are_told_apart() {
    let mut before = FakeEntries::new().reading();
    before.lookup_fails = true;
    assert!(matches!(
        plain(&mut before, TEXT),
        MadeAnswer::BeforeCapture(Error::Store(StoreError::Stopped(_)))
    ));

    let mut at = FakeEntries::new()
        .reading()
        .on(label().as_str(), Script::Failure);
    assert!(
        matches!(plain(&mut at, TEXT), MadeAnswer::AtCapture { id: stopped, .. } if stopped == id(1))
    );

    let mut after = FakeEntries::new()
        .reading()
        .holding(&label(), id(2), "page", 1, &[b"head\n"], Tags::default())
        .on(label().as_str(), Script::Unchanged);
    after.fail_write = Some(2);
    let tags = tagging(&["library"], 5);
    let answer = run(&mut after, id(9), &tags, &same_as_held(b"x\n"), None);
    assert!(matches!(answer, MadeAnswer::AtTags { id: stopped, .. } if stopped == id(2)));
}

#[test]
fn the_store_is_asked_once_about_forgotten_entries_and_only_for_a_free_label() {
    let asked = |entries: &FakeEntries| {
        entries
            .asked
            .borrow()
            .iter()
            .filter(|part| part.starts_with("forgotten:"))
            .count()
    };
    let gone = forgotten(1);
    let mut free = forgotten_entry(FakeEntries::new().reading(), "page", &gone, 2, &[]);
    assert!(matches!(plain(&mut free, TEXT), MadeAnswer::Kept { .. }));
    assert_eq!(asked(&free), 1);
    let mut held = FakeEntries::new().reading().holding(
        &label(),
        id(2),
        "page",
        1,
        &[b"head\n"],
        Tags::default(),
    );
    assert!(matches!(plain(&mut held, TEXT), MadeAnswer::Kept { .. }));
    assert_eq!(asked(&held), 0);
}

#[test]
fn a_refusal_the_store_gives_at_the_capture_is_said_in_its_words() {
    let held = id(1);
    for (script, words) in [
        (
            Script::IdHeld(None),
            format!("its id {held} is held by another entry"),
        ),
        (
            Script::Records("x".to_owned()),
            "its records do not cover it: x".to_owned(),
        ),
        (
            Script::TooLarge,
            "it is too large to keep: a frame holds at most 4 GiB".to_owned(),
        ),
    ] {
        let owns = matches!(script, Script::IdHeld(_));
        let mut entries = FakeEntries::new().reading().holding(
            &CaptureLabel::new("url:other".to_owned()).expect("a label"),
            id(5),
            "page",
            1,
            &[b"o\n"],
            Tags::default(),
        );
        if owns {
            entries = entries.held(held, "page", Tags::default());
        }
        let mut entries = entries.on(label().as_str(), script);
        let before = entries.state();
        let MadeAnswer::Refused(reason) = plain(&mut entries, TEXT) else {
            panic!("refused");
        };
        assert_eq!(entries.seen[0].id, Some(held));
        assert_eq!(reason, words);
        assert_eq!(entries.state(), before);
    }
}

#[test]
fn a_forget_and_a_way_back_that_both_stopped_leave_the_entry_as_it_was() {
    let still = forgotten_of(1, b"head\nbody\n");
    let mut entries = forgotten_entry(
        FakeEntries::new().reading(),
        "page",
        &still,
        1,
        &[b"head\n", b"body\n"],
    );
    entries.fail_write = Some(2);
    assert!(matches!(
        plain(&mut entries, b"head\nbody\n"),
        MadeAnswer::AtCapture { .. }
    ));
    let held = entries.heads[label().as_str()];
    assert_eq!((held.generation, held.records), (Generation(1), 2));

    let mut same = entries.on(label().as_str(), Script::Unchanged);
    let MadeAnswer::Kept {
        word,
        before,
        taken_back,
        ..
    } = plain(&mut same, b"head\nbody\n")
    else {
        panic!("kept");
    };
    assert_eq!(same.seen[0].bytes, b"head\nbody\n");
    assert_eq!((word, taken_back), (Word::Unchanged, false));
    assert_eq!(
        before,
        Some(Before {
            generation: Generation(1),
            held_records: true
        })
    );
    assert_eq!(
        same.kept[&(still.id, Generation(1))],
        [b"head\n".to_vec(), b"body\n".to_vec()]
    );

    let mut other = same.on(label().as_str(), Script::NewGeneration);
    let MadeAnswer::Kept { word, before, .. } = plain(&mut other, b"head\nchanged\n") else {
        panic!("kept");
    };
    assert_eq!(other.seen[1].bytes, b"head\nchanged\n");
    assert_eq!(word, Word::NewGeneration);
    assert_eq!(before.map(|before| before.generation), Some(Generation(1)));
}

#[test]
fn record_ends_that_do_not_rise_or_cover_are_refused_before_anything_is_written() {
    for ends in [vec![4, 3], vec![1, 1, 3], vec![]] {
        let still = forgotten_of(1, b"old\n");
        let mut entries = forgotten_entry(FakeEntries::new().reading(), "page", &still, 2, &[]);
        let before = entries.state();
        let answer = keep_made(
            &mut entries,
            &Made {
                kind: &Ends(ends.clone()),
                label: &label(),
                id: id(9),
                tags: &Tagging::default(),
                text: &gives(b"abc"),
                labelled: None,
            },
        );
        let MadeAnswer::Refused(reason) = answer else {
            panic!("{ends:?} is refused");
        };
        assert_eq!(reason, "its records do not cover it", "{ends:?}");
        assert!(entries.writes.is_empty(), "{ends:?}");
        assert_eq!(entries.state(), before, "{ends:?}");
    }
}
