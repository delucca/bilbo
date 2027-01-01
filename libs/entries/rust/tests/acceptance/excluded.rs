use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bilbo_entries::exclude::{self, Rule, Rules, Unsent};
use bilbo_entries::files::{Files, Memory, Node};
use bilbo_entries::follows::{self, Follow};
use bilbo_entries::forget::Forgotten;
use bilbo_entries::kind::{Claim, Claims, Kind, Proposal, Refusal};
use bilbo_entries::remember::{self, Error, Met, Outcome, Output, Run, Tagging};
use bilbo_entries::sweep::{Left, Swept, sweep};
use bilbo_store::entries::{Generation, Head, Mark, Stamp};
use bilbo_store::id::Id;
use bilbo_store::labels::{CaptureLabel, Tags};

use crate::fakes::{Counting, FakeEntries, FakeKind, id};
use crate::request;

const SECRET: &str = "sensitivity=restricted|the private text|";
const OPEN: &str = "sensitivity=public|the open text|";

fn kinds() -> Vec<Box<dyn Kind>> {
    vec![Box::new(FakeKind::fielded())]
}

fn entries() -> FakeEntries {
    FakeEntries::new().reading().belonging().resolving()
}

fn by_path(path: &str, files: &dyn Files) -> Rules {
    Rules::new(&[Rule::Path(PathBuf::from(path))], files)
}

fn by_field() -> Rules {
    Rules::new(
        &[Rule::Field {
            name: "sensitivity".into(),
            values: vec!["restricted".into()],
        }],
        &Memory::new(),
    )
}

fn noted(owner: Id) -> CaptureLabel {
    CaptureLabel::new(format!("derive:{owner}")).expect("a label")
}

fn labelled(owner: Id) -> Vec<CaptureLabel> {
    vec![noted(owner)]
}

fn follow(path: &str) -> Follow {
    Follow {
        path: PathBuf::from(path),
        kind: None,
    }
}

fn pass(
    rules: &Rules,
    files: &dyn Files,
    entries: &mut FakeEntries,
    paths: &[&str],
) -> Result<(Swept, Vec<Output>), Error> {
    let kinds = kinds();
    let paths: Vec<Follow> = paths.iter().map(|path| follow(path)).collect();
    let planned = follows::plan(&paths, &kinds, rules, files);
    let swept = sweep(rules, &kinds, &planned, files, &labelled, entries)?;
    let outputs = follows::keep(&planned, &kinds, files, entries)?;
    Ok((swept, outputs))
}

fn swept(rules: &Rules, files: &dyn Files, entries: &mut FakeEntries) -> Vec<Left> {
    let swept = sweep(rules, &kinds(), &[], files, &labelled, entries).expect("a sweep");
    assert!(swept.unread.is_empty(), "{:?}", swept.unread);
    swept.left
}

fn hand(rules: &Rules, files: &dyn Files, entries: &mut FakeEntries, target: &str) -> Output {
    let kinds = kinds();
    let plan = remember::plan(&request(target), &kinds, rules, files).expect("a plan");
    remember::keep(&plan, files, entries).expect("a keep")
}

fn keep(files: &dyn Files, entries: &mut FakeEntries, path: &str) -> Id {
    let kinds = kinds();
    let mut asked = request(path);
    asked.run = Run::Pass;
    asked.tags = Tagging::default();
    let plan = remember::plan(&asked, &kinds, &exclude::NONE, files).expect("a plan");
    let output = remember::keep(&plan, files, entries).expect("a keep");
    match output.items.first().map(|item| &item.outcome) {
        Some(&Outcome::New(id)) => id,
        other => panic!("{path} was not kept: {other:?}"),
    }
}

fn outcomes(output: &Output) -> Vec<(&str, Outcome)> {
    output
        .items
        .iter()
        .map(|item| (item.path.to_str().expect("utf-8"), item.outcome.clone()))
        .collect()
}

fn is_forgotten(entries: &FakeEntries, held: Id) -> bool {
    let Some(label) = entries.metas[&held].labels.capture.clone() else {
        return false;
    };
    Forgotten::read(held, &label).is_some() && entries.heads[label.as_str()].records == 0
}

fn field_words() -> String {
    "exclude names the field sensitivity with the value restricted".into()
}

#[test]
fn an_excluded_path_is_never_read_nor_looked_up() {
    let files = Counting::new(
        Memory::new()
            .file("/t/open.fake", OPEN)
            .file("/t/private/a.fake", OPEN),
    );
    let rules = by_path("/t/private", &files);
    let why = Outcome::Excluded("exclude names the path /t/private".into());

    let mut store = entries();
    let output = hand(&rules, &files, &mut store, "/t");
    assert_eq!(
        outcomes(&output),
        [
            ("/t/open.fake", Outcome::New(id(1))),
            ("/t/private/a.fake", why.clone())
        ]
    );
    assert_eq!(output.claimed, 1);
    assert_eq!(output.tally().refused, 0);

    let (_, outputs) = pass(&rules, &files, &mut store, &["/t"]).expect("a pass");
    assert_eq!(outcomes(&outputs[0])[1], ("/t/private/a.fake", why));

    for path in ["/t/private/a.fake", "/t/private/a.fake.z"] {
        assert_eq!(Counting::count(&files.read_paths, path), 0, "{path}");
        assert_eq!(Counting::count(&files.stamps, path), 0, "{path}");
    }
    assert!(
        !store
            .looked
            .borrow()
            .iter()
            .any(|label| label.contains("private"))
    );
}

