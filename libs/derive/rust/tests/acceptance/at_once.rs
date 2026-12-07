use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use bilbo_derive::plan::Asked;
use bilbo_derive::run::{Asks, Ended, Event, Paying, Which, paid};
use bilbo_derive::spool;
use bilbo_llm::model::{Cause, Outcome, Prompt, What};
use bilbo_store::id::Id;

use crate::fakes::{
    Flight, Script, World, answer, busy, failed, no_note, refused, stopped, summarising, with_tags,
};

const WORDS: [&str; 8] = [
    "aaaa", "bbbb", "cccc", "dddd", "eeee", "ffff", "gggg", "hhhh",
];

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

fn world_of(entries: &[&[&'static str]]) -> (World, Vec<Id>) {
    let mut world = World::new();
    world.section.window.value = 3;
    let mut ids: Vec<Id> = entries
        .iter()
        .rev()
        .map(|records| world.entry("plain", records))
        .collect();
    ids.reverse();
    (world, ids)
}

fn singles(count: usize) -> (World, Vec<Id>) {
    let items: Vec<[&'static str; 1]> = WORDS[..count].iter().map(|word| [*word]).collect();
    let refs: Vec<&[&'static str]> = items.iter().map(|item| &item[..]).collect();
    world_of(&refs)
}

fn first_record(prompt: &Prompt) -> u64 {
    let (_, records) = prompt
        .material
        .split_once("<records>\n#r")
        .expect("records");
    let digits: String = records.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().expect("a number")
}

fn word(prompt: &Prompt) -> &'static str {
    let (_, records) = prompt
        .material
        .split_once("<records>\n#r")
        .expect("records");
    let rest = records.trim_start_matches(|c: char| c.is_ascii_digit());
    let rest = rest.trim_start();
    WORDS
        .into_iter()
        .find(|word| rest.starts_with(word))
        .expect("a known word")
}

fn starts(script: &Script) -> Vec<&'static str> {
    script.prompts.iter().map(word).collect()
}

fn noting(prompt: &Prompt, _called: usize) -> Outcome {
    let at = first_record(prompt);
    answer(&format!("r{at}\nThe user asked about a topic."))
}

fn oldest() -> VecDeque<usize> {
    VecDeque::new()
}

fn newest() -> VecDeque<usize> {
    VecDeque::from(vec![9; 32])
}

fn field(line: &str, at: usize) -> &str {
    line.split('\t').nth(at).expect("a field")
}

fn lines_of(world: &World, entry: Id) -> Vec<String> {
    world
        .lines
        .0
        .iter()
        .filter(|line| field(line, 4) == entry.to_string())
        .cloned()
        .collect()
}

fn blocks_of(world: &World, entry: Id) -> Vec<Vec<u8>> {
    world
        .spooled
        .blocks()
        .iter()
        .filter(|block| block.parent == entry)
        .map(spool::write)
        .collect()
}

fn verdicts(world: &World, entry: Id) -> Vec<String> {
    lines_of(world, entry)
        .iter()
        .map(|line| field(line, 2).to_owned())
        .collect()
}

fn in_words(found: &[&'static str], of: &[&'static str]) -> Vec<&'static str> {
    found
        .iter()
        .copied()
        .filter(|word| of.contains(word))
        .collect()
}

struct Case {
    report: bilbo_derive::run::Report,
    prompts: Vec<(String, String)>,
    starts: Vec<&'static str>,
    blocks: Vec<Vec<Vec<u8>>>,
    lines: Vec<Vec<String>>,
}

fn flown(room: usize, order: VecDeque<usize>, calls: Option<usize>) -> Case {
    let (mut world, ids) = world_of(&[
        &["aaaa", "bbbb"],
        &["cccc"],
        &["dddd", "eeee", "ffff"],
        &["gggg"],
    ]);
    if let Some(calls) = calls {
        world.section.calls.value = calls;
    }
    let mut script = Script::new().always(noting);
    let mut flight = Flight::new(room, &mut script);
    flight.order = order;
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    let script = &*flight.writer;
    let mut prompts: Vec<(String, String)> = script
        .prompts
        .iter()
        .map(|prompt| (prompt.instruction.clone(), prompt.material.clone()))
        .collect();
    prompts.sort();
    Case {
        report,
        prompts,
        starts: starts(script),
        blocks: ids.iter().map(|id| blocks_of(&world, *id)).collect(),
        lines: ids.iter().map(|id| lines_of(&world, *id)).collect(),
    }
}

#[test]
fn the_requests_of_a_run_are_the_same_whatever_the_room_is() {
    let base = flown(1, oldest(), None);
    assert_eq!(base.report.ended, Ended::Done);
    assert_eq!(
        (
            base.report.counts.entries,
            base.report.counts.calls,
            base.report.counts.notes
        ),
        (4, 7, 7)
    );
    assert_eq!(
        base.starts,
        ["aaaa", "bbbb", "cccc", "dddd", "eeee", "ffff", "gggg"]
    );
    for room in 1..=4 {
        for order in [oldest(), newest()] {
            let case = flown(room, order, None);
            assert_eq!(case.report, base.report, "{room}");
            assert_eq!(case.prompts, base.prompts, "{room}");
            let groups: [&[&'static str]; 4] = [
                &["aaaa", "bbbb"],
                &["cccc"],
                &["dddd", "eeee", "ffff"],
                &["gggg"],
            ];
            for group in groups {
                assert_eq!(
                    in_words(&case.starts, group),
                    in_words(&base.starts, group),
                    "{room}"
                );
            }
            assert_eq!(case.blocks, base.blocks, "{room}");
            assert_eq!(case.lines, base.lines, "{room}");
        }
    }
    let two = flown(2, oldest(), None);
    assert_eq!(
        two.starts,
        ["aaaa", "bbbb", "cccc", "dddd", "gggg", "eeee", "ffff"]
    );
}

#[test]
fn the_calls_pay_for_the_same_asks_whatever_the_room_is() {
    let order = ["aaaa", "bbbb", "cccc", "dddd", "eeee", "ffff", "gggg"];
    for calls in [1, 3, 5, 6] {
        let one = flown(1, oldest(), Some(calls));
        assert_eq!(one.starts, order[..calls], "{calls}");
        assert_eq!(one.report.counts.calls, calls as u64);
        assert_eq!(one.report.ended, Ended::Calls);
        let two = flown(2, oldest(), Some(calls));
        assert_eq!(two.starts, order[..calls], "{calls}");
        assert_eq!(two.report.ended, Ended::Calls);
        assert_eq!(two.report.counts.calls, calls as u64);
        let four = flown(4, oldest(), Some(calls));
        let mut sorted = four.starts.clone();
        sorted.sort_unstable();
        let mut wanted = one.starts.clone();
        wanted.sort_unstable();
        assert_eq!(sorted, wanted, "{calls}");
        let groups: [&[&'static str]; 4] = [
            &["aaaa", "bbbb"],
            &["cccc"],
            &["dddd", "eeee", "ffff"],
            &["gggg"],
        ];
        for group in groups {
            assert_eq!(
                in_words(&four.starts, group),
                in_words(&one.starts, group),
                "{calls}"
            );
        }
        assert_eq!(four.report.counts.calls, calls as u64);
        assert_eq!(four.report.ended, Ended::Calls);
    }
}

#[test]
fn a_run_starts_one_call_wide_and_adds_one_for_each_answer() {
    for (room, most) in [(3, vec![1, 1, 2, 2, 3, 3]), (1, vec![1; 6])] {
        let (mut world, _) = singles(6);
        let mut script = Script::new().always(noting);
        let mut flight = Flight::new(room, &mut script);
        let plan = world.plan(Asked::Every);
        let report = world.fly(&mut flight, &plan);
        assert_eq!(report.ended, Ended::Done);
        assert_eq!(flight.most, most);
        assert_eq!(starts(&*flight.writer), WORDS[..6]);
    }
}

#[test]
fn a_busy_answer_holds_every_start_and_narrows_the_run_to_one() {
    let (mut world, ids) = singles(8);
    let mut seen = false;
    let mut script = Script::new().always(move |prompt, called| {
        if word(prompt) == "dddd" && !seen {
            seen = true;
            busy(Some(seconds(30)))
        } else {
            noting(prompt, called)
        }
    });
    let mut flight = Flight::new(3, &mut script);
    flight.elapse = VecDeque::from(vec![true]);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(
        starts(&*flight.writer),
        [
            "aaaa", "bbbb", "cccc", "dddd", "eeee", "ffff", "dddd", "gggg", "hhhh"
        ]
    );
    assert_eq!(flight.most, [1, 1, 2, 2, 3, 3, 1, 1, 2]);
    assert_eq!(flight.waited, [seconds(30)]);
    assert!(world.watch.slept.borrow().is_empty());
    assert_eq!(report.counts.calls, 9);
    assert_eq!(report.ended, Ended::Done);
    assert_eq!(verdicts(&world, ids[3]), ["busy", "run"]);
    let attempts: Vec<String> = lines_of(&world, ids[3])
        .iter()
        .map(|line| field(line, 9).to_owned())
        .collect();
    assert_eq!(attempts, ["1", "2"]);
}

#[test]
fn with_nothing_else_out_a_busy_call_sleeps_as_it_always_did() {
    let (mut world, _) = singles(1);
    let mut script = Script::new().then(busy(Some(seconds(30)))).always(noting);
    let mut flight = Flight::new(3, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(*world.watch.slept.borrow(), [seconds(30)]);
    assert!(flight.waited.is_empty());
    assert_eq!(starts(&*flight.writer), ["aaaa", "aaaa"]);
    assert_eq!(report.ended, Ended::Done);
}

#[test]
fn a_call_out_of_retries_ends_the_run_and_an_answer_that_is_out_still_lands() {
    let (mut world, ids) = singles(3);
    world.section.retries.value = 0;
    let mut script = Script::new().always(|prompt, called| {
        if word(prompt) == "bbbb" {
            busy(None)
        } else {
            noting(prompt, called)
        }
    });
    let mut flight = Flight::new(2, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb", "cccc"]);
    assert_eq!(
        report.ended,
        Ended::Busy(Cause::new(What::RateLimit), 1, Which::Writer)
    );
    let parents: Vec<Id> = world
        .spooled
        .blocks()
        .iter()
        .map(|block| block.parent)
        .collect();
    assert_eq!(parents, [ids[0], ids[2]]);
    assert_eq!(
        (
            report.counts.entries,
            report.counts.calls,
            report.counts.notes,
            report.counts.failed
        ),
        (3, 3, 2, 0)
    );
    assert_eq!(world.held.of(&world.extent_of(ids[1], 1, 1)), 0);
    assert_eq!(flight.out_left(), 0);
    assert!(report.events.is_empty());
}

#[test]
fn once_the_end_is_known_a_busy_answer_is_not_asked_again() {
    let (mut world, ids) = singles(4);
    let mut script = Script::new().always(|prompt, called| match word(prompt) {
        "bbbb" => stopped(),
        "cccc" => busy(Some(seconds(1))),
        _ => noting(prompt, called),
    });
    let mut flight = Flight::new(2, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb", "cccc"]);
    assert_eq!(
        report.ended,
        Ended::Stopped(Cause::new(What::Unauthorized), Which::Writer)
    );
    assert!(world.watch.slept.borrow().is_empty());
    assert!(flight.waited.is_empty());
    let parents: Vec<Id> = world
        .spooled
        .blocks()
        .iter()
        .map(|block| block.parent)
        .collect();
    assert_eq!(parents, [ids[0]]);
    let all: Vec<String> = world
        .lines
        .0
        .iter()
        .map(|line| field(line, 2).to_owned())
        .collect();
    assert_eq!(all, ["run", "stopped", "busy"]);
}

#[test]
fn failures_in_a_row_end_the_run_only_when_nothing_out_can_break_them() {
    let (mut world, ids) = singles(5);
    world.section.failures.value = 2;
    let mut script = Script::new().always(|prompt, called| match word(prompt) {
        "bbbb" | "cccc" => failed(What::Unreadable),
        _ => noting(prompt, called),
    });
    let mut flight = Flight::new(3, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(
        starts(&*flight.writer),
        ["aaaa", "bbbb", "cccc", "dddd", "eeee"]
    );
    assert_eq!(report.ended, Ended::Done);
    assert_eq!(report.counts.failed, 2);
    for id in [ids[1], ids[2]] {
        assert_eq!(world.held.of(&world.extent_of(id, 1, 1)), 1);
    }
    assert_eq!(
        report.events,
        [
            Event::Failed {
                extent: world.extent_of(ids[1], 1, 1),
                cause: Cause::new(What::Unreadable)
            },
            Event::Failed {
                extent: world.extent_of(ids[2], 1, 1),
                cause: Cause::new(What::Unreadable)
            },
        ]
    );
    let (mut world, ids) = singles(5);
    world.section.failures.value = 2;
    let mut script = Script::new().always(|prompt, called| match word(prompt) {
        "bbbb" | "cccc" | "dddd" => failed(What::Unreadable),
        _ => noting(prompt, called),
    });
    let mut flight = Flight::new(3, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb", "cccc", "dddd"]);
    assert_eq!(report.ended, Ended::Failures(Which::Writer));
    for id in [ids[1], ids[2], ids[3]] {
        assert_eq!(world.held.of(&world.extent_of(id, 1, 1)), 0);
    }
}

#[test]
fn a_stopped_provider_starts_nothing_more_and_keeps_what_lands() {
    use bilbo_derive::tries::Tries;

    let (mut world, ids) = world_of(&[
        &["aaaa"],
        &["bbbb"],
        &["cccc", "dddd"],
        &["eeee"],
        &["ffff"],
    ]);
    let second = world.extent_of(ids[2], 2, 2);
    for _ in 0..3 {
        world.held.charge(&second).expect("charge");
    }
    let mut script = Script::new().always(|prompt, called| {
        if word(prompt) == "bbbb" {
            stopped()
        } else {
            noting(prompt, called)
        }
    });
    let mut flight = Flight::new(3, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb", "cccc"]);
    assert_eq!(
        report.ended,
        Ended::Stopped(Cause::new(What::Unauthorized), Which::Writer)
    );
    let parents: Vec<Id> = world
        .spooled
        .blocks()
        .iter()
        .map(|block| block.parent)
        .collect();
    assert_eq!(parents, [ids[0], ids[2]]);
    assert_eq!(
        (
            report.counts.entries,
            report.counts.calls,
            report.counts.notes,
            report.counts.failed
        ),
        (3, 3, 2, 0)
    );
    assert!(report.events.is_empty());
    let all: Vec<String> = world
        .lines
        .0
        .iter()
        .map(|line| field(line, 2).to_owned())
        .collect();
    assert_eq!(all, ["run", "stopped", "run"]);
    assert_eq!(world.held.of(&second), 3);
    assert_eq!(report.counts.passed, 0);
    assert_eq!(world.spooled.blocks().len(), 2);
}

#[test]
fn a_course_that_is_ready_starts_before_a_new_entry_is_admitted() {
    for room in [1, 2] {
        let (mut world, _) = world_of(&[&["aaaa", "bbbb"], &["cccc"]]);
        world.section.calls.value = 3;
        let mut script = Script::new().then(busy(None)).always(noting);
        let mut flight = Flight::new(room, &mut script);
        let plan = world.plan(Asked::Every);
        let report = world.fly(&mut flight, &plan);
        assert_eq!(starts(&*flight.writer), ["aaaa", "aaaa", "bbbb"], "{room}");
        assert_eq!(report.ended, Ended::Calls, "{room}");
        assert_eq!(report.counts.calls, 3);
        assert_eq!(*world.watch.slept.borrow(), [seconds(30)]);
    }
}

#[test]
fn the_sentence_reported_is_the_one_of_the_landing_that_ended_the_run() {
    let (mut world, _) = singles(3);
    let mut script = Script::new().always(|prompt, called| {
        if word(prompt) == "bbbb" {
            stopped()
        } else {
            noting(prompt, called)
        }
    });
    let mut flight = Flight::new(2, &mut script);
    flight.whys = vec![(2, "second"), (3, "third")];
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(report.why, [Some("second".to_owned()), None]);
    let (mut world, _) = singles(2);
    let mut script = Script::new().always(noting);
    let mut flight = Flight::new(2, &mut script);
    flight.whys = vec![(1, "first"), (2, "last")];
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(report.why, [Some("last".to_owned()), None]);
}

fn eleven() -> (World, Script) {
    let (mut world, _) = world_of(&[&["aaaa", "bbbb"], &["cccc"], &["dddd"]]);
    world.section.failures.value = 5;
    let script = Script::new()
        .then(busy(Some(seconds(2))))
        .then(answer("r1\nThe user asked about a topic."))
        .then(no_note())
        .then(refused(None))
        .then(answer("r1\nThe user asked about a topic."));
    (world, script)
}

#[test]
fn at_room_one_a_flight_gives_what_one_gives() {
    let (mut one, mut one_script) = eleven();
    let plan = one.plan(Asked::Every);
    let first = one.calls(&mut one_script, &plan);
    let (mut flown, mut flown_script) = eleven();
    let mut flight = Flight::new(1, &mut flown_script);
    let plan = flown.plan(Asked::Every);
    let second = flown.fly(&mut flight, &plan);
    assert_eq!(first, second);
    assert_eq!(one.lines.0, flown.lines.0);
    let blocks = |world: &World| -> Vec<Vec<u8>> {
        world.spooled.blocks().iter().map(spool::write).collect()
    };
    assert_eq!(blocks(&one), blocks(&flown));
    assert_eq!(*one.watch.slept.borrow(), *flown.watch.slept.borrow());
    assert_eq!(one_script.prompts, flown_script.prompts);
    assert_eq!(
        format!("{:?}", one.held.charges),
        format!("{:?}", flown.held.charges)
    );
}

fn base_world() -> (World, Vec<Id>) {
    world_of(&[
        &["aaaa", "bbbb"],
        &["cccc"],
        &["dddd", "eeee", "ffff"],
        &["gggg"],
    ])
}

#[test]
fn paid_is_what_a_run_of_room_one_asks() {
    let paying = Paying {
        tries: 3,
        summaries: false,
        bound: true,
    };
    let row = |windows: usize| Asks {
        windows,
        tags: false,
        summary: false,
    };
    for (calls, wanted) in [
        (100, vec![row(2), row(1), row(3), row(1)]),
        (6, vec![row(2), row(1), row(3), row(0)]),
        (5, vec![row(2), row(1), row(2)]),
        (3, vec![row(2), row(1), row(0)]),
        (1, vec![row(1)]),
    ] {
        let (mut world, _) = base_world();
        world.section.calls.value = calls;
        let plan = world.plan(Asked::Every);
        assert_eq!(paid(&plan.due, calls, &paying), wanted, "{calls}");
    }
    let (mut world, ids) = base_world();
    world.section.calls.value = 5;
    let mut script = Script::new().always(noting);
    let plan = world.plan(Asked::Every);
    world.calls(&mut script, &plan);
    let words = starts(&script);
    let groups: [&[&'static str]; 3] = [&["aaaa", "bbbb"], &["cccc"], &["dddd", "eeee", "ffff"]];
    let counted: Vec<usize> = groups
        .iter()
        .map(|group| in_words(&words, group).len())
        .collect();
    assert_eq!(counted, [2, 1, 2]);
    assert_eq!(ids.len(), 4);
}

#[test]
fn a_tags_call_and_a_summary_call_are_paid_after_the_windows() {
    let mut world = summarising();
    with_tags(&mut world);
    world.entry("plain", &["aaaa"]);
    let plan = world.plan(Asked::Every);
    let paying = Paying {
        tries: 3,
        summaries: true,
        bound: true,
    };
    let due = &plan.due[0];
    let all = Asks::of(due, &paying);
    assert_eq!(
        all,
        Asks {
            windows: 1,
            tags: true,
            summary: true
        }
    );
    assert_eq!(all.count(), 3);
    for other in [
        Paying {
            bound: false,
            ..paying
        },
        Paying {
            summaries: false,
            ..paying
        },
    ] {
        assert!(!Asks::of(due, &other).summary);
    }
    assert_eq!(
        paid(&plan.due, 2, &paying),
        [Asks {
            windows: 1,
            tags: true,
            summary: false
        }]
    );
    assert_eq!(
        paid(&plan.due, 3, &paying),
        [Asks {
            windows: 1,
            tags: true,
            summary: true
        }]
    );
}

#[test]
fn a_promise_given_back_goes_to_the_entry_ahead_before_a_new_one() {
    for (room, wanted) in [
        (2, ["aaaa", "bbbb", "eeee", "gggg", "ffff"]),
        (1, ["aaaa", "bbbb", "eeee", "ffff", "gggg"]),
    ] {
        let (mut world, _) = world_of(&[
            &["aaaa"],
            &["bbbb", "cccc", "dddd"],
            &["eeee", "ffff"],
            &["gggg"],
        ]);
        world.section.calls.value = 5;
        let mut script = Script::new().always(|prompt, called| {
            if word(prompt) == "bbbb" {
                refused(None)
            } else {
                noting(prompt, called)
            }
        });
        let mut flight = Flight::new(room, &mut script);
        let plan = world.plan(Asked::Every);
        let report = world.fly(&mut flight, &plan);
        assert_eq!(starts(&*flight.writer), wanted, "{room}");
        assert_eq!(report.ended, Ended::Done, "{room}");
        assert_eq!(report.counts.calls, 5, "{room}");
        assert_eq!(report.counts.refused, 1, "{room}");
    }
}

#[test]
fn a_busy_landing_is_judged_for_the_streak_as_any_other() {
    let (mut world, ids) = singles(3);
    world.section.failures.value = 1;
    let mut script = Script::new().always(|prompt, called| match word(prompt) {
        "bbbb" => failed(What::Unreadable),
        "cccc" => busy(Some(seconds(30))),
        _ => noting(prompt, called),
    });
    let mut flight = Flight::new(2, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb", "cccc"]);
    assert_eq!(report.ended, Ended::Failures(Which::Writer));
    assert_eq!(world.held.of(&world.extent_of(ids[1], 1, 1)), 0);
    assert!(world.watch.slept.borrow().is_empty());
    assert!(flight.waited.is_empty());
}

#[test]
fn a_busy_call_that_cannot_pay_its_retry_still_holds_the_others() {
    let (mut world, ids) = world_of(&[&["aaaa"], &["bbbb"], &["cccc", "dddd"]]);
    world.section.calls.value = 4;
    let mut script = Script::new().always(|prompt, called| {
        if word(prompt) == "bbbb" {
            busy(None)
        } else {
            noting(prompt, called)
        }
    });
    let mut flight = Flight::new(2, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb", "cccc", "dddd"]);
    assert_eq!(report.ended, Ended::Calls);
    assert_eq!(flight.waited, [seconds(30)]);
    assert_eq!(*world.watch.slept.borrow(), [seconds(30)]);
    assert_eq!(verdicts(&world, ids[1]), ["busy"]);
}

#[test]
fn no_entry_is_taken_up_while_an_entry_ahead_is_short_of_calls() {
    for room in [1, 2] {
        let (mut world, ids) = world_of(&[&["aaaa"], &["bbbb", "cccc"], &["dddd"]]);
        for _ in 0..3 {
            use bilbo_derive::tries::Tries;
            let extent = world.extent_of(ids[2], 1, 1);
            world.held.charge(&extent).expect("charge");
        }
        world.section.calls.value = 2;
        let mut script = Script::new().always(noting);
        let mut flight = Flight::new(room, &mut script);
        flight.order = oldest();
        let plan = world.plan(Asked::Every);
        let report = world.fly(&mut flight, &plan);
        assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb"], "{room}");
        assert_eq!(report.ended, Ended::Calls, "{room}");
        assert_eq!(report.counts.passed, 0, "{room}");
        assert!(report.events.is_empty(), "{room}");
        let parents: Vec<Id> = world
            .spooled
            .blocks()
            .iter()
            .map(|block| block.parent)
            .collect();
        assert_eq!(parents, [ids[0], ids[1]], "{room}");
    }
}

#[test]
fn a_wait_the_provider_asks_past_the_limit_ends_the_run_though_the_call_could_not_pay() {
    let (mut world, ids) = world_of(&[&["aaaa"], &["bbbb"], &["cccc", "dddd"]]);
    world.section.calls.value = 4;
    let mut script = Script::new().always(|prompt, called| {
        if word(prompt) == "bbbb" {
            busy(Some(seconds(600)))
        } else {
            noting(prompt, called)
        }
    });
    let mut flight = Flight::new(2, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb", "cccc"]);
    assert_eq!(
        report.ended,
        Ended::Wait(seconds(600), Cause::new(What::RateLimit), Which::Writer)
    );
    assert!(world.watch.slept.borrow().is_empty());
    assert!(flight.waited.is_empty());
    let parents: Vec<Id> = world
        .spooled
        .blocks()
        .iter()
        .map(|block| block.parent)
        .collect();
    assert_eq!(parents, [ids[0], ids[2]]);
    assert_eq!(report.counts.calls, 3);
}

#[test]
fn the_engine_never_has_more_out_than_derive_at_once() {
    for (at_once, room) in [(Some(2), 4), (None, 2)] {
        let (mut world, _) = singles(6);
        if let Some(at_once) = at_once {
            world.section.at_once.value = at_once;
        }
        let mut script = Script::new().always(noting);
        let mut flight = Flight::new(room, &mut script);
        let plan = world.plan(Asked::Every);
        world.fly(&mut flight, &plan);
        assert_eq!(flight.most, [1, 1, 2, 2, 2, 2], "{at_once:?} {room}");
    }
}

#[test]
fn a_busy_call_that_gave_up_still_makes_the_run_one_call_wide() {
    let (mut world, ids) = singles(8);
    world.section.retries.value = 0;
    let mut script = Script::new().always(|prompt, called| {
        if word(prompt) == "dddd" {
            Outcome::Busy {
                wait: None,
                cause: Cause::new(What::Timeout),
            }
        } else {
            noting(prompt, called)
        }
    });
    let mut flight = Flight::new(3, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(starts(&*flight.writer), WORDS);
    assert_eq!(flight.most, [1, 1, 2, 2, 3, 3, 1, 1]);
    assert_eq!(report.ended, Ended::Done);
    assert_eq!(report.counts.failed, 1);
    assert_eq!(world.held.of(&world.extent_of(ids[3], 1, 1)), 1);
    assert!(world.watch.slept.borrow().is_empty());
    assert!(flight.waited.is_empty());
}

#[test]
fn an_unbound_writer_is_said_once_though_two_summaries_wait_to_start() {
    let mut world = summarising();
    world.summary.as_mut().expect("on").least.value = 0;
    world.section.window.value = 3;
    let mut ids: Vec<Id> = ["cccc", "bbbb", "aaaa"]
        .iter()
        .map(|record| world.entry("plain", &[*record]))
        .collect();
    ids.reverse();
    let mut seen = false;
    let mut script = Script::new().always(move |prompt, called| {
        if prompt.instruction == bilbo_derive::summary::instruction::text() {
            return answer("The garden log.");
        }
        match word(prompt) {
            "aaaa" => no_note(),
            "bbbb" if !seen => {
                seen = true;
                busy(Some(seconds(30)))
            }
            _ => noting(prompt, called),
        }
    });
    script.refuse_bound = Some("not bound".to_owned());
    let trace = world.traced(&mut script);
    let mut flight = Flight::new(2, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(
        report.events,
        [
            Event::NoNote {
                extent: world.extent_of(ids[0], 1, 1)
            },
            Event::SummariesNotAsked {
                why: "not bound".to_owned()
            }
        ]
    );
    let bound = trace
        .borrow()
        .iter()
        .filter(|word| word.as_str() == "bound:writer")
        .count();
    assert_eq!(bound, 1);
    assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb", "cccc", "bbbb"]);
    assert_eq!(flight.writer.prompts.len(), 4);
    let parents: Vec<Id> = world
        .spooled
        .blocks()
        .iter()
        .map(|block| block.parent)
        .collect();
    assert_eq!(parents, [ids[2], ids[1]]);
    assert_eq!(report.ended, Ended::Done);
    assert_eq!(*world.watch.slept.borrow(), [seconds(30)]);
    assert_eq!(flight.waited, [seconds(30)]);
}

#[test]
fn of_two_ready_courses_the_earlier_starts_and_no_entry_is_admitted_behind_one_that_waits() {
    use bilbo_derive::tries::Tries;

    let (mut world, ids) = world_of(&[&["aaaa"], &["bbbb"], &["cccc"], &["dddd"]]);
    let last = world.extent_of(ids[3], 1, 1);
    for _ in 0..3 {
        world.held.charge(&last).expect("charge");
    }
    world.section.calls.value = 4;
    let (mut b, mut c) = (false, false);
    let mut script = Script::new().always(move |prompt, called| match word(prompt) {
        "bbbb" if !b => {
            b = true;
            busy(None)
        }
        "cccc" if !c => {
            c = true;
            busy(None)
        }
        _ => noting(prompt, called),
    });
    let mut flight = Flight::new(2, &mut script);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb", "cccc", "bbbb"]);
    assert_eq!(report.ended, Ended::Calls);
    assert_eq!(report.counts.calls, 4);
    assert_eq!(report.counts.passed, 0);
    assert!(report.events.is_empty());
    let parents: Vec<Id> = world
        .spooled
        .blocks()
        .iter()
        .map(|block| block.parent)
        .collect();
    assert_eq!(parents, [ids[0], ids[1]]);
    assert_eq!(flight.waited, [seconds(30)]);
    assert_eq!(*world.watch.slept.borrow(), [seconds(30)]);
}

#[test]
fn a_streak_waits_for_calls_of_its_own_model_alone_and_the_first_end_stands() {
    let mut world = World::new();
    with_tags(&mut world);
    world.section.window.value = 3;
    world.section.failures.value = 1;
    let mut ids: Vec<Id> = ["bbbb", "aaaa"]
        .iter()
        .map(|record| world.entry("plain", &[*record]))
        .collect();
    ids.reverse();
    let mut script = Script::new().always(|prompt, called| {
        if word(prompt) == "bbbb" {
            failed(What::Unreadable)
        } else {
            noting(prompt, called)
        }
    });
    let mut tagger = Script::new().then(stopped());
    let mut flight = Flight::new(2, &mut script);
    flight.tagger = Some(&mut tagger);
    flight.order = VecDeque::from(vec![0, 1, 0]);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(report.ended, Ended::Failures(Which::Writer));
    assert_eq!(flight.out_left(), 0);
    let tagger_prompts = flight.tagger.as_ref().map(|tagger| tagger.prompts.len());
    assert_eq!(tagger_prompts, Some(1));
    assert_eq!(
        report.events,
        [Event::Failed {
            extent: world.extent_of(ids[1], 1, 1),
            cause: Cause::new(What::Unreadable)
        }]
    );
    assert_eq!(world.held.of(&world.extent_of(ids[1], 1, 1)), 0);
    let parents: Vec<Id> = world
        .spooled
        .blocks()
        .iter()
        .map(|block| block.parent)
        .collect();
    assert_eq!(parents, [ids[0]]);
    let last = world.lines.0.last().expect("a line");
    assert_eq!((field(last, 0), field(last, 2)), ("t1", "stopped"));
}

#[test]
fn a_second_busy_answer_does_not_cut_a_longer_wait_short() {
    let (mut world, _) = singles(6);
    let (mut d, mut e) = (false, false);
    let mut script = Script::new().always(move |prompt, called| match word(prompt) {
        "dddd" if !d => {
            d = true;
            busy(Some(seconds(60)))
        }
        "eeee" if !e => {
            e = true;
            busy(Some(seconds(10)))
        }
        _ => noting(prompt, called),
    });
    let mut flight = Flight::new(3, &mut script);
    flight.clock = Some(Rc::clone(&world.watch));
    flight.pace = vec![(5, seconds(20))];
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(flight.waited, [seconds(60), seconds(40)]);
    assert_eq!(*world.watch.slept.borrow(), [seconds(40)]);
    assert_eq!(
        starts(&*flight.writer),
        [
            "aaaa", "bbbb", "cccc", "dddd", "eeee", "ffff", "dddd", "eeee"
        ]
    );
    assert_eq!(report.ended, Ended::Done);
    assert_eq!(report.counts.calls, 8);
}

#[test]
fn an_answer_that_lands_after_the_end_was_decided_charges_no_failure_that_waits() {
    for (room, order, charged) in [
        (1, oldest(), 0),
        (2, oldest(), 0),
        (2, VecDeque::from(vec![0, 0, 1]), 1),
    ] {
        let (mut world, ids) = singles(4);
        let mut script = Script::new().always(|prompt, called| match word(prompt) {
            "bbbb" => failed(What::Unreadable),
            "cccc" => stopped(),
            _ => noting(prompt, called),
        });
        let mut flight = Flight::new(room, &mut script);
        flight.order = order;
        let plan = world.plan(Asked::Every);
        let report = world.fly(&mut flight, &plan);
        let extent = world.extent_of(ids[1], 1, 1);
        let parents: Vec<Id> = world
            .spooled
            .blocks()
            .iter()
            .map(|block| block.parent)
            .collect();
        if room == 1 {
            assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb", "cccc"]);
            assert_eq!(parents, [ids[0]]);
        } else {
            assert_eq!(starts(&*flight.writer), ["aaaa", "bbbb", "cccc", "dddd"]);
            assert_eq!(parents, [ids[0], ids[3]]);
        }
        assert_eq!(
            report.ended,
            Ended::Stopped(Cause::new(What::Unauthorized), Which::Writer)
        );
        assert_eq!(report.counts.failed, 1);
        assert_eq!(
            report.events,
            [Event::Failed {
                extent,
                cause: Cause::new(What::Unreadable)
            }]
        );
        assert_eq!(world.held.of(&extent), charged, "{room}");
    }
}

#[test]
fn a_run_starts_derive_at_once_start_wide_and_each_answer_adds_derive_at_once_step() {
    for (start, step, room, most, at_once) in [
        (2, 1, 4, vec![1, 2, 2, 3, 3, 4], None),
        (1, 2, 4, vec![1, 1, 2, 3, 3, 4], None),
        (3, 1, 2, vec![1, 2, 2, 2, 2, 2], None),
        (16, 1, 8, vec![1, 2, 3, 4, 4, 4], None::<usize>),
    ] {
        let (mut world, _) = singles(6);
        world.section.at_once_start.value = start;
        world.section.at_once_step.value = step;
        if let Some(at_once) = at_once {
            world.section.at_once.value = at_once;
        }
        let mut script = Script::new().always(noting);
        let mut flight = Flight::new(room, &mut script);
        let plan = world.plan(Asked::Every);
        let report = world.fly(&mut flight, &plan);
        assert_eq!(report.ended, Ended::Done);
        assert_eq!(starts(&*flight.writer), WORDS[..6]);
        assert_eq!(flight.most, most, "{start} {step} {room}");
    }
}

#[test]
fn a_busy_answer_makes_the_run_derive_at_once_start_wide_again() {
    let (mut world, _) = singles(8);
    world.section.at_once_start.value = 2;
    let mut seen = false;
    let mut script = Script::new().always(move |prompt, called| {
        if word(prompt) == "dddd" && !seen {
            seen = true;
            busy(Some(seconds(30)))
        } else {
            noting(prompt, called)
        }
    });
    let mut flight = Flight::new(3, &mut script);
    flight.elapse = VecDeque::from(vec![true]);
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    assert_eq!(
        starts(&*flight.writer),
        [
            "aaaa", "bbbb", "cccc", "dddd", "eeee", "ffff", "dddd", "gggg", "hhhh"
        ]
    );
    assert_eq!(flight.most, [1, 2, 2, 3, 3, 3, 2, 2, 2]);
    assert_eq!(flight.waited, [seconds(30)]);
    assert!(world.watch.slept.borrow().is_empty());
    assert_eq!(report.counts.calls, 9);
    assert_eq!(report.ended, Ended::Done);
}

fn kind_of(prompt: &Prompt) -> &'static str {
    if prompt.instruction == bilbo_derive::summary::instruction::text() {
        "summary"
    } else if prompt.instruction == bilbo_derive::tags::instruction::text() {
        "tags"
    } else {
        "window"
    }
}

fn word_in(prompt: &Prompt) -> &'static str {
    WORDS
        .into_iter()
        .find(|word| prompt.material.contains(word))
        .expect("a known word")
}

struct Kinds {
    report: bilbo_derive::run::Report,
    prompts: Vec<(String, String)>,
    started: Vec<(&'static str, &'static str)>,
}

fn kinds_flown(room: usize, order: VecDeque<usize>, calls: usize) -> Kinds {
    let mut world = summarising();
    world.summary.as_mut().expect("on").least.value = 0;
    with_tags(&mut world);
    world.section.window.value = 3;
    world.section.calls.value = calls;
    for record in ["cccc", "bbbb", "aaaa"] {
        world.entry("plain", &[record]);
    }
    let mut script = Script::new().always(|prompt, _| match kind_of(prompt) {
        "summary" => answer("The garden log."),
        "tags" => answer("garden"),
        _ => {
            let at = first_record(prompt);
            answer(&format!("r{at}\nThe user asked about {}.", word(prompt)))
        }
    });
    let mut flight = Flight::new(room, &mut script);
    flight.order = order;
    let plan = world.plan(Asked::Every);
    let report = world.fly(&mut flight, &plan);
    let script = &*flight.writer;
    let mut prompts: Vec<(String, String)> = script
        .prompts
        .iter()
        .map(|prompt| (prompt.instruction.clone(), prompt.material.clone()))
        .collect();
    prompts.sort();
    Kinds {
        report,
        prompts,
        started: script
            .prompts
            .iter()
            .map(|prompt| (kind_of(prompt), word_in(prompt)))
            .collect(),
    }
}

#[test]
fn the_requests_are_the_same_whatever_the_room_is_with_tags_and_summaries_on() {
    for calls in [3, 4, 5, 6, 7, 20] {
        let base = kinds_flown(1, oldest(), calls);
        if calls == 3 {
            assert_eq!(
                base.started,
                [("window", "aaaa"), ("tags", "aaaa"), ("summary", "aaaa")]
            );
            assert_eq!(base.report.ended, Ended::Calls);
        }
        if calls == 20 {
            assert_eq!(base.prompts.len(), 9);
            assert_eq!(base.report.ended, Ended::Done);
        }
        for room in [2, 3] {
            for order in [oldest(), newest()] {
                let case = kinds_flown(room, order, calls);
                assert_eq!(case.prompts, base.prompts, "{calls} {room}");
                assert_eq!(
                    case.report.counts.calls, base.report.counts.calls,
                    "{calls} {room}"
                );
                assert_eq!(case.report.ended, base.report.ended, "{calls} {room}");
            }
        }
    }
}
