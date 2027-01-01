use bilbo_entries::exclude;
use std::path::Path;

use bilbo_entries::conversation::Conversation;
use bilbo_entries::files::Memory;
use bilbo_entries::kind::Kind;
use bilbo_entries::remember::{self, Met, Outcome, Output, Run};

use crate::fakes::{FakeEntries, forgetting};
use crate::request;

const PATH: &str = "/c/horta.bilbo-conversation.jsonl";
const RENAMED: &str = "/c/predio.bilbo-conversation.jsonl";

fn header(id: &str, name: &str, part: &str) -> String {
    format!(
        "{{\"bilbo_conversation\":1,\"source\":\"whatsapp\",\"id\":\"{id}\",\"name\":\"{name}\"{part}}}\n"
    )
}

fn message(id: &str, text: &str) -> String {
    format!(
        "{{\"id\":\"{id}\",\"at\":\"2026-12-03T14:05:12-03:00\",\"from\":\"Ana\",\"text\":\"{text}\"}}\n"
    )
}

fn chat(name: &str, texts: &[&str]) -> String {
    let messages: String = texts
        .iter()
        .enumerate()
        .map(|(at, text)| message(&format!("m{at}"), text))
        .collect();
    header("g-1", name, "") + &messages
}

fn pass(entries: &mut FakeEntries, files: &[(&str, &str)], target: &str, run: Run) -> Output {
    let files = files.iter().fold(Memory::new(), |memory, (path, text)| {
        memory.file(*path, *text)
    });
    let kinds: Vec<Box<dyn Kind>> = vec![Box::new(Conversation::default())];
    let mut asked = request(target);
    asked.run = run;
    let plan = remember::plan(&asked, &kinds, &exclude::NONE, &files).expect("plan");
    remember::keep(&plan, &files, entries).expect("keep")
}

fn walk(entries: &mut FakeEntries, files: &[(&str, &str)]) -> Vec<Outcome> {
    pass(entries, files, "/c", Run::Pass)
        .items
        .into_iter()
        .map(|item| item.outcome)
        .collect()
}

fn records_captured(entries: &FakeEntries) -> usize {
    entries
        .seen
        .iter()
        .filter(|seen| !seen.ends.is_empty())
        .count()
}

fn refused(reason: &str) -> Vec<Outcome> {
    vec![Outcome::Refused(reason.to_owned())]
}

#[test]
fn a_forgotten_conversation_stays_forgotten_whatever_its_file_becomes_until_it_is_named() {
    let mut entries = FakeEntries::new().reading().belonging();
    let none = refused("line 1: no complete header line");
    assert_eq!(walk(&mut entries, &[(PATH, "")]), none);
    let whole = chat("Horta", &["a mangueira"]);
    assert_eq!(walk(&mut entries, &[(PATH, &whole[..20])]), none);
    assert!(entries.writes.is_empty());

    let kept = walk(&mut entries, &[(PATH, &whole)]);
    let [Outcome::New(id)] = kept[..] else {
        panic!("kept: {kept:?}");
    };
    forgetting(&mut entries, id);
    let held = records_captured(&entries);
    let gone = vec![Outcome::Unchanged(id)];

    let edited = chat("Horta", &["outra coisa"]);
    assert_eq!(walk(&mut entries, &[(PATH, &edited)]), gone, "edited");
    let grown = chat("Horta", &["outra coisa", "e mais"]);
    assert_eq!(walk(&mut entries, &[(PATH, &grown)]), gone, "grown");
    let renamed = chat("Predio", &["outra coisa", "e mais"]);
    assert_eq!(walk(&mut entries, &[(RENAMED, &renamed)]), gone, "renamed");
    assert_eq!(walk(&mut entries, &[(RENAMED, "")]), none, "emptied");
    assert_eq!(
        walk(&mut entries, &[(RENAMED, &whole)]),
        gone,
        "written again"
    );
    assert_eq!(walk(&mut entries, &[(PATH, &whole)]), gone, "renamed back");
    assert_eq!(records_captured(&entries), held);

    let named = pass(&mut entries, &[(PATH, &edited)], PATH, Run::ByHand);
    assert!(
        matches!(named.items[0].forgotten, Some(Met::Again { id: back, .. }) if back == id),
        "{named:?}"
    );
    assert_eq!(records_captured(&entries), held + 1);
    assert_eq!(
        entries.seen.last().expect("a capture").bytes,
        edited.as_bytes()
    );
}

#[test]
fn a_path_keeps_one_conversation_until_it_is_forgotten() {
    for (what, other) in [
        (
            "a name used again",
            header("g-2", "Outro", "") + &message("m0", "segredo"),
        ),
        (
            "part added later",
            header("g-1", "Horta", ",\"part\":\"2026-12\""),
        ),
    ] {
        let mut entries = FakeEntries::new().reading().belonging();
        let first = chat("Horta", &["a mangueira"]);
        let kept = walk(&mut entries, &[(PATH, &first)]);
        let [Outcome::New(id)] = kept[..] else {
            panic!("kept: {kept:?}");
        };
        let before = entries.state();
        let reason = format!(
            "this path was kept as entry {id}, and the file now holds another one: give the new one a file of its own"
        );
        for run in [Run::Pass, Run::ByHand] {
            let output = pass(&mut entries, &[(PATH, &other)], PATH, run);
            assert_eq!(
                output.items[0].outcome,
                Outcome::Refused(reason.clone()),
                "{what}"
            );
            assert!(output.items[0].carried.is_some_and(|carried| carried != id));
        }
        assert_eq!(entries.state(), before, "{what}");

        forgetting(&mut entries, id);
        let new = walk(&mut entries, &[(PATH, &other)]);
        assert!(
            matches!(new[..], [Outcome::New(second)] if second != id),
            "{what}: {new:?}"
        );
    }
}

#[test]
fn a_renamed_conversation_is_kept_though_the_file_at_its_old_name_has_a_bad_line() {
    let mut entries = FakeEntries::new().reading().belonging();
    let first = chat("Horta", &["a mangueira"]);
    let [Outcome::New(id)] = walk(&mut entries, &[(PATH, &first)])[..] else {
        panic!("kept");
    };
    let grown = chat("Horta", &["a mangueira", "e a bomba"]);
    let other = header("g-2", "Outro", "") + &message("m0", "oi").replace("-03:00", "");
    let found = walk(&mut entries, &[(RENAMED, &grown), (PATH, &other)]);
    assert!(
        found.contains(&Outcome::Refused("line 2: at has no zone".to_owned())),
        "{found:?}"
    );
    assert!(found.contains(&Outcome::Appended(id)), "{found:?}");

    let torn = first.replace("-03:00", "");
    let mut entries = FakeEntries::new().reading().belonging();
    walk(&mut entries, &[(PATH, &first)]);
    let found = walk(&mut entries, &[(RENAMED, &grown), (PATH, &torn)]);
    assert!(
        found
            .iter()
            .all(|outcome| matches!(outcome, Outcome::Refused(_))),
        "{found:?}"
    );
}

#[test]
fn a_target_that_is_gone_is_an_error_as_a_file_of_no_kind_is() {
    let kinds: Vec<Box<dyn Kind>> = vec![Box::new(Conversation::default())];
    let asked = request(Path::new(PATH).to_str().expect("utf-8"));
    assert!(remember::plan(&asked, &kinds, &exclude::NONE, &Memory::new()).is_err());
}