#[test]
fn an_excluded_field_is_never_captured_by_a_pass_or_by_hand() {
    let files = Memory::new()
        .file("/t/open.fake", OPEN)
        .file("/t/secret.fake", SECRET);
    let rules = by_field();
    let secret = ("/t/secret.fake", Outcome::Excluded(field_words()));

    let mut passed = entries();
    let (_, outputs) = pass(&rules, &files, &mut passed, &["/t"]).expect("a pass");
    assert_eq!(outcomes(&outputs[0])[1], secret);

    let mut folder = entries();
    let output = hand(&rules, &files, &mut folder, "/t");
    assert_eq!(outcomes(&output)[1], secret);
    assert_eq!(output.claimed, 1);

    let mut file = entries();
    let output = hand(&rules, &files, &mut file, "/t/secret.fake");
    assert_eq!(outcomes(&output), [secret]);
    assert_eq!(output.claimed, 0);

    for store in [passed, folder, file] {
        assert!(
            store.seen.iter().all(|seen| !seen.label.contains("secret")),
            "{:?}",
            store.seen
        );
    }
}

#[test]
fn a_file_whose_stamp_matches_is_read_when_a_field_rule_exists() {
    let files = Memory::new().file("/t/secret.fake", SECRET);
    let mut store = entries();
    keep(&files, &mut store, "/t/secret.fake");
    assert!(store.heads["file:/t/secret.fake"].stamp.is_some());
    let written = store.writes.len();

    let output = hand(&by_field(), &files, &mut store, "/t");

    assert_eq!(
        outcomes(&output),
        [("/t/secret.fake", Outcome::Excluded(field_words()))]
    );
    assert_eq!(store.writes.len(), written);
}

#[test]
fn a_path_rule_alone_reads_no_unchanged_file() {
    let files = Counting::new(
        Memory::new()
            .file("/t/open.fake", OPEN)
            .folder("/t/private"),
    );
    let mut store = entries();
    let held = keep(&files, &mut store, "/t/open.fake");
    files.read_paths.borrow_mut().clear();

    let (_, outputs) =
        pass(&by_path("/t/private", &files), &files, &mut store, &["/t"]).expect("a pass");

    assert_eq!(
        outcomes(&outputs[0]),
        [("/t/open.fake", Outcome::Unchanged(held))]
    );
    assert!(files.read_paths.borrow().is_empty());
}

#[test]
fn a_clear_unchanged_file_ends_as_it_did() {
    const OTHER: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE";
    let text = format!("id={OTHER}|");
    let files = Memory::new().file("/t/a.fake", text.clone());
    let mut store = entries();
    let other = Id::parse(OTHER).expect("an id");
    store = store.kept_under(Some("file:/u/b.fake"), other, "fake", Tags::default());
    store = store.kept_under(Some("file:/t/a.fake"), id(2), "fake", Tags::default());
    if let Some(head) = store.heads.get_mut("file:/t/a.fake") {
        head.stamp = Some(Stamp {
            size: text.len() as u64,
            modified: SystemTime::UNIX_EPOCH,
        });
    }

    let output = hand(&by_field(), &files, &mut store, "/t/a.fake");

    assert_eq!(
        outcomes(&output),
        [("/t/a.fake", Outcome::Unchanged(id(2)))]
    );
}

fn refusal(held: Id) -> Outcome {
    Outcome::Refused(format!(
        "exclude cannot be judged: the fake kind cannot tell it; to take the kept entry out now, run bilbo forget {held}"
    ))
}

#[test]
fn a_document_that_cannot_be_judged_is_refused_and_its_clean_entry_stays() {
    let mut store = entries();
    let held = keep(
        &Memory::new().file("/t/a.fake", OPEN),
        &mut store,
        "/t/a.fake",
    );
    let broken = Memory::new().file("/t/a.fake", "?sensitivity: [|");
    let written = store.writes.len();

    for _ in 0..2 {
        let (swept, outputs) = pass(&by_field(), &broken, &mut store, &["/t"]).expect("a pass");
        assert!(swept.left.is_empty());
        assert_eq!(outcomes(&outputs[0]), [("/t/a.fake", refusal(held))]);
    }
    assert_eq!(store.writes.len(), written);

    let fresh = hand(&by_field(), &broken, &mut entries(), "/t/a.fake");
    assert_eq!(
        outcomes(&fresh),
        [(
            "/t/a.fake",
            Outcome::Refused("exclude cannot be judged: the fake kind cannot tell it".into())
        )]
    );
}

#[test]
fn a_doubt_alone_never_forgets_an_entry() {
    let files = Memory::new().file("/t/a.fake", "?sensitivity: [|");
    let mut store = entries();
    let held = keep(&files, &mut store, "/t/a.fake");
    let written = store.writes.len();

    let (swept, outputs) = pass(&by_field(), &files, &mut store, &["/t"]).expect("a pass");

    assert!(swept.left.is_empty());
    assert_eq!(outcomes(&outputs[0]), [("/t/a.fake", refusal(held))]);
    assert_eq!(store.writes.len(), written);
    assert!(!is_forgotten(&store, held));
}

