use bilbo_derive::instruction::Origin;
use bilbo_derive::plan::{State, SummaryState, TagsState};
use bilbo_derive::run::{Counts, Ended};
use bilbo_llm::model::{Cause, What};
use bilbo_store::id::Id;

use crate::console::facts;
use crate::console::message::{Message, Piece, line};
use crate::console::summary::Summary;
use crate::console::table::{Cell, Role, rows};
use crate::console::text::{count, group, home_path, noun, span};
use crate::console::theme::{Mark, Style, paint};
use crate::console::view::View;

type Field<'a> = &'a dyn Fn(&str) -> String;

fn kept(text: &str) -> String {
    text.to_owned()
}

pub fn counts(counts: &Counts) -> String {
    format!(
        "entries {}, calls {}, notes {}, dropped {}, refused {}, failed {}",
        counts.entries, counts.calls, counts.notes, counts.dropped, counts.refused, counts.failed
    )
}

pub fn plain(totals: &Counts, seconds: u64) -> String {
    format!(
        "{}\ntokens in {}, tokens out {}, seconds {seconds}\n",
        counts(totals),
        totals.tokens_in,
        totals.tokens_out
    )
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Committed {
    pub notes: u64,
    pub summaries: u64,
    pub retired: u64,
    pub tagged: std::collections::BTreeSet<Id>,
}

impl Committed {
    pub fn replayed(&mut self, replayed: &bilbo_derive::run::Replayed) {
        self.notes += replayed.notes;
        self.summaries += replayed.summarised;
        self.retired += replayed.retired;
        self.tagged.extend(replayed.tagged_ids.iter().copied());
    }

    pub fn interrupted(&mut self, interrupted: &bilbo_derive::run::Interrupted) {
        self.notes += interrupted.notes;
        self.summaries += interrupted.summarised;
        self.retired += interrupted.retired;
        self.tagged.extend(interrupted.tagged_ids.iter().copied());
    }

    pub fn changed(&self) -> bool {
        self.notes + self.summaries + self.retired > 0 || !self.tagged.is_empty()
    }

    fn clause(&self) -> String {
        if self.notes > 0 {
            format!("wrote {}", count(self.notes, "note", "notes"))
        } else if self.summaries > 0 {
            format!("wrote {}", count(self.summaries, "summary", "summaries"))
        } else if self.retired > 0 {
            format!("retired {}", count(self.retired, "summary", "summaries"))
        } else if !self.tagged.is_empty() {
            format!(
                "updated {}",
                count(self.tagged.len() as u64, "entry", "entries")
            )
        } else {
            "wrote no notes".to_owned()
        }
    }
}

pub struct Ran<'a> {
    pub totals: &'a Counts,
    pub millis: u64,
    pub committed: &'a Committed,
    pub trouble: bool,
}

fn mark_of(committed: &Committed, trouble: bool) -> Mark {
    if trouble {
        Mark::Warning
    } else if committed.changed() {
        Mark::Done
    } else {
        Mark::Same
    }
}

pub fn committed_only(committed: &Committed, view: &View) -> String {
    let message = Message::made_of(
        mark_of(committed, true),
        &[Piece::Words(&committed.clause())],
    );
    let mut text = message.human_lines(view).join("\n");
    text.push('\n');
    text
}

pub fn human(ran: &Ran<'_>, view: &View) -> String {
    let totals = ran.totals;
    let mut summary = Summary::new(mark_of(ran.committed, ran.trouble), ran.committed.clause())
        .counts(&[
            (totals.entries, "entry", "entries"),
            (totals.calls, "call", "calls"),
            (totals.dropped, "dropped", "dropped"),
            (totals.refused, "refused", "refused"),
            (totals.failed, "failed", "failed"),
        ]);
    if totals.calls > 0 {
        summary = summary.measure(format!(
            "{} in, {} out in {}",
            count(totals.tokens_in, "token", "tokens"),
            count(totals.tokens_out, "token", "tokens"),
            span(ran.millis)
        ));
    }
    let mut text = summary.message().human_lines(view).join("\n");
    text.push('\n');
    text
}

pub const NO_NOTE: &str = "the answer holds no note bilbo can keep";
pub const NO_TAG: &str = "the answer names no tag bilbo can keep";
pub const NO_SUMMARY: &str = "the answer holds no summary bilbo can keep";
pub const NONE_TO_PICK: &str = "not due: none to pick from";
pub const BOTH: &str = "the answer picks a tag and says none fits";

pub fn sentence(what: What) -> &'static str {
    match what {
        What::RateLimit => "it limits the rate of requests",
        What::Overloaded => "it is overloaded",
        What::ServerError => "it had an error of its own",
        What::Timeout => "it gave no answer within llm.timeout",
        What::NoConnection => "it could not be reached",
        What::Tls => "the connection could not be made secure",
        What::Unauthorized => "it does not take the key",
        What::Billing => "the account has no credit or reached a spend limit",
        What::Forbidden => "it does not allow this request",
        What::NotFound => "it has no such model or address",
        What::Rejected => "it rejected the request",
        What::NotStarted => "its program could not be started",
        What::Unreadable => "bilbo cannot read what came back",
        What::TooLarge => "what came back is over llm.response",
        What::StopReason => "the answer ended for a reason bilbo does not take",
        What::ToolUsed => "the tool reached a tool of its own",
        What::ToolError => "the tool reported an error",
        What::HoldsKey => "what came back holds the key, and nothing of it was kept",
        What::Cut => "the answer was cut at derive.answer_tokens; raise it or lower derive.window",
    }
}

pub fn tail(cause: &Cause, api: bool) -> String {
    let lead = if api { "HTTP" } else { "exit" };
    let mut head: Vec<String> = Vec::new();
    if let Some(status) = cause.status {
        head.push(status.to_string());
    }
    head.extend(cause.kind.iter().cloned());
    head.extend(cause.code.iter().cloned());
    let mut parts = Vec::new();
    if !head.is_empty() {
        parts.push(format!("{lead} {}", head.join(" ")));
    }
    if let Some(request) = &cause.request {
        parts.push(format!("request {request}"));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join(", "))
    }
}

pub fn what(cause: &Cause, api: bool) -> String {
    if cause.what == What::Cut && !api {
        return format!(
            "the answer was cut by the tool; lower derive.window{}",
            tail(cause, api)
        );
    }
    if cause.what == What::Unauthorized && !api {
        return format!(
            "the tool is not logged in, or its login is no longer taken{}",
            tail(cause, api)
        );
    }
    if cause.what == What::Billing && !api {
        return format!(
            "the plan's usage limit is reached, or the account has no credit{}",
            tail(cause, api)
        );
    }
    format!("{}{}", sentence(cause.what), tail(cause, api))
}

