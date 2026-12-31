use bilbo_derive::plan::{Asked, Plan, State, SummaryState, TagsState};
use bilbo_derive::summary;
use bilbo_derive::tags;
use bilbo_entries::exclude::Unsent;
use bilbo_store::id::Id;
use bilbo_store::labels::Tag;

use crate::fakes::{NOW, Script, World, answer, at};

/// Notes, tags and a summary all on.
fn everything() -> World {
    let mut world = World::new();
    let mut tagged = tags::keys::defaults();
    tagged.enabled.value = true;
    tagged.pick.value = [Tag::new("garden").expect("a tag")].into_iter().collect();
    world.tags = Some(tagged);
    world.summary = Some(summary::keys::defaults());
    world.summary.as_mut().expect("on").least.value = 0;
    world
}

fn noted(world: &mut World, records: &[&str]) -> Id {
    let parent = world.entry("plain", records);
    world.notes(parent, records.len() as u64, |_| {});
    parent
}

fn state_of(plan: &Plan, entry: Id) -> State {
    plan.states
        .iter()
        .find(|(held, _)| *held == entry)
        .map(|(_, state)| *state)
        .expect("a state")
}

/// A writer that answers every kind of call.
fn answering() -> Script {
    Script::new().always(|prompt, _| {
        if prompt.instruction == summary::instruction::text() {
            answer("The garden log.")
        } else if prompt.instruction == tags::instruction::text() {
            answer("garden")
        } else {
            answer("r1\nThe user asked about a topic.")
        }
    })
}

fn sent(writer: &Script, text: &str) -> bool {
    writer
        .prompts
        .iter()
        .any(|prompt| format!("{prompt:?}").contains(text))
}

#[test]
fn an_excluded_entry_sends_nothing_for_notes_tags_or_a_summary() {
    let mut world = everything();
    let unnoted = world.entry("plain", &["walnut one"]);
    let complete = noted(&mut world, &["walnut two"]);
    let open = world.entry("plain", &["beet one"]);
    world.excluded = vec![unnoted, complete];

    let plan = world.plan(Asked::Every);
    for entry in [unnoted, complete] {
        assert_eq!(state_of(&plan, entry), State::Excluded);
        assert!(
            plan.summaries
                .contains(&(entry, SummaryState::Out(State::Excluded)))
        );
        assert!(plan.tags.iter().all(|(held, _)| *held != entry));
    }
    assert!(plan.tags.iter().any(|(held, _)| *held == open) || !plan.due.is_empty());

    let mut writer = answering();
    world.calls(&mut writer, &plan);
    assert!(sent(&writer, "beet one"));
    assert!(!sent(&writer, "walnut"));
}

#[test]
fn an_entry_excluded_after_its_answer_is_dropped_at_the_replay() {
    let mut world = everything();
    let parent = world.entry("plain", &["walnut one"]);
    let complete = noted(&mut world, &["walnut two"]);
    let plan = world.plan(Asked::Every);
    assert!(plan.tags.contains(&(complete, TagsState::Due)));
    let mut writer = answering();
    world.calls(&mut writer, &plan);
    assert!(!world.spooled.files.is_empty() && !world.summary_spool.files.is_empty());
    let held = world.shelf.captures.len();
    world.excluded = vec![parent, complete];

    let replayed = world.replay();

    for (what, entry) in [
        ("a run", parent),
        ("the tags", complete),
        ("the summary", parent),
        ("the summary", complete),
    ] {
        let notice = format!("dropped {what} kept for {entry}: exclude leaves it out");
        assert!(
            replayed.notices.contains(&notice),
            "{notice}: {:?}",
            replayed.notices
        );
    }
    assert_eq!(replayed.written(), 0);
    assert_eq!(world.shelf.captures.len(), held);
    assert!(world.shelf.set_metas.is_empty());
    assert!(world.spooled.files.is_empty() && world.summary_spool.files.is_empty());
}

#[test]
fn a_replay_says_when_the_file_of_an_entry_cannot_be_asked() {
    let mut world = everything();
    let parent = world.entry("plain", &["walnut one"]);
    let plan = world.plan(Asked::Every);
    world.calls(&mut answering(), &plan);
    world.excluded = vec![parent];
    world.unsent = Unsent::NoFile;

    let replayed = world.replay();

    let notice = format!(
        "dropped a run kept for {parent}: exclude cannot be asked, since its file is gone or \
         cannot be read"
    );
    assert!(replayed.notices.contains(&notice), "{:?}", replayed.notices);
    assert_eq!(replayed.written(), 0);
}

#[test]
fn an_excluded_entry_named_on_the_command_line_is_not_sent() {
    let mut world = everything();
    let parent = world.entry("plain", &["walnut one"]);
    world.excluded = vec![parent];

    let plan = world.plan(Asked::Only(&[parent]));

    assert_eq!(state_of(&plan, parent), State::Excluded);
    assert!(plan.due.is_empty());
}

#[test]
fn the_question_is_asked_only_of_an_entry_a_run_could_take() {
    let mut world = World::new();
    let due = world.entry("plain", &["a"]);
    let growing = world.entry("plain", &["a"]);
    world.shelf.seal(growing, at(NOW - 60));
    let belongs = world.entry("plain", &["a"]);
    world.shelf.belong(belongs, due);
    let other = world.entry("other", &["a"]);

    world.plan(Asked::Every);

    let asked = world.asked_of_excluded.borrow();
    assert!(asked.contains(&due), "{asked:?}");
    for never in [growing, belongs, other] {
        assert!(!asked.contains(&never), "{never}: {asked:?}");
    }
}