#[test]
fn the_file_as_it_is_now_decides_where_it_can_be_judged() {
    let mut store = entries();
    let held = keep(
        &Memory::new().file("/t/a.fake", SECRET),
        &mut store,
        "/t/a.fake",
    );
    let unmarked = Memory::new().file("/t/a.fake", OPEN);

    let (swept, outputs) = pass(&by_field(), &unmarked, &mut store, &["/t"]).expect("a pass");

    assert!(swept.left.is_empty());
    assert_eq!(
        outcomes(&outputs[0]),
        [("/t/a.fake", Outcome::NewGeneration(held))]
    );
}

#[test]
fn what_it_kept_last_decides_for_a_file_that_cannot_be_judged_or_read() {
    for now in [
        Memory::new().file("/t/a.fake", "?sensitivity: [|"),
        Memory::new().unreadable("/t/a.fake", Node::File),
    ] {
        let mut store = entries();
        let held = keep(
            &Memory::new().file("/t/a.fake", SECRET),
            &mut store,
            "/t/a.fake",
        );

        let left = swept(&by_field(), &now, &mut store);

        assert_eq!(left.len(), 1);
        assert_eq!((left[0].id, left[0].file), (held, true));
        assert_eq!(left[0].why, field_words());
        assert!(is_forgotten(&store, held));
    }
}

#[test]
fn a_file_that_cannot_be_read_forgets_nothing_and_is_kept_again_untouched() {
    let readable = Memory::new().file("/t/a.fake", OPEN);
    let mut store = entries();
    let held = keep(&readable, &mut store, "/t/a.fake");
    let written = store.writes.len();
    let locked = Memory::new().unreadable("/t/a.fake", Node::File);

    for _ in 0..2 {
        let (swept, _) = pass(&by_field(), &locked, &mut store, &["/t"]).expect("a pass");
        assert!(swept.left.is_empty());
    }
    let (_, outputs) = pass(&by_field(), &readable, &mut store, &["/t"]).expect("a pass");

    assert_eq!(
        outcomes(&outputs[0]),
        [("/t/a.fake", Outcome::Unchanged(held))]
    );
    assert_eq!(store.writes.len(), written);
}

fn family(store: &mut FakeEntries) -> (Memory, Id, Id, Id) {
    let files = Memory::new()
        .file("/t/a.fake", OPEN)
        .file("/t/a.sub.fake", "x|")
        .file("/t/other.fake", "y|");
    let owner = keep(&files, store, "/t/a.fake");
    let sub = keep(&files, store, "/t/a.sub.fake");
    keep(&files, store, "/t/other.fake");
    let notes = id(9);
    let label = noted(owner);
    store
        .kept
        .insert((notes, Generation(1)), vec![b"n|".to_vec()]);
    store.heads.insert(
        label.to_string(),
        Head {
            id: notes,
            generation: Generation(1),
            records: 1,
            mark: Mark::of(b"n|"),
            stamp: None,
        },
    );
    let mut meta = store.metas[&owner].clone();
    meta.id = notes;
    meta.labels.capture = Some(label);
    meta.labels.id = None;
    store.metas.insert(notes, meta);
    (files, owner, sub, notes)
}

#[test]
fn a_kept_entry_is_forgotten_with_what_belongs_to_it() {
    let mut store = entries();
    let (files, owner, sub, notes) = family(&mut store);

    let (swept, _) =
        pass(&by_path("/t/a.fake", &files), &files, &mut store, &["/t"]).expect("a pass");

    assert_eq!(
        swept.left,
        [Left {
            path: PathBuf::from("/t/a.fake"),
            why: "exclude names the path /t/a.fake".into(),
            id: owner,
            held: Some(Generation(1)),
            with: 2,
            file: true,
        }]
    );
    for held in [owner, sub, notes] {
        assert!(is_forgotten(&store, held), "{held}");
    }
}

#[test]
fn a_forget_stopped_anywhere_is_finished_by_the_next_pass() {
    for stopped_at in 1..=6 {
        for by_rule in ["path", "field"] {
            let mut store = entries();
            let (_, owner, sub, notes) = family(&mut store);
            let files = Memory::new()
                .file("/t/a.fake", SECRET)
                .file("/t/a.sub.fake", "x|")
                .file("/t/other.fake", "y|");
            let rules = if by_rule == "path" {
                by_path("/t/a.fake", &files)
            } else {
                by_field()
            };
            store
                .kept
                .insert((owner, Generation(1)), vec![SECRET.as_bytes().to_vec()]);
            store.fail_write = Some(store.writes.len() + stopped_at);

            let kinds = kinds();
            sweep(&rules, &kinds, &[], &files, &labelled, &mut store)
                .expect_err("the store stopped");
            swept(&rules, &files, &mut store);

            for held in [owner, sub, notes] {
                assert!(
                    is_forgotten(&store, held),
                    "{by_rule}, write {stopped_at}: {held}"
                );
            }
        }
    }
}

