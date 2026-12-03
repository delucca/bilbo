use bilbo_entries::cite::draft::Mention;
use bilbo_entries::cite::{Detail, Outcome as Checked, Reason, Verdict};
use bilbo_store::id::Short;
use bilbo_store::segments::Holding;

use crate::console::message::{Message, NOTHING_KEPT, Piece, line};
use crate::console::summary::Summary;
use crate::console::table::{Cell, Role, rows as table};
use crate::console::text::count;
use crate::console::theme::Mark;
use crate::console::view::View;

pub struct Row {
    line: usize,
    verdict: &'static str,
    reference: String,
    detail: String,
}

pub struct Counts {
    checked: u64,
    ok: u64,
    elsewhere: u64,
    failed: u64,
}

fn detail(found: &Checked, holding: Holding) -> String {
    match &found.detail {
        Detail::Malformed => format!(
            "'{}' is not an entry id or its last {} characters",
            found.citation.entry,
            Short::LENGTH
        ),
        Detail::Entry(error) => {
            if found.lacks_an_entry() && holding == Holding::Nothing {
                format!("{error}: {NOTHING_KEPT}")
            } else {
                error.to_string()
            }
        }
        Detail::Locator { reason, place } => {
            let said = match reason {
                Reason::Anchor(malformed) => malformed.to_string(),
                Reason::Entry(error) => error.to_string(),
            };
            match place {
                Some(at) => format!("{said}; the quote is in {at}"),
                None => said,
            }
        }
        Detail::Short { words, least } => format!(
            "{}; quote at least {least}",
            count(*words as u64, "word", "words")
        ),
        Detail::Found(at) => at.to_string(),
        Detail::Elsewhere(at) => format!("the quote is in {at}"),
        Detail::Nearest(Some(run)) => format!("nearest: {} {}", run.locator, run.words),
        Detail::Nearest(None) => "the quote is not in the text".to_owned(),
    }
}

pub fn mention(mention: &Mention) -> Message {
    Message::escaped_of(
        Mark::Info,
        &[
            Piece::Words(&format!("line {}: no quote after ", mention.line)),
            Piece::Data(&format!("bilbo:{}", mention.entry)),
            Piece::Words("; it was not checked"),
        ],
    )
}

pub fn empty() -> Message {
    Message::nothing("nothing to check: the draft holds no citation")
}

pub fn rows(checked: &[Checked], holding: Holding) -> Vec<Row> {
    checked
        .iter()
        .map(|found| Row {
            line: found.citation.line,
            verdict: found.verdict().name(),
            reference: match &found.citation.anchor {
                Some(anchor) => format!("{}#{anchor}", found.citation.entry),
                None => found.citation.entry.clone(),
            },
            detail: detail(found, holding),
        })
        .collect()
}

pub fn counts(checked: &[Checked]) -> Counts {
    let of = |verdict: Verdict| {
        checked
            .iter()
            .filter(|found| found.verdict() == verdict)
            .count() as u64
    };
    let ok = of(Verdict::Ok);
    let elsewhere = of(Verdict::QuoteElsewhere);
    let total = checked.len() as u64;
    Counts {
        checked: total,
        ok,
        elsewhere,
        failed: total - ok - elsewhere,
    }
}

pub fn tabbed(rows: &[Row], counts: &Counts, view: &View) -> String {
    let mut text = String::new();
    for row in rows {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            row.line,
            row.verdict,
            line(view, &row.reference),
            line(view, &row.detail)
        ));
    }
    text.push_str(&format!(
        "checked {}, ok {}, elsewhere {}, failed {}\n",
        counts.checked, counts.ok, counts.elsewhere, counts.failed
    ));
    text
}

