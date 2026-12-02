use bilbo_entries::tag::{Carrier, Output};
use bilbo_store::labels::{By, Tagged};

use crate::console::message::line;
use crate::console::summary::Summary;
use crate::console::table::{Cell, Role, rows};
use crate::console::text::{count, group as group_digits};
use crate::console::theme::Mark;
use crate::console::view::View;

fn table(view: &View, table: &[Vec<Cell>]) -> String {
    rows(view, table)
        .into_iter()
        .map(|row| row + "\n")
        .collect()
}

struct Group<'a> {
    tag: String,
    kinds: Vec<&'a Tagged>,
    entries: u64,
}

fn grouped(items: &[Tagged]) -> Vec<Group<'_>> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < items.len() {
        let tag = &items[at].tag;
        let kinds: Vec<&Tagged> = items[at..]
            .iter()
            .take_while(|item| item.tag == *tag)
            .collect();
        at += kinds.len();
        found.push(Group {
            tag: tag.to_string(),
            entries: kinds.iter().map(|item| item.entries).sum(),
            kinds,
        });
    }
    found
}

pub fn tags(items: &[Tagged], view: &View) -> String {
    let groups = grouped(items);
    if view.human {
        let found: Vec<Vec<Cell>> = groups
            .iter()
            .map(|group| {
                let by_kind: Vec<String> = group
                    .kinds
                    .iter()
                    .map(|item| format!("{} {}", item.kind, group_digits(item.entries)))
                    .collect();
                vec![
                    Cell::new(Role::Name, group.tag.clone()),
                    Cell::count(group.entries, "entry", "entries"),
                    Cell::new(Role::Meta, by_kind.join(", ")),
                ]
            })
            .collect();
        return table(view, &found);
    }
    groups
        .iter()
        .map(|group| {
            let by_kind: Vec<String> = group
                .kinds
                .iter()
                .map(|item| format!("{} {}", line(view, &item.kind), item.entries))
                .collect();
            format!(
                "{}\t{} entries\t{}\n",
                group.tag,
                group.entries,
                by_kind.join(", ")
            )
        })
        .collect()
}

fn by_word(by: By) -> &'static str {
    match by {
        By::Person => "person",
        By::Model => "model",
    }
}

fn capture_of(carrier: &Carrier, shown: impl Fn(&str) -> String) -> String {
    carrier
        .capture
        .as_ref()
        .map_or_else(|| "-".to_owned(), |label| shown(label.as_str()))
}

pub fn entries(carriers: &[Carrier], view: &View) -> String {
    if view.human {
        let found: Vec<Vec<Cell>> = carriers
            .iter()
            .map(|carrier| {
                vec![
                    Cell::new(Role::Name, carrier.id.to_string()),
                    Cell::new(Role::Plain, carrier.kind.clone()),
                    Cell::new(Role::Plain, capture_of(carrier, str::to_owned)),
                    Cell::new(Role::Meta, by_word(carrier.by)),
                ]
            })
            .collect();
        return table(view, &found);
    }
    carriers
        .iter()
        .map(|carrier| {
            format!(
                "{}\t{}\t{}\t{}\n",
                carrier.id,
                line(view, &carrier.kind),
                capture_of(carrier, |label| line(view, label)),
                by_word(carrier.by)
            )
        })
        .collect()
}

pub fn changed(output: &Output) -> String {
    format!(
        "changed {}, unchanged {}\n",
        output.changed, output.unchanged
    )
}