#[test]
fn a_second_pass_says_and_writes_nothing_and_reads_no_forgotten_entry() {
    for by_rule in ["path", "field"] {
        let mut store = entries();
        let (_, owner, ..) = family(&mut store);
        let files = Counting::new(
            Memory::new()
                .file("/t/a.fake", SECRET)
                .file("/t/a.sub.fake", "x|"),
        );
        let rules = if by_rule == "path" {
            by_path("/t/a.fake", &files)
        } else {
            by_field()
        };
        assert_eq!(swept(&rules, &files, &mut store).len(), 1);
        let written = store.writes.len();
        files.read_paths.borrow_mut().clear();
        store.asked.borrow_mut().clear();

        assert!(swept(&rules, &files, &mut store).is_empty(), "{by_rule}");

        assert_eq!(store.writes.len(), written, "{by_rule}");
        assert_eq!(*store.asked.borrow(), ["file:", "forgotten:"], "{by_rule}");
        assert_eq!(
            Counting::count(&files.read_paths, "/t/a.fake"),
            0,
            "{by_rule}"
        );
        assert!(is_forgotten(&store, owner));
    }
}

fn marked(sensitivity: &str, held: Id) -> String {
    format!("sensitivity={sensitivity}|id={held}|")
}

#[test]
fn a_note_renamed_while_an_excluded_file_takes_its_path_is_moved_not_forgotten() {
    let old = marked("public", id(7));
    for (by_rule, new) in [
        ("field", Some(marked("restricted", id(8)))),
        ("field", Some(SECRET.to_owned())),
        ("path", Some(marked("public", id(8)))),
        ("path", Some(OPEN.to_owned())),
        ("path", None),
    ] {
        let case = format!("{by_rule}, {new:?}");
        let mut store = entries();
        keep(
            &Memory::new().file("/t/a.fake", old.as_str()),
            &mut store,
            "/t/a.fake",
        );
        let mut files = Memory::new().file("/t/b.fake", old.as_str());
        if let Some(new) = &new {
            files = files.file("/t/a.fake", new.as_str());
        }
        let rules = if by_rule == "path" {
            by_path("/t/a.fake", &files)
        } else {
            by_field()
        };
        if new.is_some() {
            assert!(
                exclude::unsendable(&rules, &kinds(), &files, &store, id(7))
                    .expect("asked")
                    .is_some(),
                "{case}"
            );
        }
        store.fail_write = Some(store.writes.len() + 1);
        pass(&rules, &files, &mut store, &["/t"]).expect_err("the store stopped");

        let (swept, _) = pass(&rules, &files, &mut store, &["/t"]).expect("a pass");

        assert!(swept.left.is_empty(), "{case}: {:?}", swept.left);
        assert!(!is_forgotten(&store, id(7)), "{case}");
        assert_eq!(store.heads["file:/t/b.fake"].id, id(7), "{case}");
        assert!(!store.heads.contains_key("file:/t/a.fake"), "{case}");

        let written = store.writes.len();
        let (swept, _) = pass(&rules, &files, &mut store, &["/t"]).expect("a pass");
        assert!(swept.left.is_empty(), "{case}");
        assert_eq!(store.writes.len(), written, "{case}");
    }
}

#[test]
fn a_marked_note_no_other_file_holds_is_forgotten_whatever_its_id_became() {
    let old = marked("public", id(7));
    for (now, other) in [
        (SECRET.to_owned(), None),
        (marked("restricted", id(8)), None),
        (SECRET.to_owned(), Some(marked("restricted", id(7)))),
        (marked("restricted", id(7)), Some(old.clone())),
    ] {
        let case = format!("{now} {other:?}");
        let mut store = entries();
        keep(
            &Memory::new().file("/t/a.fake", old.as_str()),
            &mut store,
            "/t/a.fake",
        );
        let mut files = Memory::new().file("/t/a.fake", now.as_str());
        if let Some(other) = &other {
            files = files.file("/t/b.fake", other.as_str());
        }

        let (swept, _) = pass(&by_field(), &files, &mut store, &["/t"]).expect("a pass");

        assert_eq!(swept.left.len(), 1, "{case}");
        assert!(is_forgotten(&store, id(7)), "{case}");
    }
}

#[test]
fn a_private_file_that_takes_the_path_with_another_entrys_id_forgets_no_clean_note() {
    let first = marked("public", id(7));
    let second = marked("public", id(8));
    let mut store = entries();
    let before = Memory::new()
        .file("/t/a.fake", first.as_str())
        .file("/t/c.fake", second.as_str());
    keep(&before, &mut store, "/t/a.fake");
    keep(&before, &mut store, "/t/c.fake");
    let files = Memory::new()
        .file("/t/a.fake", marked("restricted", id(8)))
        .file("/t/b.fake", first.as_str())
        .file("/t/c.fake", second.as_str());

    let (swept, _) = pass(&by_field(), &files, &mut store, &["/t"]).expect("a pass");

    assert!(swept.left.is_empty(), "{:?}", swept.left);
    assert_eq!(store.heads["file:/t/b.fake"].id, id(7));
    assert_eq!(store.heads["file:/t/c.fake"].id, id(8));
}

