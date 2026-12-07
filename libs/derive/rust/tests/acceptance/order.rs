use std::time::Duration;

use bilbo_derive::plan::Asked;
use bilbo_derive::tries::Tries;
use bilbo_llm::model::What;
use bilbo_store::id::Id;

use crate::fakes::{
    Script, Trace, World, answer, busy, cut, failed, no_note, refused, summarising,
};

const EXPECTED_WINDOWS: &[&str] = &[
    "prepare:writer",
    "call:writer",
    "log:d1 failed 00000000000000000000000008",
    "call:writer",
    "tries:charge 00000000000000000000000007 1-1",
    "tries:charge 00000000000000000000000008 1-1",
    "log:d1 refused 00000000000000000000000007",
    "call:writer",
    "log:d1 failed 00000000000000000000000006",
    "call:writer",
    "log:d1 failed 00000000000000000000000005",
    "tries:charge 00000000000000000000000005 1-1",
    "tries:charge 00000000000000000000000006 1-1",
    "call:writer",
    "log:d1 failed 00000000000000000000000004",
    "call:writer",
    "spool:keep s1 00000000000000000000000003",
    "tries:forget 00000000000000000000000003 1-1",
    "tries:charge 00000000000000000000000004 1-1",
    "log:d1 run 00000000000000000000000003",
    "call:writer",
    "log:d1 failed 00000000000000000000000002",
    "spool:keep s1 00000000000000000000000001",
    "tries:forget 00000000000000000000000001 1-1",
    "log:d1 passed 00000000000000000000000001",
    "tries:charge 00000000000000000000000002 1-1",
    "tries:mark -",
];

const EXPECTED_SUMMARY: &[&str] = &[
    "prepare:writer",
    "call:writer",
    "log:d1 busy 00000000000000000000000001",
    "sleep:2",
    "call:writer",
    "spool:keep s1 00000000000000000000000001",
    "tries:forget 00000000000000000000000001 1-1",
    "log:d1 run 00000000000000000000000001",
    "bound:writer",
    "call:writer",
    "summaries:keep m1 00000000000000000000000001",
    "log:u1 written 00000000000000000000000001",
    "tries:mark -",
];

const EXPECTED_STOPPED: &[&str] = &[
    "prepare:writer",
    "call:writer",
    "log:d1 failed 00000000000000000000000008",
    "call:writer",
    "tries:charge 00000000000000000000000007 1-1",
    "tries:charge 00000000000000000000000008 1-1",
    "log:d1 refused 00000000000000000000000007",
    "call:writer",
    "log:d1 failed 00000000000000000000000006",
    "call:writer",
    "log:d1 failed 00000000000000000000000005",
    "tries:charge 00000000000000000000000005 1-1",
    "tries:charge 00000000000000000000000006 1-1",
    "call:writer",
    "log:d1 failed 00000000000000000000000004",
    "call:writer",
    "spool:keep s1 00000000000000000000000003",
];

fn windows() -> (World, Vec<Id>, Script) {
    let mut world = World::new();
    world.section.failures.value = 10;
    let made: Vec<Id> = (0..8).map(|_| world.entry("plain", &["alpha"])).collect();
    let first = world.extent_of(made[0], 1, 1);
    for _ in 0..3 {
        world.held.charge(&first).expect("charge");
    }
    let script = Script::new()
        .then(failed(What::Unreadable))
        .then(refused(Some("cyber")))
        .then(cut())
        .then(no_note())
        .then(failed(What::Unreadable))
        .then(answer("r1\nThe user asked about a topic."))
        .then(cut());
    (world, made, script)
}

fn words(trace: &Trace) -> Vec<String> {
    trace.borrow().clone()
}

#[test]
fn the_writes_of_each_kind_of_window_answer_come_in_the_bases_order() {
    let (mut world, _, mut script) = windows();
    let trace = world.traced(&mut script);
    let plan = world.plan(Asked::Every);
    world.calls(&mut script, &plan);
    assert_eq!(words(&trace), EXPECTED_WINDOWS, "{:#?}", words(&trace));
}

#[test]
fn the_writes_of_a_busy_call_and_a_summary_come_in_the_bases_order() {
    let mut world = summarising();
    world.summary.as_mut().expect("on").least.value = 0;
    world.entry("plain", &["aaaa"]);
    let mut script = Script::new()
        .then(busy(Some(Duration::from_secs(2))))
        .then(answer("r1\nThe user asked about a topic."))
        .then(answer("The garden log."));
    let trace = world.traced(&mut script);
    let plan = world.plan(Asked::Every);
    world.calls(&mut script, &plan);
    assert_eq!(words(&trace), EXPECTED_SUMMARY, "{:#?}", words(&trace));
}

#[test]
fn a_write_that_fails_ends_the_run_with_nothing_written_after_it() {
    let (mut world, _, mut script) = windows();
    world.spooled.fail_keep = Some(0);
    let trace = world.traced(&mut script);
    let plan = world.plan(Asked::Every);
    assert!(world.try_calls(&mut script, None, &plan).is_err());
    assert_eq!(words(&trace), EXPECTED_STOPPED, "{:#?}", words(&trace));
}