pub fn human(output: &Output, trouble: bool, view: &View) -> String {
    let (mark, clause) = if output.changed > 0 {
        (
            Mark::Done,
            format!(
                "changed the tags of {}",
                count(output.changed, "entry", "entries")
            ),
        )
    } else {
        (Mark::Same, "nothing changed".to_owned())
    };
    let mark = if trouble { Mark::Warning } else { mark };
    let message = Summary::new(mark, clause)
        .counts(&[(output.unchanged, "unchanged", "unchanged")])
        .message();
    let mut text = message.human_lines(view).join("\n");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use bilbo_entries::tag::Carrier;
    use bilbo_store::id::Id;
    use bilbo_store::labels::{By, CaptureLabel, Tag, Tagged};

    use super::{entries, human, tags};
    use crate::console::view::View;

    fn agent() -> View {
        View {
            human: false,
            paint: false,
            ..View::HUMAN
        }
    }

    fn tagged(name: &str, kind: &str, entries: u64) -> Tagged {
        Tagged {
            tag: Tag::new(name).expect("a tag"),
            kind: kind.to_owned(),
            entries,
        }
    }

    fn carrier(capture: Option<&str>, by: By) -> Carrier {
        Carrier {
            id: Id::parse("01JC5Q3V7XKM4P8R2T6W9YB0DB").expect("an id"),
            kind: "session".to_owned(),
            capture: capture.and_then(|text| CaptureLabel::new(text.to_owned())),
            by,
        }
    }

    #[test]
    fn the_tags_are_a_table_with_a_plural_by_number() {
        let items = [
            tagged("carpentry-docs", "markdown", 40),
            tagged("garden", "markdown", 4),
            tagged("garden", "session", 209),
            tagged("shed", "markdown", 1),
        ];
        let shown = tags(&items, &View::HUMAN);
        assert_eq!(
            shown,
            "\x1b[1mtag:carpentry-docs\x1b[22m   40 entries  \x1b[2mmarkdown 40\x1b[22m\n\
             \x1b[1mtag:garden\x1b[22m          213 entries  \x1b[2mmarkdown 4, session 209\x1b[22m\n\
             \x1b[1mtag:shed\x1b[22m              1 entry    \x1b[2mmarkdown 1\x1b[22m\n"
        );
        assert!(!shown.contains('\t') && !shown.contains("1 entries"));
        let plain = tags(&items, &View::PLAIN);
        assert!(plain.contains("tag:shed\t1 entries\tmarkdown 1\n"));
    }

    #[test]
    fn a_kinds_count_in_a_human_row_is_grouped_and_in_a_plain_row_is_not() {
        let items = [
            tagged("garden", "markdown", 1412),
            tagged("garden", "session", 2000),
        ];
        let human = tags(&items, &View::HUMAN);
        assert!(human.contains("markdown 1,412, session 2,000"), "{human:?}");
        assert!(human.contains("3,412 entries"), "{human:?}");
        assert_eq!(
            tags(&items, &View::PLAIN),
            "tag:garden\t3412 entries\tmarkdown 1412, session 2000\n"
        );
    }

    #[test]
    fn the_entries_of_a_tag_are_a_table() {
        let shown = entries(
            &[
                carrier(Some("file:/n/a.jsonl"), By::Model),
                carrier(None, By::Person),
            ],
            &View::HUMAN,
        );
        assert_eq!(
            shown,
            "\x1b[1m01JC5Q3V7XKM4P8R2T6W9YB0DB\x1b[22m  session  file:/n/a.jsonl  \x1b[2mmodel\x1b[22m\n\
             \x1b[1m01JC5Q3V7XKM4P8R2T6W9YB0DB\x1b[22m  session  -                \x1b[2mperson\x1b[22m\n"
        );
    }

    #[test]
    fn a_change_and_no_change_each_have_their_summary() {
        use bilbo_entries::tag::Output;
        let output = |changed, unchanged| Output {
            changed,
            unchanged,
            new: Vec::new(),
        };
        assert_eq!(
            human(&output(1, 0), false, &View::HUMAN),
            "\x1b[32m◆\x1b[39m  changed the tags of 1 entry\n"
        );
        assert_eq!(
            human(&output(0, 1), false, &View::HUMAN),
            "\x1b[2m◇\x1b[22m  nothing changed\n   \x1b[2m1 unchanged\x1b[22m\n"
        );
        assert_eq!(
            human(&output(2, 3), false, &View::HUMAN),
            "\x1b[32m◆\x1b[39m  changed the tags of 2 entries\n   \x1b[2m3 unchanged\x1b[22m\n"
        );
    }

    #[test]
    fn the_tags_are_one_row_a_tag_with_its_count_and_its_kinds() {
        let items = [
            tagged("garden", "markdown", 4),
            tagged("garden", "session", 209),
        ];
        assert_eq!(
            tags(&items, &View::PLAIN),
            "tag:garden\t213 entries\tmarkdown 4, session 209\n"
        );
    }

    #[test]
    fn an_entry_of_a_tag_is_four_fields_by_tabs() {
        assert_eq!(
            entries(
                &[
                    carrier(Some("file:/n/a.jsonl"), By::Model),
                    carrier(None, By::Person)
                ],
                &View::PLAIN
            ),
            "01JC5Q3V7XKM4P8R2T6W9YB0DB\tsession\tfile:/n/a.jsonl\tmodel\n\
             01JC5Q3V7XKM4P8R2T6W9YB0DB\tsession\t-\tperson\n"
        );
    }

    #[test]
    fn a_capture_label_with_a_tab_or_a_line_feed_stays_one_field_of_one_row() {
        let text = entries(
            &[carrier(Some("file:/n/a\tb\nc"), By::Person)],
            &View::PLAIN,
        );
        assert_eq!(text.lines().count(), 1);
        let fields: Vec<&str> = text.trim_end_matches('\n').split('\t').collect();
        assert_eq!(fields.len(), 4);
        assert_eq!(fields[2], "file:/n/a\\tb\\nc");
    }

    #[test]
    fn a_kind_is_escaped_in_both_listings_as_read_escapes_it() {
        let kind = "mark\tdown\nx";
        let listed = tags(&[tagged("garden", kind, 4)], &View::PLAIN);
        assert_eq!(listed, "tag:garden\t4 entries\tmark\\tdown\\nx 4\n");
        let mut one = carrier(Some("file:/n/a"), By::Person);
        one.kind = kind.to_owned();
        let row = entries(&[one], &View::PLAIN);
        assert_eq!(row.lines().count(), 1);
        assert_eq!(row.trim_end_matches('\n').split('\t').count(), 4);
        assert_eq!(
            row.trim_end_matches('\n').split('\t').nth(1),
            Some("mark\\tdown\\nx")
        );

        let bidi = "mark\u{202e}down";
        let shown = tags(&[tagged("garden", bidi, 4)], &agent());
        assert!(!shown.contains('\u{202e}'), "{shown:?}");
        assert!(shown.contains("mark\\u{202e}down"), "{shown:?}");
        let mut two = carrier(Some("file:/n/a"), By::Person);
        two.kind = bidi.to_owned();
        let shown = entries(&[two], &agent());
        assert!(!shown.contains('\u{202e}'), "{shown:?}");
        assert_eq!(shown.split('\t').nth(1), Some("mark\\u{202e}down"));
    }
}