#[test]
fn an_entry_no_follow_covers_is_forgotten_too() {
    let files = Memory::new()
        .file("/t/a.fake", OPEN)
        .file("/u/b.fake", OPEN);
    let mut store = entries();
    let held = keep(&files, &mut store, "/u/b.fake");

    let (swept, _) = pass(&by_path("/u", &files), &files, &mut store, &["/t"]).expect("a pass");

    assert_eq!(swept.left.len(), 1);
    assert!(is_forgotten(&store, held));
}

#[test]
fn an_entry_whose_file_is_gone_is_judged_by_what_it_held() {
    let empty = Memory::new().folder("/t");
    for (rules, text, leaves) in [
        (by_path("/t/a.fake", &empty), OPEN, true),
        (by_path("/t/b.fake", &empty), OPEN, false),
        (by_field(), SECRET, true),
        (by_field(), OPEN, false),
    ] {
        let mut store = entries();
        let held = keep(
            &Memory::new().file("/t/a.fake", text),
            &mut store,
            "/t/a.fake",
        );

        let left = swept(&rules, &empty, &mut store);

        assert_eq!(left.iter().any(|left| !left.file), leaves, "{text}");
        assert_eq!(is_forgotten(&store, held), leaves, "{text}");
    }
}

#[test]
fn a_withdrawn_entry_is_judged_by_the_last_text_it_held() {
    let mut store = entries();
    let held = keep(
        &Memory::new().file("/t/a.fake", SECRET),
        &mut store,
        "/t/a.fake",
    );
    store.kept.insert((held, Generation(2)), Vec::new());
    if let Some(head) = store.heads.get_mut("file:/t/a.fake") {
        head.generation = Generation(2);
        head.records = 0;
    }

    let left = swept(&by_field(), &Memory::new(), &mut store);

    assert_eq!(left.len(), 1);
    assert_eq!(left[0].held, Some(Generation(1)));
}

#[test]
fn an_excluded_file_named_by_hand_does_not_bring_its_entry_back() {
    let files = Memory::new().file("/t/a.fake", SECRET);
    let mut store = entries();
    let held = keep(&files, &mut store, "/t/a.fake");
    swept(&by_field(), &files, &mut store);
    let written = store.writes.len();

    let rules = [by_field(), by_path("/t/a.fake", &files)];
    for rules in &rules {
        let output = hand(rules, &files, &mut store, "/t/a.fake");
        assert!(matches!(output.items[0].outcome, Outcome::Excluded(_)));
    }

    assert_eq!(store.writes.len(), written);
    assert!(is_forgotten(&store, held));
}

#[test]
fn a_file_kept_out_comes_in_once_no_rule_names_it_and_a_forgotten_one_is_passed_over() {
    let files = Memory::new()
        .file("/t/kept.fake", SECRET)
        .file("/t/new.fake", "sensitivity=restricted|new|");
    let mut store = entries();
    let held = keep(&files, &mut store, "/t/kept.fake");
    if let Some(head) = store.heads.get_mut("file:/t/kept.fake") {
        head.mark = Mark::of(SECRET.as_bytes());
    }
    let (_, outputs) = pass(&by_field(), &files, &mut store, &["/t"]).expect("a pass");
    assert_eq!(outputs[0].claimed, 0);
    assert!(is_forgotten(&store, held));

    let (_, outputs) = pass(&exclude::NONE, &files, &mut store, &["/t"]).expect("no rule");

    assert_eq!(outputs[0].items[0].outcome, Outcome::Unchanged(held));
    assert!(matches!(
        outputs[0].items[0].forgotten,
        Some(Met::Own { .. })
    ));
    assert!(matches!(outputs[0].items[1].outcome, Outcome::New(_)));
}

#[test]
fn with_no_rule_the_sweep_asks_the_store_and_the_disk_nothing() {
    let files = Counting::new(Memory::new().file("/t/a.fake", SECRET));
    let mut store = entries();
    keep(&files, &mut store, "/t/a.fake");
    store.asked.borrow_mut().clear();
    store.looked.borrow_mut().clear();
    files.read_paths.borrow_mut().clear();
    files.nodes.borrow_mut().clear();

    assert!(swept(&exclude::NONE, &files, &mut store).is_empty());

    assert!(store.asked.borrow().is_empty());
    assert!(store.looked.borrow().is_empty());
    assert!(files.read_paths.borrow().is_empty());
    assert!(files.nodes.borrow().is_empty());
}

#[test]
fn a_rule_over_a_followed_folder_stops_the_pass_before_it_writes() {
    let files = Memory::new()
        .file("/t/sub/a.fake", OPEN)
        .file("/t/sub/new.fake", "sensitivity=public|new|")
        .alias("/link", "/t/sub");
    let cases = [
        ("/t/sub", "/t/sub"),
        ("/t", "/t/sub"),
        ("/t/sub", "/link"),
        ("/link", "/t/sub"),
        ("/t/gone", "/t/gone"),
    ];
    for (rule, followed) in cases {
        let mut store = entries();
        keep(&files, &mut store, "/t/sub/a.fake");
        let written = store.writes.len();

        let error = pass(&by_path(rule, &files), &files, &mut store, &[followed])
            .err()
            .unwrap_or_else(|| panic!("{rule} over {followed}"));

        assert_eq!(
            error.to_string(),
            format!(
                "exclude names the path {rule}, which is or holds the followed {followed}: take one of the two out of the config"
            )
        );
        assert_eq!(store.writes.len(), written);
    }
    let inside = by_path("/t/sub/a.fake", &files);
    pass(&inside, &files, &mut entries(), &["/t/sub"]).expect("a rule inside a follow");
}