pub fn shown(rows: &[Row], counts: &Counts, trouble: bool, view: &View) -> String {
    if !view.human {
        return tabbed(rows, counts, view);
    }
    let cells: Vec<Vec<Cell>> = rows
        .iter()
        .map(|row| {
            vec![
                Cell::new(Role::Name, row.line.to_string()),
                Cell::new(Role::Plain, row.verdict),
                Cell::new(Role::Plain, row.reference.clone()),
                Cell::new(Role::Meta, row.detail.clone()),
            ]
        })
        .collect();
    let mut text: String = table(view, &cells)
        .into_iter()
        .map(|row| row + "\n")
        .collect();
    let mark = if trouble { Mark::Warning } else { Mark::Same };
    let summary = Summary::new(
        mark,
        format!("checked {}", count(counts.checked, "citation", "citations")),
    )
    .counts(&[
        (counts.ok, "ok", "ok"),
        (counts.elsewhere, "elsewhere", "elsewhere"),
        (counts.failed, "failed", "failed"),
    ])
    .message();
    text.push_str(&summary.human_lines(view).join("\n"));
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use bilbo_entries::cite::draft::Citation;
    use bilbo_entries::cite::{Detail, Nearest, Outcome as Checked, Reason};
    use bilbo_entries::read::Error;
    use bilbo_entries::read::refs::{Locator, Ref, Target};
    use bilbo_store::entries::{Generation, RecordRange};
    use bilbo_store::id::{Id, Short};
    use bilbo_store::labels::CaptureLabel;
    use bilbo_store::segments::Holding;

    use super::rows;

    const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DG";

    fn id() -> Id {
        Id::parse(ID).expect("an id")
    }

    fn at(first: u64, count: u64) -> Locator {
        Locator {
            generation: None,
            records: Some(RecordRange { first, count }),
        }
    }

    fn found(anchor: Option<&str>, detail: Detail) -> Checked {
        Checked {
            citation: Citation {
                entry: ID.to_owned(),
                anchor: anchor.map(str::to_owned),
                quote: "garden beds were turned and mulched".to_owned(),
                line: 1,
            },
            detail,
        }
    }

    fn said(found: &Checked) -> String {
        rows(std::slice::from_ref(found), Holding::Entry)
            .remove(0)
            .detail
    }

    fn anchor_error(anchor: &str) -> bilbo_entries::read::refs::Malformed {
        Ref::parse(&format!("{ID}#{anchor}")).expect_err("no locator")
    }

    const FORMS: &str = "use #r<a>, #r<a>-<b>, #g<n> or #g<n>:r<a>-<b>";

    #[test]
    fn each_outcome_has_its_verdict_and_its_detail() {
        let short = Short::LENGTH;
        let table: Vec<(Checked, &str, String)> = vec![
            (
                found(None, Detail::Found(at(10, 1))),
                "ok",
                "#r10".to_owned(),
            ),
            (
                found(None, Detail::Elsewhere(at(10, 2))),
                "quote_elsewhere",
                "the quote is in #r10-11".to_owned(),
            ),
            (
                found(
                    None,
                    Detail::Nearest(Some(Nearest {
                        locator: at(10, 1),
                        words: "a note with every kind".to_owned(),
                    })),
                ),
                "quote_missing",
                "nearest: #r10 a note with every kind".to_owned(),
            ),
            (
                found(None, Detail::Nearest(None)),
                "quote_missing",
                "the quote is not in the text".to_owned(),
            ),
            (
                found(None, Detail::Short { words: 1, least: 6 }),
                "too_short",
                "1 word; quote at least 6".to_owned(),
            ),
            (
                found(None, Detail::Short { words: 5, least: 6 }),
                "too_short",
                "5 words; quote at least 6".to_owned(),
            ),
            (
                found(None, Detail::Malformed),
                "id_missing",
                format!("'{ID}' is not an entry id or its last {short} characters"),
            ),
            (
                found(
                    None,
                    Detail::Entry(Rc::new(Error::NoEntry(Target::Entry(id())))),
                ),
                "id_missing",
                format!("no entry {ID}"),
            ),
            (
                found(
                    None,
                    Detail::Entry(Rc::new(Error::UnreadKind {
                        id: id(),
                        kind: "pdf".to_owned(),
                    })),
                ),
                "id_missing",
                format!("entry {ID} is of the kind pdf, which this bilbo cannot read"),
            ),
            (
                found(
                    Some("Garden > Watering"),
                    Detail::Locator {
                        reason: Reason::Anchor(anchor_error("Garden > Watering")),
                        place: Some(at(25, 2)),
                    },
                ),
                "locator_missing",
                format!("'#Garden > Watering' is not a locator: {FORMS}; the quote is in #r25-26"),
            ),
            (
                found(
                    Some("g9"),
                    Detail::Locator {
                        reason: Reason::Entry(Rc::new(Error::NoGeneration {
                            id: id(),
                            generation: Generation(9),
                        })),
                        place: None,
                    },
                ),
                "locator_missing",
                format!("entry {ID} has no generation 9"),
            ),
        ];
        for (outcome, verdict, detail) in table {
            let row = rows(std::slice::from_ref(&outcome), Holding::Entry).remove(0);
            assert_eq!(
                (row.verdict, row.detail.as_str()),
                (verdict, detail.as_str())
            );
        }
    }

    #[test]
    fn reads_sentences_are_written_by_reads_formatters() {
        let alike = |n: u8| Id::from_bytes([n; 16]);
        let label = CaptureLabel::new("file:/h/garden.md".to_owned());
        let entries: Vec<(Id, Option<CaptureLabel>)> = (1..=7)
            .map(|n| (alike(n), if n == 1 { label.clone() } else { None }))
            .collect();
        let ambiguous = Error::Ambiguous {
            given: "2T6W9YB0DE".to_owned(),
            entries,
            listed: 5,
        };
        let detail = said(&found(None, Detail::Entry(Rc::new(ambiguous))));
        let ids: Vec<String> = (1..=5).map(|n| alike(n).to_string()).collect();
        assert_eq!(
            detail,
            format!(
                "2T6W9YB0DE names 7 entries: {} (file:/h/garden.md), {}, {}, {}, {} and 2 more; give the id of one",
                ids[0], ids[1], ids[2], ids[3], ids[4]
            )
        );
        let past = |total, first| {
            said(&found(
                None,
                Detail::Locator {
                    reason: Reason::Entry(Rc::new(Error::OutOfRange {
                        id: id(),
                        total,
                        asked: RecordRange { first, count: 1 },
                    })),
                    place: None,
                },
            ))
        };
        assert_eq!(
            past(34, 35),
            format!("entry {ID} has 34 records: #r35 is outside it")
        );
        assert_eq!(
            past(1, 2),
            format!("entry {ID} has 1 records: #r2 is outside it")
        );
        let older = Locator {
            generation: Some(Generation(1)),
            records: Some(RecordRange {
                first: 10,
                count: 1,
            }),
        };
        assert_eq!(said(&found(None, Detail::Found(older))), "#g1:r10");
    }
}
