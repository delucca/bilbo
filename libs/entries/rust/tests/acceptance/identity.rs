//! A kind whose ids do not come from what a file says can hold a path to the id it was first
//! kept under.

use bilbo_entries::files::Memory;
use bilbo_entries::forget::{Request as Forget, forget};
use bilbo_entries::read::refs::Target;
use bilbo_entries::remember::{Item, Met, Outcome, Run};
use bilbo_store::id::Id;

use crate::fakes::{FakeEntries, FakeKind, Write, id};
use crate::{request, run};

fn body(identity: u8, rest: &str) -> String {
    format!("id={}|{rest}|", id(identity))
}

fn walk(kind: FakeKind, entries: &mut FakeEntries, files: &[(&str, &str)]) -> Vec<Item> {
    let files = files.iter().fold(Memory::new(), |memory, (path, text)| {
        memory.file(*path, *text)
    });
    let mut asked = request("/t");
    asked.run = Run::Pass;
    run(kind, &files, entries, &asked).expect("run").items
}

fn outcomes(items: &[Item]) -> Vec<Outcome> {
    items.iter().map(|item| item.outcome.clone()).collect()
}

fn store() -> FakeEntries {
    FakeEntries::new().reading().belonging()
}

fn forgetting(entries: &mut FakeEntries, held: Id) {
    let asked = Forget {
        targets: vec![Target::Entry(held)],
        listed: 5,
    };
    forget(&asked, &|_| Vec::new(), entries).expect("forgotten");
}

fn gate(held: u8) -> Outcome {
    Outcome::Refused(format!(
        "this path was kept as entry {}, and the file now holds another one: give the new one a file of its own",
        id(held)
    ))
}

#[test]
fn an_id_that_does_not_come_from_the_content_holds_a_forget_over_a_rewrite_and_a_rename() {
    let mut entries = store();
    let first = body(10, "old");
    walk(FakeKind::keeping(), &mut entries, &[("/t/a.fake", &first)]);
    forgetting(&mut entries, id(10));
    let writes = |entries: &FakeEntries| {
        entries
            .seen
            .iter()
            .filter(|seen| !seen.ends.is_empty())
            .count()
    };
    let held = writes(&entries);

    let rewritten = body(10, "rewritten");
    for path in ["/t/a.fake", "/t/b.fake", "/t/b.fake"] {
        let items = walk(FakeKind::keeping(), &mut entries, &[(path, &rewritten)]);
        assert_eq!(outcomes(&items), [Outcome::Unchanged(id(10))], "{path}");
    }
    assert_eq!(writes(&entries), held);

    let files = Memory::new().file("/t/b.fake", rewritten.as_str());
    let named = run(
        FakeKind::keeping(),
        &files,
        &mut entries,
        &request("/t/b.fake"),
    )
    .expect("run");
    assert!(
        matches!(named.items[0].forgotten, Some(Met::Again { id: back, .. }) if back == id(10))
    );
    assert_eq!(writes(&entries), held + 1);
}

#[test]
fn a_path_refuses_another_id_whether_or_not_an_entry_holds_it_and_keeps_its_records() {
    let first = body(10, "one");
    let second = body(11, "another");
    for held in [false, true] {
        let mut entries = store();
        let mut files = vec![("/t/a.fake", first.as_str())];
        if held {
            files.push(("/t/b.fake", second.as_str()));
        }
        walk(FakeKind::keeping(), &mut entries, &files);
        let before = entries.state();

        let items = walk(FakeKind::keeping(), &mut entries, &[("/t/a.fake", &second)]);
        assert_eq!(outcomes(&items), [gate(10)], "{held}");
        assert_eq!(items[0].carried, Some(id(11)));
        assert_eq!(items[0].moved, None);
        assert_eq!(entries.state(), before, "{held}");
    }
}

#[test]
fn a_path_lets_an_edit_of_the_same_id_through() {
    let mut entries = store();
    walk(
        FakeKind::keeping(),
        &mut entries,
        &[("/t/a.fake", &body(10, "one"))],
    );
    let items = walk(
        FakeKind::keeping(),
        &mut entries,
        &[("/t/a.fake", &body(10, "edited"))],
    );
    assert_eq!(outcomes(&items), [Outcome::NewGeneration(id(10))]);
}

#[test]
fn a_path_is_free_again_once_its_entry_is_forgotten() {
    let mut entries = store();
    walk(
        FakeKind::keeping(),
        &mut entries,
        &[("/t/a.fake", &body(10, "one"))],
    );
    forgetting(&mut entries, id(10));
    let items = walk(
        FakeKind::keeping(),
        &mut entries,
        &[("/t/a.fake", &body(11, "another"))],
    );
    assert_eq!(outcomes(&items), [Outcome::New(id(11))]);
}

#[test]
fn a_rename_whose_old_name_is_taken_in_the_same_pass_settles() {
    let old = body(10, "one");
    let new = body(11, "another");

    let mut entries = store();
    walk(FakeKind::keeping(), &mut entries, &[("/t/a.fake", &old)]);
    let files = [("/t/a.fake", new.as_str()), ("/t/z.fake", old.as_str())];
    let items = walk(FakeKind::keeping(), &mut entries, &files);
    assert_eq!(outcomes(&items), [gate(10), Outcome::Unchanged(id(10))]);
    assert!(items[1].moved.is_some());
    let items = walk(FakeKind::keeping(), &mut entries, &files);
    assert_eq!(
        outcomes(&items),
        [Outcome::New(id(11)), Outcome::Unchanged(id(10))]
    );

    let mut entries = store();
    walk(FakeKind::keeping(), &mut entries, &[("/t/b.fake", &old)]);
    let files = [("/t/a.fake", old.as_str()), ("/t/b.fake", new.as_str())];
    let items = walk(FakeKind::keeping(), &mut entries, &files);
    assert_eq!(
        outcomes(&items),
        [Outcome::Unchanged(id(10)), Outcome::New(id(11))]
    );
}

#[test]
fn a_kind_that_does_not_keep_identities_captures_into_the_paths_entry() {
    let mut entries = store();
    walk(
        FakeKind::new(),
        &mut entries,
        &[("/t/a.fake", &body(10, "one"))],
    );
    entries.writes.clear();
    let items = walk(
        FakeKind::new(),
        &mut entries,
        &[("/t/a.fake", &body(11, "another"))],
    );
    assert_eq!(outcomes(&items), [Outcome::NewGeneration(id(10))]);
    assert_eq!(
        entries.writes,
        [Write::Capture("file:/t/a.fake".to_owned())]
    );
}