#[test]
fn an_entry_the_store_cannot_give_is_said_and_the_rest_are_judged() {
    let files = Memory::new()
        .file("/t/a.fake", SECRET)
        .file("/t/b.fake", "sensitivity=restricted|b|");
    let mut store = entries();
    let first = keep(&files, &mut store, "/t/a.fake");
    let second = keep(&files, &mut store, "/t/b.fake");
    store.fail_meta = Some(store.meta_calls.get() + 1);

    let found = sweep(&by_field(), &kinds(), &[], &files, &labelled, &mut store).expect("a sweep");

    assert_eq!(
        found.unread.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        [first]
    );
    assert_eq!(
        found.left.iter().map(|left| left.id).collect::<Vec<_>>(),
        [second]
    );
}

#[test]
fn an_entry_with_no_path_is_never_judged() {
    let files = Memory::new();
    let mut store = entries();
    for (n, label) in [(1, "url:file:/t/a.fake"), (2, "note:file:/t")] {
        store = store.holding(
            &CaptureLabel::new(label.to_string()).expect("a label"),
            id(n),
            "fake",
            1,
            &[SECRET.as_bytes()],
            Tags::default(),
        );
    }

    assert!(swept(&by_field(), &files, &mut store).is_empty());
    assert!(swept(&by_path("/t", &files), &files, &mut store).is_empty());
    assert!(store.writes.is_empty());
}

#[test]
fn the_sweep_reads_a_claimed_file_only_when_a_moved_note_could_be_in_it() {
    for (by_rule, held, other, unchanged, moved) in [
        (
            "field",
            marked("public", id(7)),
            marked("public", id(8)),
            2,
            1,
        ),
        ("field", OPEN.to_owned(), OPEN.to_owned(), 1, 0),
        (
            "path",
            marked("public", id(7)),
            marked("public", id(8)),
            0,
            1,
        ),
    ] {
        let mut store = entries();
        let before = Memory::new()
            .file("/t/a.fake", held.as_str())
            .file("/t/b.fake", other.as_str())
            .file("/t/c.fake", "unchanged|");
        for path in ["/t/a.fake", "/t/b.fake", "/t/c.fake"] {
            keep(&before, &mut store, path);
        }
        let files = Counting::new(
            before
                .file("/t/a.fake", SECRET)
                .file("/t/b.fake", SECRET)
                .file("/t/new.fake", OPEN),
        );
        let (rules, named) = if by_rule == "path" {
            (by_path("/t/a.fake", &files), 1)
        } else {
            (by_field(), 2)
        };
        let kinds = kinds();
        let planned = follows::plan(&[follow("/t")], &kinds, &rules, &files);

        let swept =
            sweep(&rules, &kinds, &planned, &files, &labelled, &mut store).expect("a sweep");

        let case = format!("{by_rule}, {held}");
        assert_eq!(swept.left.len(), named, "{case}");
        let read = |path: &str| Counting::count(&files.read_paths, path);
        assert_eq!(read("/t/c.fake"), unchanged, "{case}");
        assert_eq!(read("/t/new.fake"), moved, "{case}");
    }
}

#[test]
fn two_notes_of_one_size_and_time_that_swap_forget_no_clean_one() {
    let mut store = entries();
    let (first, second) = (marked("public", id(7)), marked("public", id(8)));
    let before = Memory::new()
        .file("/t/a.fake", first.as_str())
        .file("/t/b.fake", second.as_str());
    keep(&before, &mut store, "/t/a.fake");
    keep(&before, &mut store, "/t/b.fake");
    let files = Memory::new()
        .file("/t/a.fake", second.as_str())
        .file("/t/b.fake", marked("restricted", id(7)));

    let (swept, _) = pass(&by_field(), &files, &mut store, &["/t"]).expect("a pass");

    assert!(swept.left.is_empty(), "{:?}", swept.left);
    assert!(!is_forgotten(&store, id(8)));
}

#[test]
fn under_a_path_rule_alone_a_note_is_sent_only_from_its_own_readable_file() {
    let own = marked("public", id(7));
    let notes: Vec<Box<dyn Kind>> = vec![Box::new(FakeKind {
        promises: true,
        ..FakeKind::fielded()
    })];
    let with = |text: &str| Memory::new().file("/t/a.fake", text);
    for (case, now, said) in [
        ("as kept", with(&own), None),
        (
            "another note's file",
            with(&marked("public", id(8))),
            Some(Unsent::LeftOut),
        ),
        ("a file with no id", with(OPEN), Some(Unsent::LeftOut)),
        (
            "a locked note",
            Memory::new().unreadable("/t/a.fake", Node::File),
            Some(Unsent::NoFile),
        ),
    ] {
        let mut store = entries();
        let held = keep(&with(&own), &mut store, "/t/a.fake");
        let rules = by_path("/elsewhere", &now);

        let found = exclude::unsendable(&rules, &notes, &now, &store, held).expect("asked");

        assert_eq!(found, said, "{case}");
    }
}