pub fn tags_what(cause: &Cause, api: bool) -> String {
    if cause.what != What::Cut {
        return what(cause, api);
    }
    let sentence = if api {
        "the answer was cut at derive.answer_tokens; raise it or lower derive.tags.notes"
    } else {
        "the answer was cut by the tool; lower derive.tags.notes"
    };
    format!("{sentence}{}", tail(cause, api))
}

pub fn summary_what(cause: &Cause, api: bool) -> String {
    if cause.what != What::Cut {
        return what(cause, api);
    }
    let sentence = if api {
        "the answer was cut at derive.answer_tokens; raise it or lower derive.summary.window"
    } else {
        "the answer was cut by the tool; lower derive.summary.window"
    };
    format!("{sentence}{}", tail(cause, api))
}

pub fn stopped(cause: &Cause, api: bool, why: Option<&str>) -> String {
    match (cause.what, why) {
        (What::NotStarted, Some(why)) => {
            format!("{}: {why}{}", sentence(cause.what), tail(cause, api))
        }
        _ => what(cause, api),
    }
}

pub fn why_after(ended: &Ended, why: Option<&str>) -> Option<String> {
    let own = matches!(ended, Ended::Stopped(cause, _) if cause.what == What::NotStarted);
    why.filter(|_| !own).map(str::to_owned)
}

pub fn place(extent: &bilbo_derive::tries::Extent) -> String {
    format!("{} #r{}-{}", extent.parent, extent.first, extent.last)
}