#[test]
fn nothing_is_sent_of_an_entry_whose_file_or_text_is_not_clear() {
    let rules = by_field();
    let own = marked("public", id(7));
    let gone_is_gone = || -> Vec<Box<dyn Kind>> {
        vec![Box::new(FakeKind {
            promises: true,
            ..FakeKind::fielded()
        })]
    };
    let with = |text: &str| Memory::new().file("/t/a.fake", text);
    let locked = || Memory::new().unreadable("/t/a.fake", Node::File);
    let gone = || Memory::new().folder("/t");
    let left_out = Some(Unsent::LeftOut);
    let no_file = Some(Unsent::NoFile);
    for (case, held, now, kinds, said) in [
        ("as kept", &own, with(&own), kinds(), None),
        (
            "a file that cannot be told",
            &own,
            with(&format!("?sensitivity={own}")),
            kinds(),
            left_out,
        ),
        (
            "an excluded file",
            &own,
            with(&marked("restricted", id(7))),
            kinds(),
            left_out,
        ),
        (
            "an excluded text behind a clear file",
            &marked("restricted", id(7)),
            with(&own),
            kinds(),
            left_out,
        ),
        (
            "another note's file",
            &own,
            with(&marked("public", id(8))),
            kinds(),
            left_out,
        ),
        ("a file with no id", &own, with(OPEN), kinds(), left_out),
        ("no id at all", &OPEN.to_owned(), with("x|"), kinds(), None),
        ("a locked file", &own, locked(), kinds(), None),
        ("a gone file", &own, gone(), kinds(), None),
        ("a locked note", &own, locked(), gone_is_gone(), no_file),
        ("a gone note", &own, gone(), gone_is_gone(), no_file),
    ] {
        let mut store = entries();
        let held = keep(&with(held), &mut store, "/t/a.fake");

        let found = exclude::unsendable(&rules, &kinds, &now, &store, held).expect("asked");

        assert_eq!(found, said, "{case}");
    }
}

#[test]
fn an_entry_with_nothing_left_has_nothing_to_hold_back() {
    let mut store = entries();
    let files = Memory::new().file("/t/a.fake", SECRET);
    let held = keep(&files, &mut store, "/t/a.fake");
    let rules = by_path("/t/a.fake", &files);
    assert_eq!(swept(&rules, &files, &mut store).len(), 1);

    let found = exclude::unsendable(&rules, &kinds(), &files, &store, held).expect("asked");

    assert_eq!(found, None);
}

#[test]
fn a_gone_file_named_by_hand_is_still_judged() {
    let files = Memory::new().file("/t/a.fake.z", format!("z{SECRET}"));
    for (rules, path, why) in [
        (by_field(), "/t/a.fake.z", field_words()),
        (
            by_path("/t/a.fake.z", &files),
            "/t/a.fake",
            "exclude names the path /t/a.fake.z".to_owned(),
        ),
    ] {
        let mut store = entries();

        let output = hand(&rules, &files, &mut store, "/t/a.fake");

        assert_eq!(outcomes(&output), [(path, Outcome::Excluded(why))]);
        assert!(store.writes.is_empty(), "{:?}", store.writes);
    }
}

#[test]
fn a_note_moved_out_of_a_folder_nobody_can_see_into_is_not_forgotten() {
    let moved = marked("public", id(7));
    let mut store = entries();
    keep(
        &Memory::new().file("/t/old/a.fake", moved.as_str()),
        &mut store,
        "/t/old/a.fake",
    );
    let files = Memory::new()
        .file("/t/new/b.fake", moved.as_str())
        .denied("/t/old/a.fake");

    let (swept, _) =
        pass(&by_path("/t/old", &files), &files, &mut store, &["/t/new"]).expect("a pass");

    assert!(swept.left.is_empty(), "{:?}", swept.left);
    assert!(!is_forgotten(&store, id(7)));
}

#[test]
fn an_excluded_note_renamed_inside_its_excluded_folder_is_forgotten() {
    let moved = marked("public", id(7));
    let mut store = entries();
    keep(
        &Memory::new().file("/t/private/a.fake", moved.as_str()),
        &mut store,
        "/t/private/a.fake",
    );
    let files = Memory::new().file("/t/private/b.fake", moved.as_str());

    let (swept, _) =
        pass(&by_path("/t/private", &files), &files, &mut store, &["/t"]).expect("a pass");

    assert_eq!(swept.left.len(), 1);
    assert!(is_forgotten(&store, id(7)));
}

#[test]
fn a_renamed_note_the_pass_cannot_judge_still_spares_its_entry() {
    let moved = marked("public", id(7));
    let mut store = entries();
    keep(
        &Memory::new().file("/t/a.fake", moved.as_str()),
        &mut store,
        "/t/a.fake",
    );
    let files = Memory::new()
        .file("/t/a.fake", SECRET)
        .file("/t/b.fake", format!("?sensitivity={moved}"));

    let (swept, _) = pass(&by_field(), &files, &mut store, &["/t"]).expect("a pass");

    assert!(swept.left.is_empty(), "{:?}", swept.left);
    assert!(!is_forgotten(&store, id(7)));
}

struct Other;

impl Kind for Other {
    fn name(&self) -> &'static str {
        "other"
    }

    fn claims(&self, _: &dyn Files, target: &Path) -> Claims {
        let mut claims = Claims::default();
        if target.extension().is_some_and(|end| end == "other") {
            claims.entries.push(Claim::file(target.to_path_buf()));
        }
        claims
    }

    fn split(&self, bytes: &[u8]) -> Result<Vec<usize>, Refusal> {
        Ok(vec![bytes.len()])
    }

    fn propose(&self, _: &Claim, _: &[u8], _: &dyn Fn(&Path) -> Option<Id>) -> Proposal {
        Proposal::default()
    }
}

#[test]
fn the_sweep_reads_no_file_of_another_kind_nor_a_forgotten_unchanged_one() {
    let moved = marked("public", id(7));
    let mut store = entries();
    let before = Memory::new()
        .file("/t/a.fake", moved.as_str())
        .file("/t/x.fake", "unchanged|")
        .file("/m/y.other", "y|");
    keep(&before, &mut store, "/t/a.fake");
    keep(&before, &mut store, "/t/x.fake");
    if let Some(head) = store.heads.get_mut("file:/t/x.fake") {
        head.mark = Mark::of(b"unchanged|");
    }
    let gone = by_path("/t/x.fake", &before);
    let (swept, _) = pass(&gone, &before, &mut store, &["/t"]).expect("a pass");
    assert_eq!(swept.left.len(), 1);
    pass(&exclude::NONE, &before, &mut store, &["/t"]).expect("a pass");
    let files = Counting::new(
        before
            .file("/t/a.fake", SECRET)
            .file("/t/new.fake", moved.as_str()),
    );
    let rules = by_field();
    let kinds: Vec<Box<dyn Kind>> = vec![Box::new(FakeKind::fielded()), Box::new(Other)];
    let other = Follow {
        path: PathBuf::from("/m/y.other"),
        kind: Some("other".into()),
    };
    let planned = follows::plan(&[follow("/t"), other], &kinds, &rules, &files);
    files.read_paths.borrow_mut().clear();

    let swept = sweep(&rules, &kinds, &planned, &files, &labelled, &mut store).expect("a sweep");

    assert!(swept.left.is_empty(), "{:?}", swept.left);
    let read = |path: &str| Counting::count(&files.read_paths, path);
    assert_eq!(read("/m/y.other"), 0);
    assert_eq!(read("/t/x.fake"), 0);
    assert_eq!(read("/t/new.fake"), 1);
}

#[test]
fn a_rule_over_what_a_follow_that_cannot_be_planned_resolves_to_stops_the_pass() {
    let files = Memory::new().folder("/notes").alias("/link", "/notes");
    let rules = by_path("/notes", &files);
    let kinds = kinds();
    let unknown = Follow {
        path: PathBuf::from("/link"),
        kind: Some("nope".into()),
    };
    let planned = follows::plan(&[unknown], &kinds, &rules, &files);

    let error = sweep(&rules, &kinds, &planned, &files, &labelled, &mut entries())
        .expect_err("a contradiction");

    assert_eq!(
        error.to_string(),
        "exclude names the path /notes, which is or holds the followed /link: take one of the two out of the config"
    );
}

#[test]
fn nothing_is_sent_when_an_appended_text_gave_the_entry_another_id() {
    let mut store = entries();
    let held = keep(
        &Memory::new().file("/t/a.fake", OPEN),
        &mut store,
        "/t/a.fake",
    );
    let grown = format!("{OPEN}{}", marked("public", id(8)));
    pass(
        &exclude::NONE,
        &Memory::new().file("/t/a.fake", grown),
        &mut store,
        &["/t"],
    )
    .expect("a pass");
    let now = Memory::new().file("/t/a.fake", OPEN);
    let notes: Vec<Box<dyn Kind>> = vec![Box::new(FakeKind {
        promises: true,
        ..FakeKind::fielded()
    })];

    let found = exclude::unsendable(&by_path("/elsewhere", &now), &notes, &now, &store, held)
        .expect("asked");

    assert_eq!(found, Some(Unsent::LeftOut));
}

#[test]
fn an_entry_whose_kind_gives_its_own_id_is_sent_only_from_the_file_that_gives_it() {
    let keeping: Vec<Box<dyn Kind>> = vec![Box::new(FakeKind::keeping())];
    let own = marked("public", id(7));
    for (case, now, said) in [
        (
            "another's file",
            Memory::new().file("/t/a.fake", marked("public", id(8))),
            Some(Unsent::LeftOut),
        ),
        ("a gone file", Memory::new().folder("/t"), None),
    ] {
        let mut store = entries();
        let held = keep(
            &Memory::new().file("/t/a.fake", own.as_str()),
            &mut store,
            "/t/a.fake",
        );

        let found = exclude::unsendable(&by_path("/elsewhere", &now), &keeping, &now, &store, held)
            .expect("asked");

        assert_eq!(found, said, "{case}");
    }
}