pub fn state_text(state: State) -> &'static str {
    match state {
        State::Due => "due",
        State::Covered => "covered",
        State::PassedOver => "passed over",
        State::StillGrowing => "still growing",
        State::LabelsNotCurrent => "left out: labels not current",
        State::NoInstruction => "left out: no instruction",
        State::BelongsToAnother => "left out: belongs to another entry",
        State::NotNamed => "left out: not named by derive.in",
        State::LeftOut => "left out: derive.not_in",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Noted {
    pub entry: Id,
    pub note_entry: Option<Id>,
    pub notes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRow {
    pub entry: Id,
    pub state: String,
    pub holder: Option<Id>,
    pub notes: u64,
}

impl EntryRow {
    pub fn of(state: State, noted: &Noted) -> Self {
        Self {
            entry: noted.entry,
            state: state_text(state).to_owned(),
            holder: noted.note_entry,
            notes: noted.notes,
        }
    }

    pub fn line(&self) -> String {
        self.line_in(&kept)
    }

    fn line_in(&self, field: Field<'_>) -> String {
        let holder = self
            .holder
            .map_or_else(|| "-".to_owned(), |id| id.to_string());
        format!(
            "entry\t{}\t{}\t{holder}\t{}",
            self.entry,
            field(&self.state),
            self.notes
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindRow {
    pub kind: String,
    pub origin: Origin,
    pub instruction: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotDue {
    pub growing: u64,
    pub covered: u64,
    pub belongs: u64,
    pub passed: u64,
    pub labels: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagsDry {
    pub due: u64,
    pub calls: u64,
    pub tokens: u64,
    pub pick: usize,
    pub model: Option<String>,
    pub instruction: Option<(Origin, String)>,
    pub rows: Vec<TagsRow>,
}

pub fn tags_state(state: Option<TagsState>, entry: State) -> String {
    match (state, entry) {
        (Some(TagsState::Due), _) => "due".to_owned(),
        (Some(TagsState::Asked), _) => "asked".to_owned(),
        (Some(TagsState::PassedOver), _) => "passed over".to_owned(),
        (Some(TagsState::NotComplete), _) => "not due: notes not complete".to_owned(),
        (Some(TagsState::NoNote), _) => "not due: no note".to_owned(),
        (None, state) => format!("not due: {}", state_text(state)),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagsRow {
    pub entry: Id,
    pub state: String,
    pub held: Vec<String>,
}

impl TagsRow {
    pub fn line(&self) -> String {
        self.line_in(&kept)
    }

    fn line_in(&self, field: Field<'_>) -> String {
        format!(
            "tags\t{}\t{}\t{}",
            self.entry,
            field(&self.state),
            self.held_text(field)
        )
    }

    fn held_text(&self, field: Field<'_>) -> String {
        if self.held.is_empty() {
            "-".to_owned()
        } else {
            self.held
                .iter()
                .map(|name| field(name))
                .collect::<Vec<_>>()
                .join(",")
        }
    }
}

pub fn tags_line(tags: &TagsDry) -> String {
    tags_line_in(tags, &kept)
}

fn tags_line_in(tags: &TagsDry, field: Field<'_>) -> String {
    if tags.pick == 0 {
        return "tags: none to pick from: derive.tags.pick is empty".to_owned();
    }
    let mut line = format!(
        "tags: {} entries due; this run {} calls, {} tokens of notes to send; {} tags to pick from",
        tags.due, tags.calls, tags.tokens, tags.pick
    );
    if let Some((held, id)) = &tags.instruction {
        line.push_str(&format!(
            "; instruction ({}, {})",
            origin_in(held, field),
            field(id)
        ));
    }
    if let Some(model) = &tags.model {
        line.push_str(&format!("; model {}", field(model)));
    }
    line
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummariesDry {
    pub due: u64,
    pub calls: u64,
    pub tokens: u64,
    pub instruction: (Origin, String),
    pub rows: Vec<SummaryRow>,
}

pub fn summary_state(state: SummaryState) -> String {
    match state {
        SummaryState::Due => "due".to_owned(),
        SummaryState::Written => "written".to_owned(),
        SummaryState::PassedOver => "passed over".to_owned(),
        SummaryState::NotComplete => "not due: notes not complete".to_owned(),
        SummaryState::NoNote => "not due: no note".to_owned(),
        SummaryState::Short => "not due: short".to_owned(),
        SummaryState::NoReader => "not due: no reader reads its kind".to_owned(),
        SummaryState::Forgotten => "not due: forgotten".to_owned(),
        SummaryState::Out(state) => format!("not due: {}", state_text(state)),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryRow {
    pub entry: Id,
    pub state: String,
}

impl SummaryRow {
    pub fn line(&self) -> String {
        self.line_in(&kept)
    }

    fn line_in(&self, field: Field<'_>) -> String {
        format!("summary\t{}\t{}", self.entry, field(&self.state))
    }
}

pub fn summaries_line(summaries: &SummariesDry) -> String {
    summaries_line_in(summaries, &kept)
}

fn summaries_line_in(summaries: &SummariesDry, field: Field<'_>) -> String {
    let (held, id) = &summaries.instruction;
    format!(
        "summaries: {} entries due; this run {} calls, {} tokens to send; instruction ({}, {})",
        summaries.due,
        summaries.calls,
        summaries.tokens,
        origin_in(held, field),
        field(id)
    )
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dry {
    pub off: Vec<String>,
    pub kinds: Vec<KindRow>,
    pub by_scope: bool,
    pub named: u64,
    pub left_out: u64,
    pub due: u64,
    pub not_due: NotDue,
    pub calls: u64,
    pub entries: u64,
    pub tokens: u64,
    pub limit: usize,
    pub provider: Vec<String>,
    pub entry_rows: Vec<EntryRow>,
    pub tags: Option<TagsDry>,
    pub summaries: Option<SummariesDry>,
}

fn origin_in(origin: &Origin, field: Field<'_>) -> String {
    match origin {
        Origin::Shipped => "built in".to_owned(),
        Origin::File(path) => field(&path.display().to_string()),
    }
}

pub fn lines(dry: &Dry) -> Vec<String> {
    lines_in(dry, &kept)
}

pub fn lines_for_agent(dry: &Dry, view: &View) -> Vec<String> {
    lines_in(dry, &|text| line(view, text))
}

fn lines_in(dry: &Dry, field: Field<'_>) -> Vec<String> {
    let mut lines: Vec<String> = dry
        .off
        .iter()
        .map(|text| format!("off: {text}; a run would send nothing"))
        .collect();
    let kinds: Vec<String> = dry
        .kinds
        .iter()
        .map(|row| {
            format!(
                "{} ({}, {})",
                field(&row.kind),
                origin_in(&row.origin, field),
                field(&row.instruction)
            )
        })
        .collect();
    let kinds = if kinds.is_empty() {
        "none".to_owned()
    } else {
        kinds.join(", ")
    };
    lines.push(format!("kinds: {kinds}"));
    let by = if dry.by_scope {
        "derive.all and derive.in"
    } else {
        "derive.in"
    };
    lines.push(format!(
        "named: {} entries by {by}, {} of them left out by derive.not_in",
        dry.named, dry.left_out
    ));
    lines.push(format!("due: {} entries", dry.due));
    let due = &dry.not_due;
    let items: Vec<String> = [
        (due.growing, "still growing"),
        (due.covered, "covered"),
        (due.belongs, "belong to another entry"),
        (due.passed, "passed over"),
        (due.labels, "with labels not current"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, what)| format!("{count} {what}"))
    .collect();
    if !items.is_empty() {
        lines.push(format!("not due: {}", items.join(", ")));
    }
    lines.push(format!(
        "this run: {} calls for {} entries, {} tokens of records to send (derive.calls {})",
        dry.calls, dry.entries, dry.tokens, dry.limit
    ));
    lines.extend(dry.tags.iter().map(|tags| tags_line_in(tags, field)));
    lines.extend(
        dry.summaries
            .iter()
            .map(|summaries| summaries_line_in(summaries, field)),
    );
    lines.extend(dry.provider.iter().map(|text| field(text)));
    lines.extend(dry.entry_rows.iter().map(|row| row.line_in(field)));
    lines.extend(
        dry.tags
            .iter()
            .flat_map(|tags| tags.rows.iter().map(|row| row.line_in(field))),
    );
    lines.extend(
        dry.summaries
            .iter()
            .flat_map(|summaries| summaries.rows.iter().map(|row| row.line_in(field))),
    );
    lines
}

fn fact(view: &View, key: &str, value: &str) -> String {
    facts::lines(view, &[(key, value.to_owned())]).remove(0)
}

fn shown_origin(origin: &Origin, view: &View) -> String {
    match origin {
        Origin::Shipped => "built in".to_owned(),
        Origin::File(path) => line(view, &home_path(&path.display().to_string(), view.home)),
    }
}

fn table(view: &View, heading: &str, table: &[Vec<Cell>]) -> Vec<String> {
    if table.is_empty() {
        return Vec::new();
    }
    let mut found = vec![paint(view, Style::Heading, heading)];
    found.extend(rows(view, table));
    found
}

pub fn dry_human(dry: &Dry, view: &View, whole: bool) -> Vec<String> {
    let mut found = Vec::new();
    if !dry.off.is_empty() {
        let mut off = Message::made_of(
            Mark::Nothing,
            &[Piece::Words("derive is off; a run would send nothing")],
        );
        off.details = dry
            .off
            .iter()
            .map(|why| crate::console::message::Detail::Text(why.clone()))
            .collect();
        found.extend(off.human_lines(view));
    }
    let kinds: Vec<String> = dry
        .kinds
        .iter()
        .map(|row| {
            format!(
                "{} ({}, {})",
                line(view, &row.kind),
                shown_origin(&row.origin, view),
                line(view, &row.instruction)
            )
        })
        .collect();
    let kinds = if kinds.is_empty() {
        "none".to_owned()
    } else {
        kinds.join(", ")
    };
    found.push(fact(view, "kinds", &kinds));
    if !whole {
        return found;
    }
    let by = if dry.by_scope {
        "derive.all and derive.in"
    } else {
        "derive.in"
    };
    found.push(fact(
        view,
        "named",
        &format!(
            "{} by {by}, {} of them left out by derive.not_in",
            count(dry.named, "entry", "entries"),
            group(dry.left_out)
        ),
    ));
    found.push(fact(view, "due", &count(dry.due, "entry", "entries")));
    let due = &dry.not_due;
    let belongs = format!(
        "{} to another entry",
        noun(due.belongs, "belongs", "belong")
    );
    let items: Vec<String> = [
        (due.growing, "still growing"),
        (due.covered, "covered"),
        (due.belongs, belongs.as_str()),
        (due.passed, "passed over"),
        (due.labels, "with labels not current"),
    ]
    .into_iter()
    .filter(|(number, _)| *number > 0)
    .map(|(number, what)| format!("{} {what}", group(number)))
    .collect();
    if !items.is_empty() {
        found.push(fact(view, "not due", &items.join(", ")));
    }
    found.push(fact(
        view,
        "this run",
        &format!(
            "{} for {}, {} of records to send (derive.calls {})",
            count(dry.calls, "call", "calls"),
            count(dry.entries, "entry", "entries"),
            count(dry.tokens, "token", "tokens"),
            dry.limit
        ),
    ));
    let outside = |text: &str| line(view, text);
    for text in dry
        .tags
        .iter()
        .map(|tags| tags_facts(tags, view, &outside))
        .chain(
            dry.summaries
                .iter()
                .map(|summaries| summaries_facts(summaries, view, &outside)),
        )
    {
        found.push(text);
    }
    for text in &dry.provider {
        let shown = line(view, text);
        match shown.split_once(": ") {
            Some((key, value)) if !key.contains(' ') => found.push(fact(view, key, value)),
            _ => found.push(shown),
        }
    }
    let entries: Vec<Vec<Cell>> = dry
        .entry_rows
        .iter()
        .map(|row| {
            vec![
                Cell::new(Role::Name, row.entry.to_string()),
                Cell::new(Role::Plain, row.state.clone()),
                Cell::new(
                    Role::Meta,
                    row.holder
                        .map_or_else(|| "-".to_owned(), |id| id.to_string()),
                ),
                Cell::new(Role::Number, row.notes.to_string()),
            ]
        })
        .collect();
    found.extend(table(view, "entries:", &entries));
    if let Some(tags) = &dry.tags {
        let own: Vec<Vec<Cell>> = tags
            .rows
            .iter()
            .map(|row| {
                vec![
                    Cell::new(Role::Name, row.entry.to_string()),
                    Cell::new(Role::Plain, row.state.clone()),
                    Cell::new(Role::Meta, row.held_text(&kept)),
                ]
            })
            .collect();
        found.extend(table(view, "tags:", &own));
    }
    if let Some(summaries) = &dry.summaries {
        let own: Vec<Vec<Cell>> = summaries
            .rows
            .iter()
            .map(|row| {
                vec![
                    Cell::new(Role::Name, row.entry.to_string()),
                    Cell::new(Role::Plain, row.state.clone()),
                ]
            })
            .collect();
        found.extend(table(view, "summaries:", &own));
    }
    found
}

fn tags_facts(tags: &TagsDry, view: &View, field: Field<'_>) -> String {
    if tags.pick == 0 {
        return fact(view, "tags", "none to pick from: derive.tags.pick is empty");
    }
    let mut value = format!(
        "{} due; this run {}, {} of notes to send; {} to pick from",
        count(tags.due, "entry", "entries"),
        count(tags.calls, "call", "calls"),
        count(tags.tokens, "token", "tokens"),
        count(tags.pick as u64, "tag", "tags")
    );
    if let Some((held, id)) = &tags.instruction {
        value.push_str(&format!(
            "; instruction ({}, {})",
            shown_origin(held, view),
            field(id)
        ));
    }
    if let Some(model) = &tags.model {
        value.push_str(&format!("; model {}", field(model)));
    }
    fact(view, "tags", &value)
}

fn summaries_facts(summaries: &SummariesDry, view: &View, field: Field<'_>) -> String {
    let (held, id) = &summaries.instruction;
    fact(
        view,
        "summaries",
        &format!(
            "{} due; this run {}, {} to send; instruction ({}, {})",
            count(summaries.due, "entry", "entries"),
            count(summaries.calls, "call", "calls"),
            count(summaries.tokens, "token", "tokens"),
            shown_origin(held, view),
            field(id)
        ),
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bilbo_derive::instruction::Origin;
    use bilbo_derive::plan::State;
    use bilbo_derive::run::{Counts, Ended, Which};
    use bilbo_llm::model::{Cause, What};
    use bilbo_store::id::Id;

    use super::{
        Dry, EntryRow, KindRow, NotDue, Noted, counts, dry_human, lines, lines_for_agent, plain,
        sentence, stopped, summary_what, tail, what, why_after,
    };
    use crate::console::view::View;

    #[test]
    fn the_counts_are_two_lines_of_plain_digits() {
        let totals = Counts {
            entries: 3,
            calls: 4,
            notes: 31,
            dropped: 2,
            refused: 0,
            failed: 0,
            passed: 5,
            tokens_in: 91806,
            tokens_out: 7340,
        };
        assert_eq!(
            plain(&totals, 48),
            "entries 3, calls 4, notes 31, dropped 2, refused 0, failed 0\n\
             tokens in 91806, tokens out 7340, seconds 48\n"
        );
        assert_eq!(
            plain(&Counts::default(), 0),
            "entries 0, calls 0, notes 0, dropped 0, refused 0, failed 0\n\
             tokens in 0, tokens out 0, seconds 0\n"
        );
        assert_eq!(counts(&totals).lines().count(), 1);
    }

    #[test]
    fn each_what_has_its_sentence_and_the_tail_holds_the_parts_there_are() {
        let all = [
            (What::RateLimit, "it limits the rate of requests"),
            (What::Overloaded, "it is overloaded"),
            (What::ServerError, "it had an error of its own"),
            (What::Timeout, "it gave no answer within llm.timeout"),
            (What::NoConnection, "it could not be reached"),
            (What::Tls, "the connection could not be made secure"),
            (What::Unauthorized, "it does not take the key"),
            (
                What::Billing,
                "the account has no credit or reached a spend limit",
            ),
            (What::Forbidden, "it does not allow this request"),
            (What::NotFound, "it has no such model or address"),
            (What::Rejected, "it rejected the request"),
            (What::NotStarted, "its program could not be started"),
            (What::Unreadable, "bilbo cannot read what came back"),
            (What::TooLarge, "what came back is over llm.response"),
            (
                What::StopReason,
                "the answer ended for a reason bilbo does not take",
            ),
            (What::ToolUsed, "the tool reached a tool of its own"),
            (What::ToolError, "the tool reported an error"),
            (
                What::HoldsKey,
                "what came back holds the key, and nothing of it was kept",
            ),
            (
                What::Cut,
                "the answer was cut at derive.answer_tokens; raise it or lower derive.window",
            ),
        ];
        let said: Vec<(What, &str)> = all
            .iter()
            .map(|(what, _)| (*what, sentence(*what)))
            .collect();
        assert_eq!(said, all);
        let full = Cause {
            what: What::NotFound,
            status: Some(404),
            kind: Some("not_found_error".to_owned()),
            code: Some("model_gone".to_owned()),
            request: Some("req_test1".to_owned()),
        };
        assert_eq!(
            tail(&full, true),
            " (HTTP 404 not_found_error model_gone, request req_test1)"
        );
        assert_eq!(
            tail(&full, false),
            " (exit 404 not_found_error model_gone, request req_test1)"
        );
        let some = Cause {
            kind: None,
            code: None,
            request: None,
            ..full.clone()
        };
        assert_eq!(tail(&some, true), " (HTTP 404)");
        let request = Cause {
            status: None,
            kind: None,
            code: None,
            ..full
        };
        assert_eq!(tail(&request, false), " (request req_test1)");
        assert_eq!(tail(&Cause::new(What::Cut), true), "");
    }

    #[test]
    fn the_dry_runs_lines_come_in_their_order_and_an_empty_one_is_absent() {
        let mut dry = Dry {
            kinds: vec![
                KindRow {
                    kind: "session".to_owned(),
                    origin: Origin::Shipped,
                    instruction: "9f86d081884c7d65".to_owned(),
                },
                KindRow {
                    kind: "markdown".to_owned(),
                    origin: Origin::File(PathBuf::from("/home/me/notes/markdown.txt")),
                    instruction: "4c1a70b9e2d355f0".to_owned(),
                },
            ],
            named: 412,
            left_out: 14,
            due: 37,
            not_due: NotDue {
                growing: 12,
                covered: 340,
                belongs: 9,
                passed: 2,
                labels: 1,
            },
            calls: 20,
            entries: 14,
            tokens: 380_122,
            limit: 20,
            provider: vec!["provider: anthropic, via api, model m, at https://x".to_owned()],
            entry_rows: vec![EntryRow {
                entry: Id::from_bytes([0xA; 16]),
                state: "covered".to_owned(),
                holder: None,
                notes: 0,
            }],
            ..Dry::default()
        };
        assert_eq!(
            lines(&dry),
            [
                "kinds: session (built in, 9f86d081884c7d65), markdown (/home/me/notes/markdown.txt, 4c1a70b9e2d355f0)",
                "named: 412 entries by derive.in, 14 of them left out by derive.not_in",
                "due: 37 entries",
                "not due: 12 still growing, 340 covered, 9 belong to another entry, 2 passed over, 1 with labels not current",
                "this run: 20 calls for 14 entries, 380122 tokens of records to send (derive.calls 20)",
                "provider: anthropic, via api, model m, at https://x",
                format!("entry\t{}\tcovered\t-\t0", Id::from_bytes([0xA; 16])).as_str(),
            ]
        );
        dry.off = vec!["derive.enabled is false".to_owned()];
        dry.not_due = NotDue::default();
        dry.kinds.clear();
        dry.provider.clear();
        dry.entry_rows.clear();
        assert_eq!(
            lines(&dry),
            [
                "off: derive.enabled is false; a run would send nothing",
                "kinds: none",
                "named: 412 entries by derive.in, 14 of them left out by derive.not_in",
                "due: 37 entries",
                "this run: 20 calls for 14 entries, 380122 tokens of records to send (derive.calls 20)",
            ]
        );
    }

    fn full() -> Dry {
        Dry {
            off: vec![
                "derive.enabled is false".to_owned(),
                "llm.provider is not set".to_owned(),
                "derive.in is empty".to_owned(),
            ],
            kinds: vec![KindRow {
                kind: "markdown".to_owned(),
                origin: Origin::File(PathBuf::from("/home/me/notes/markdown.txt")),
                instruction: "4c1a70b9e2d355f0".to_owned(),
            }],
            named: 1,
            left_out: 0,
            due: 1,
            calls: 1,
            entries: 1,
            tokens: 1,
            limit: 20,
            provider: vec![
                "provider: anthropic, via api, model m".to_owned(),
                "version: 2026-10-21".to_owned(),
                "key: the variable ANTHROPIC_API_KEY, which is set".to_owned(),
            ],
            entry_rows: vec![EntryRow {
                entry: Id::parse("01M6ZGE4KTBYYH07AS2KVMSCAF").expect("an id"),
                state: "due".to_owned(),
                holder: None,
                notes: 0,
            }],
            tags: Some(super::TagsDry {
                due: 1,
                calls: 1,
                tokens: 1,
                pick: 5,
                rows: vec![super::TagsRow {
                    entry: Id::parse("01M6ZGE4KTBYYH07AS2KVMSCAF").expect("an id"),
                    state: "due".to_owned(),
                    held: Vec::new(),
                }],
                ..super::TagsDry::default()
            }),
            summaries: Some(super::SummariesDry {
                due: 1,
                calls: 1,
                tokens: 1,
                instruction: (Origin::Shipped, "7fdf9f0d93f443e3".to_owned()),
                rows: vec![super::SummaryRow {
                    entry: Id::parse("01M6ZGE4KTBYYH07AS2KVMSCAF").expect("an id"),
                    state: "due".to_owned(),
                }],
            }),
            ..Dry::default()
        }
    }

    fn at_home() -> View {
        View {
            home: Some("/home/me"),
            ..View::HUMAN
        }
    }

    #[test]
    fn the_dry_run_is_a_message_a_fact_list_and_tables() {
        let shown = dry_human(&full(), &at_home(), true);
        assert_eq!(
            shown[0],
            "\x1b[2m○\x1b[22m  derive is off; a run would send nothing"
        );
        assert!(shown.contains(&"   \x1b[2mderive.enabled is false\x1b[22m".to_owned()));
        assert!(shown.contains(
            &"\x1b[2mkinds:\x1b[22m markdown (~/notes/markdown.txt, 4c1a70b9e2d355f0)".to_owned()
        ));
        assert!(shown.contains(&"\x1b[2mdue:\x1b[22m 1 entry".to_owned()));
        assert!(shown.contains(&"\x1b[1mentries:\x1b[22m".to_owned()));
        assert!(shown.contains(&"\x1b[1mtags:\x1b[22m".to_owned()));
        assert!(shown.contains(&"\x1b[1msummaries:\x1b[22m".to_owned()));
        assert!(shown.iter().all(|row| !row.contains('\t')), "{shown:?}");
        let mut big = full();
        big.tokens = 380_122;
        assert!(
            dry_human(&big, &at_home(), true)
                .iter()
                .any(|row| row.contains("380,122 tokens of records"))
        );
    }

    #[test]
    fn the_dry_runs_plain_lines_are_not_touched() {
        let mut dry = full();
        dry.tokens = 380_122;
        dry.calls = 1;
        let plain = lines(&dry);
        assert!(plain.contains(
            &"this run: 1 calls for 1 entries, 380122 tokens of records to send (derive.calls 20)"
                .to_owned()
        ));
        assert!(plain.contains(&"due: 1 entries".to_owned()));
        assert!(plain.contains(&"entry\t01M6ZGE4KTBYYH07AS2KVMSCAF\tdue\t-\t0".to_owned()));
        assert!(plain.iter().all(|row| !row.contains('\x1b')));
    }

    #[test]
    fn every_shape_of_a_dry_run_has_its_view() {
        let shown = dry_human(&full(), &at_home(), true);
        let reasons = shown
            .iter()
            .filter(|row| row.starts_with("   \x1b[2m") && !row.contains("entries"))
            .count();
        assert_eq!(reasons, 3);
        assert_eq!(shown.iter().filter(|row| row.contains('○')).count(), 1);
        for key in ["tags", "summaries", "provider", "version", "key"] {
            assert!(
                shown
                    .iter()
                    .any(|row| row.starts_with(&format!("\x1b[2m{key}:\x1b[22m "))),
                "{key}: {shown:?}"
            );
        }
        assert!(shown.contains(&"\x1b[1mtags:\x1b[22m".to_owned()));
        assert!(shown.contains(&"\x1b[1msummaries:\x1b[22m".to_owned()));
        let untrusted = dry_human(&full(), &at_home(), false);
        assert_eq!(untrusted.len(), 5);
        assert!(untrusted[4].starts_with("\x1b[2mkinds:\x1b[22m"));
        let mut quiet = full();
        quiet.off.clear();
        let untrusted = dry_human(&quiet, &at_home(), false);
        assert_eq!(untrusted.len(), 1);
        assert!(untrusted[0].starts_with("\x1b[2mkinds:\x1b[22m"));
        let mut none = full();
        none.tags = Some(super::TagsDry::default());
        assert!(dry_human(&none, &at_home(), true).contains(
            &"\x1b[2mtags:\x1b[22m none to pick from: derive.tags.pick is empty".to_owned()
        ));
    }

    #[test]
    fn a_path_with_a_space_after_the_home_is_whole_and_the_verb_agrees_with_its_count() {
        let mut dry = full();
        dry.off.clear();
        dry.kinds[0].origin = Origin::File(PathBuf::from("/home/me other/rules"));
        dry.not_due.belongs = 1;
        let one = dry_human(&dry, &at_home(), true);
        assert!(
            one[0].contains("markdown (/home/me other/rules, 4c1a70b9e2d355f0)"),
            "{one:?}"
        );
        assert!(
            one.iter()
                .any(|row| row.contains("1 belongs to another entry")),
            "{one:?}"
        );
        assert!(lines(&dry).contains(&"not due: 1 belong to another entry".to_owned()));
        dry.not_due.belongs = 9;
        dry.kinds[0].origin = Origin::File(PathBuf::from("/home/me/rules"));
        let nine = dry_human(&dry, &at_home(), true);
        assert!(nine[0].contains("(~/rules, "), "{nine:?}");
        assert!(
            nine.iter()
                .any(|row| row.contains("9 belong to another entry")),
            "{nine:?}"
        );
    }

    #[test]
    fn a_row_with_a_tab_or_a_control_character_in_a_field_stays_one_row_at_an_agents_terminal() {
        let entry = Id::from_bytes([1; 16]);
        let mut dry = full();
        dry.entry_rows = vec![EntryRow {
            entry,
            state: "due\tx\u{1b}[2J".to_owned(),
            holder: None,
            notes: 3,
        }];
        dry.tags.as_mut().expect("tags").rows = vec![super::TagsRow {
            entry,
            state: "asked".to_owned(),
            held: vec!["a\nb".to_owned(), "c\u{202e}".to_owned()],
        }];
        dry.summaries.as_mut().expect("summaries").rows = vec![super::SummaryRow {
            entry,
            state: "due\u{1b}".to_owned(),
        }];
        let agent = View {
            human: false,
            paint: false,
            terminal: true,
            ..View::HUMAN
        };
        let shown = lines_for_agent(&dry, &agent);
        for (prefix, fields) in [("entry\t", 5), ("tags\t", 4), ("summary\t", 3)] {
            let row = shown
                .iter()
                .find(|row| row.starts_with(prefix))
                .unwrap_or_else(|| panic!("{prefix}: {shown:?}"));
            assert_eq!(row.split('\t').count(), fields, "{row:?}");
            assert!(
                !row.contains('\u{1b}') && !row.contains('\u{202e}'),
                "{row:?}"
            );
        }
        assert!(shown.iter().any(|row| row.contains("due\\tx\\u{1b}[2J")));
        let plain = lines(&dry);
        assert!(plain.iter().any(|row| row.contains("due\tx\u{1b}[2J")));
        assert!(
            shown.contains(&format!("tags\t{entry}\tasked\ta\\nb,c\\u{{202e}}")),
            "{shown:?}"
        );
        assert!(
            plain.contains(&format!("tags\t{entry}\tasked\ta\nb,c{}", '\u{202e}')),
            "{plain:?}"
        );
    }

    #[test]
    fn the_dry_runs_numbers_take_the_count_rule() {
        let shown = dry_human(&full(), &at_home(), true);
        assert!(shown.contains(
            &"\x1b[2mthis run:\x1b[22m 1 call for 1 entry, 1 token of records to send (derive.calls 20)"
                .to_owned()
        ));
        assert!(shown.iter().any(|row| row.contains(
            "1 entry due; this run 1 call, 1 token of notes to send; 5 tags to pick from"
        )));
        assert!(shown.iter().any(|row| {
            row.contains("1 entry due; this run 1 call, 1 token to send; instruction (built in")
        }));
        let plain = lines(&full());
        assert!(
            plain.contains(
                &"this run: 1 calls for 1 entries, 1 tokens of records to send (derive.calls 20)"
                    .to_owned()
            )
        );
    }

    #[test]
    fn no_field_of_a_dry_run_sends_an_escape_to_a_terminal() {
        let mut dry = full();
        dry.off.clear();
        dry.kinds[0].origin = Origin::File(PathBuf::from("/home/me/not\u{1b}[31mes/markdown.txt"));
        dry.provider = vec!["provider: anthropic, program /bin/c\u{1b}[2Jlaude\u{202e}".to_owned()];
        dry.tags.as_mut().expect("tags").instruction = Some((
            Origin::File(PathBuf::from("/home/me/t\u{1b}x.txt")),
            "a5d3".to_owned(),
        ));
        dry.summaries.as_mut().expect("summaries").instruction = (
            Origin::File(PathBuf::from("/home/me/s\u{1b}x.txt")),
            "7fdf".to_owned(),
        );
        let person = dry_human(&dry, &at_home(), true).join("\n");
        assert!(!person.contains("\u{1b}[31m") && !person.contains("\u{1b}[2J"));
        assert!(!person.contains('\u{202e}'));
        assert!(
            person.contains("~/not\\u{1b}[31mes/markdown.txt"),
            "{person}"
        );
        assert!(
            person.contains("/bin/c\\u{1b}[2Jlaude\\u{202e}"),
            "{person}"
        );
        let agent_view = View {
            human: false,
            paint: false,
            terminal: true,
            ..View::HUMAN
        };
        let agent = lines_for_agent(&dry, &agent_view);
        let all = agent.join("\n");
        assert!(
            !all.contains('\u{1b}') && !all.contains('\u{202e}'),
            "{all}"
        );
        for escaped in [
            "not\\u{1b}[31mes",
            "t\\u{1b}x.txt",
            "s\\u{1b}x.txt",
            "c\\u{1b}[2Jlaude",
        ] {
            assert!(all.contains(escaped), "{escaped}: {all}");
        }
        assert!(agent.contains(&"entry\t01M6ZGE4KTBYYH07AS2KVMSCAF\tdue\t-\t0".to_owned()));
        assert!(
            lines(&dry)
                .iter()
                .any(|row| row.contains('\u{1b}') && row.starts_with("kinds:"))
        );
    }

    #[test]
    fn an_entry_line_is_five_fields_by_tabs() {
        let parent = Id::from_bytes([1; 16]);
        let notes = Id::from_bytes([2; 16]);
        for (state, text) in [
            (State::Due, "due"),
            (State::Covered, "covered"),
            (State::PassedOver, "passed over"),
            (State::LabelsNotCurrent, "left out: labels not current"),
            (State::NoInstruction, "left out: no instruction"),
            (
                State::BelongsToAnother,
                "left out: belongs to another entry",
            ),
            (State::NotNamed, "left out: not named by derive.in"),
            (State::LeftOut, "left out: derive.not_in"),
        ] {
            let line = EntryRow::of(
                state,
                &Noted {
                    entry: parent,
                    note_entry: Some(notes),
                    notes: 12,
                },
            )
            .line();
            assert_eq!(line, format!("entry\t{parent}\t{text}\t{notes}\t12"));
            assert_eq!(line.split('\t').count(), 5);
        }
        assert_eq!(
            EntryRow::of(
                State::Covered,
                &Noted {
                    entry: parent,
                    note_entry: None,
                    notes: 0
                }
            )
            .line(),
            format!("entry\t{parent}\tcovered\t-\t0")
        );
    }

    #[test]
    fn a_cut_answer_of_the_tool_names_the_window() {
        let cut = Cause::new(What::Cut);
        assert_eq!(
            what(&cut, true),
            "the answer was cut at derive.answer_tokens; raise it or lower derive.window"
        );
        assert_eq!(
            what(&cut, false),
            "the answer was cut by the tool; lower derive.window"
        );
    }

    #[test]
    fn a_cut_summary_says_which_key_to_lower() {
        let cut = Cause::new(What::Cut);
        assert_eq!(
            summary_what(&cut, true),
            "the answer was cut at derive.answer_tokens; raise it or lower derive.summary.window"
        );
        assert_eq!(
            summary_what(&cut, false),
            "the answer was cut by the tool; lower derive.summary.window"
        );
        let other = Cause::new(What::Timeout);
        assert_eq!(summary_what(&other, true), what(&other, true));
        assert_eq!(summary_what(&other, false), what(&other, false));
    }

    #[test]
    fn a_lost_login_and_a_spent_plan_of_the_tool_have_their_own_words() {
        let unauthorized = Cause::new(What::Unauthorized);
        assert_eq!(
            what(&unauthorized, false),
            "the tool is not logged in, or its login is no longer taken"
        );
        assert_eq!(what(&unauthorized, true), "it does not take the key");
        let coded = Cause {
            status: Some(1),
            code: Some("401".to_owned()),
            ..Cause::new(What::Unauthorized)
        };
        assert_eq!(
            what(&coded, false),
            "the tool is not logged in, or its login is no longer taken (exit 1 401)"
        );
        let billing = Cause::new(What::Billing);
        assert_eq!(
            what(&billing, false),
            "the plan's usage limit is reached, or the account has no credit"
        );
        assert_eq!(
            what(&billing, true),
            "the account has no credit or reached a spend limit"
        );
        assert_eq!(
            stopped(&unauthorized, false, Some("x")),
            "the tool is not logged in, or its login is no longer taken"
        );
        assert_eq!(
            why_after(&Ended::Stopped(unauthorized, Which::Writer), Some("x")),
            Some("x".to_owned())
        );
    }

    #[test]
    fn why_a_call_gave_no_answer_is_said_after_the_runs_own_lines() {
        let not_started = Cause::new(What::NotStarted);
        let ended = Ended::Stopped(not_started.clone(), Which::Writer);
        assert_eq!(
            stopped(&not_started, false, Some("the work folder is not empty")),
            "its program could not be started: the work folder is not empty"
        );
        assert_eq!(
            stopped(&not_started, false, None),
            "its program could not be started"
        );
        assert_eq!(
            why_after(&ended, Some("the work folder is not empty")),
            None
        );
        assert_eq!(
            why_after(
                &Ended::Failures(Which::Writer),
                Some("a reply lacks num_turns")
            ),
            Some("a reply lacks num_turns".to_owned())
        );
        assert_eq!(why_after(&Ended::Failures(Which::Writer), None), None);
    }

    #[test]
    fn the_dry_runs_tags_line_has_its_two_forms_its_instruction_and_its_model() {
        use super::{TagsDry, tags_line};
        let mut tags = TagsDry {
            due: 37,
            calls: 16,
            tokens: 17212,
            pick: 5,
            instruction: Some((Origin::Shipped, "a5d31572b3105b1b".to_owned())),
            ..TagsDry::default()
        };
        assert_eq!(
            tags_line(&tags),
            "tags: 37 entries due; this run 16 calls, 17212 tokens of notes to send; 5 tags to pick from; instruction (built in, a5d31572b3105b1b)"
        );
        tags.instruction = Some((
            Origin::File(PathBuf::from("/home/me/notes/tags.txt")),
            "4c1a70b9e2d355f0".to_owned(),
        ));
        tags.model = Some("claude-haiku-5-5".to_owned());
        assert_eq!(
            tags_line(&tags),
            "tags: 37 entries due; this run 16 calls, 17212 tokens of notes to send; 5 tags to pick from; instruction (/home/me/notes/tags.txt, 4c1a70b9e2d355f0); model claude-haiku-5-5"
        );
        assert_eq!(
            tags_line(&TagsDry::default()),
            "tags: none to pick from: derive.tags.pick is empty"
        );
    }

    #[test]
    fn a_refs_tags_line_is_four_fields_by_tabs() {
        use super::{TagsRow, tags_state};
        use bilbo_derive::plan::TagsState;
        let entry = Id::from_bytes([1; 16]);
        for (state, entry_state, words) in [
            (Some(TagsState::Due), State::Due, "due"),
            (Some(TagsState::Asked), State::Covered, "asked"),
            (Some(TagsState::PassedOver), State::Covered, "passed over"),
            (
                Some(TagsState::NotComplete),
                State::Covered,
                "not due: notes not complete",
            ),
            (Some(TagsState::NoNote), State::Covered, "not due: no note"),
            (None, State::LeftOut, "not due: left out: derive.not_in"),
            (None, State::StillGrowing, "not due: still growing"),
        ] {
            assert_eq!(tags_state(state, entry_state), words);
        }
        assert_eq!(
            TagsRow {
                entry,
                state: "due".to_owned(),
                held: vec!["a".to_owned(), "b".to_owned()]
            }
            .line(),
            format!("tags\t{entry}\tdue\ta,b")
        );
        assert_eq!(
            TagsRow {
                entry,
                state: "asked".to_owned(),
                held: Vec::new()
            }
            .line(),
            format!("tags\t{entry}\tasked\t-")
        );
        assert_eq!(
            TagsRow {
                entry,
                state: super::NONE_TO_PICK.to_owned(),
                held: vec!["garden".to_owned()]
            }
            .line(),
            format!("tags\t{entry}\tnot due: none to pick from\tgarden")
        );
    }

    #[test]
    fn each_state_of_a_summary_has_its_words() {
        use super::summary_state;
        use bilbo_derive::plan::SummaryState;
        for (state, words) in [
            (SummaryState::Due, "due"),
            (SummaryState::Written, "written"),
            (SummaryState::PassedOver, "passed over"),
            (SummaryState::NotComplete, "not due: notes not complete"),
            (SummaryState::NoNote, "not due: no note"),
            (SummaryState::Short, "not due: short"),
            (SummaryState::NoReader, "not due: no reader reads its kind"),
            (SummaryState::Forgotten, "not due: forgotten"),
            (
                SummaryState::Out(State::LabelsNotCurrent),
                "not due: left out: labels not current",
            ),
            (
                SummaryState::Out(State::BelongsToAnother),
                "not due: left out: belongs to another entry",
            ),
            (
                SummaryState::Out(State::NotNamed),
                "not due: left out: not named by derive.in",
            ),
            (
                SummaryState::Out(State::LeftOut),
                "not due: left out: derive.not_in",
            ),
            (
                SummaryState::Out(State::StillGrowing),
                "not due: still growing",
            ),
        ] {
            assert_eq!(summary_state(state), words);
        }
    }

    #[test]
    fn the_summaries_line_counts_what_is_due_and_names_the_instruction() {
        use super::{SummariesDry, SummaryRow, summaries_line};
        let mut summaries = SummariesDry {
            due: 731,
            calls: 6,
            tokens: 14210,
            instruction: (Origin::Shipped, "7fdf9f0d93f443e3".to_owned()),
            rows: Vec::new(),
        };
        assert_eq!(
            summaries_line(&summaries),
            "summaries: 731 entries due; this run 6 calls, 14210 tokens to send; instruction (built in, 7fdf9f0d93f443e3)"
        );
        summaries.instruction = (
            Origin::File(PathBuf::from("/home/me/notes/summary.txt")),
            "4c1a70b9e2d355f0".to_owned(),
        );
        assert_eq!(
            summaries_line(&summaries),
            "summaries: 731 entries due; this run 6 calls, 14210 tokens to send; instruction (/home/me/notes/summary.txt, 4c1a70b9e2d355f0)"
        );
        let entry = Id::from_bytes([1; 16]);
        assert_eq!(
            SummaryRow {
                entry,
                state: "due".to_owned()
            }
            .line(),
            format!("summary\t{entry}\tdue")
        );
    }

    #[test]
    fn the_dry_run_counts_by_the_scope_when_derive_all_is_set() {
        let mut dry = Dry {
            named: 3,
            left_out: 1,
            limit: 20,
            ..Dry::default()
        };
        assert_eq!(
            lines(&dry)[1],
            "named: 3 entries by derive.in, 1 of them left out by derive.not_in"
        );
        dry.by_scope = true;
        assert_eq!(
            lines(&dry)[1],
            "named: 3 entries by derive.all and derive.in, 1 of them left out by derive.not_in"
        );
    }

    #[test]
    fn the_summarys_lines_follow_the_tags_and_are_absent_with_none() {
        use super::{SummariesDry, SummaryRow, TagsDry};
        let summaries = SummariesDry {
            due: 1,
            calls: 1,
            tokens: 0,
            instruction: (Origin::Shipped, "7fdf9f0d93f443e3".to_owned()),
            rows: vec![SummaryRow {
                entry: Id::from_bytes([3; 16]),
                state: "due".to_owned(),
            }],
        };
        let summary_line = format!("summary\t{}\tdue", Id::from_bytes([3; 16]));
        let entry_line = format!("entry\t{}\tcovered\t-\t0", Id::from_bytes([4; 16]));
        let tags_line = format!("tags\t{}\tasked\t-", Id::from_bytes([5; 16]));
        let mut dry = Dry {
            limit: 20,
            provider: vec!["provider: p".to_owned()],
            entry_rows: vec![EntryRow {
                entry: Id::from_bytes([4; 16]),
                state: "covered".to_owned(),
                holder: None,
                notes: 0,
            }],
            ..Dry::default()
        };
        let before = [
            "kinds: none",
            "named: 0 entries by derive.in, 0 of them left out by derive.not_in",
            "due: 0 entries",
            "this run: 0 calls for 0 entries, 0 tokens of records to send (derive.calls 20)",
            "provider: p",
            entry_line.as_str(),
        ];
        assert_eq!(lines(&dry), before);
        dry.summaries = Some(summaries.clone());
        let found = lines(&dry);
        let at = found
            .iter()
            .position(|line| line.starts_with("this run:"))
            .expect("the run's line");
        assert!(found[at + 1].starts_with("summaries: "));
        assert_eq!(
            found.last().map(String::as_str),
            Some(summary_line.as_str())
        );
        dry.tags = Some(TagsDry {
            pick: 1,
            rows: vec![super::TagsRow {
                entry: Id::from_bytes([5; 16]),
                state: "asked".to_owned(),
                held: Vec::new(),
            }],
            ..TagsDry::default()
        });
        let both = lines(&dry);
        let tags_at = both
            .iter()
            .position(|line| line.starts_with("tags: "))
            .expect("the tags' line");
        assert!(both[tags_at + 1].starts_with("summaries: "));
        let tail: Vec<&str> = both.iter().rev().take(2).map(String::as_str).collect();
        assert_eq!(tail, [summary_line.as_str(), tags_line.as_str()]);
        dry.summaries = None;
        dry.tags = None;
        assert_eq!(lines(&dry), before);
    }
}
