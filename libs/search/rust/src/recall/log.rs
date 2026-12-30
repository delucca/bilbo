use std::fmt::Write;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bilbo_entries::read::refs::Locator;

use super::hit::Hit;
use crate::rank::Expanded;

pub trait QueryLog {
    /// The time since the run began, its wait for the store's lock included.
    fn elapsed(&self) -> Duration;
    fn append(&mut self, line: &str) -> std::io::Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Hits,
    Nothing,
    NoIndex,
    OtherManifest,
    Withheld,
    Failed,
}

impl Ended {
    fn word(self) -> &'static str {
        match self {
            Self::Hits => "hits",
            Self::Nothing => "nothing",
            Self::NoIndex => "no-index",
            Self::OtherManifest => "other-manifest",
            Self::Withheld => "withheld",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Record<'a> {
    pub at: SystemTime,
    pub ended: Ended,
    pub millis: u64,
    pub searched: u64,
    pub kinds: &'a [String],
    pub scope: &'a [String],
    pub named: Option<u64>,
    pub page: u64,
    pub hits: &'a [Hit],
    pub apart: &'a [Hit],
    pub expanded: &'a [Expanded],
    pub query: &'a str,
}

pub(crate) fn joined(items: impl Iterator<Item = String>) -> String {
    let joined: Vec<String> = items.collect();
    if joined.is_empty() {
        "-".to_owned()
    } else {
        joined.join(",")
    }
}

pub(crate) fn escaped(query: &str) -> String {
    let mut text = String::with_capacity(query.len());
    for c in query.chars() {
        match c {
            '\\' => text.push_str("\\\\"),
            '\t' => text.push_str("\\t"),
            '\n' => text.push_str("\\n"),
            '\r' => text.push_str("\\r"),
            c if c.is_control() => {
                let _ = write!(text, "\\u{{{:x}}}", u32::from(c));
            }
            c => text.push(c),
        }
    }
    text
}

fn value(value: &str) -> String {
    escaped(value).replace(',', "\\,")
}

fn shown(hit: &Hit) -> String {
    let locator = Locator {
        generation: None,
        records: Some(hit.found.extent.records),
    };
    let cut = if hit.cut { "!" } else { "" };
    format!("{}{locator}{cut}", hit.found.entry)
}

pub fn line(record: &Record<'_>) -> String {
    let seconds = record
        .at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |after| after.as_secs());
    format!(
        "q5\t{seconds}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
        record.ended.word(),
        record.millis,
        record.searched,
        joined(record.kinds.iter().cloned()),
        joined(record.scope.iter().map(|each| value(each))),
        record
            .named
            .map_or_else(|| "-".to_owned(), |named| named.to_string()),
        record.page,
        joined(record.hits.iter().chain(record.apart).map(shown)),
        joined(
            record
                .expanded
                .iter()
                .map(|each| format!("{}>{}", each.term, each.near.join("+")))
        ),
        escaped(record.query),
    )
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use bilbo_store::entries::{Generation, RecordRange};
    use bilbo_store::id::Id;

    use super::{Ended, Record, line};
    use crate::index::Extent;
    use crate::lookup::Found;
    use crate::rank::Expanded;
    use crate::recall::hit::Hit;

    const FIRST: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DB";
    const SECOND: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DC";

    fn hit(id: &str, first: u64, count: u64, cut: bool) -> Hit {
        Hit {
            found: Found {
                entry: Id::parse(id).expect("an id"),
                kind: "note".to_owned(),
                extent: Extent {
                    generation: Generation(1),
                    records: RecordRange { first, count },
                    part: None,
                    date: 0,
                },
                digest: 0,
            },
            preface: None,
            text: String::new(),
            cut,
            apart: false,
            headed: false,
            shared_short: false,
        }
    }

    fn record<'a>(
        ended: Ended,
        kinds: &'a [String],
        hits: &'a [Hit],
        query: &'a str,
    ) -> Record<'a> {
        Record {
            at: UNIX_EPOCH + Duration::from_secs(1_700_000_000),
            ended,
            millis: 42,
            searched: 7,
            kinds,
            scope: &[],
            named: None,
            page: 1,
            hits,
            apart: &[],
            expanded: &[],
            query,
        }
    }

    #[test]
    fn a_line_has_its_twelve_fields_in_order() {
        let kinds = ["markdown".to_owned(), "session".to_owned()];
        let hits = [hit(FIRST, 3, 1, false), hit(SECOND, 2, 5, true)];
        for (ended, word) in [
            (Ended::Hits, "hits"),
            (Ended::Nothing, "nothing"),
            (Ended::NoIndex, "no-index"),
            (Ended::OtherManifest, "other-manifest"),
            (Ended::Withheld, "withheld"),
            (Ended::Failed, "failed"),
        ] {
            assert_eq!(
                line(&record(ended, &kinds, &hits, "release checklist")),
                format!(
                    "q5\t1700000000\t{word}\t42\t7\tmarkdown,session\t-\t-\t1\t{FIRST}#r3,{SECOND}#r2-6!\t-\trelease checklist\n"
                )
            );
        }
        assert_eq!(
            line(&record(Ended::Nothing, &[], &[], "x")),
            "q5\t1700000000\tnothing\t42\t7\t-\t-\t-\t1\t-\t-\tx\n"
        );
        let scope = ["bilbo".to_owned(), "notes".to_owned()];
        let mut scoped = record(Ended::Hits, &kinds[..1], &hits[1..], "x");
        scoped.scope = &scope;
        scoped.named = Some(12);
        assert_eq!(
            line(&scoped),
            format!(
                "q5\t1700000000\thits\t42\t7\tmarkdown\tbilbo,notes\t12\t1\t{SECOND}#r2-6!\t-\tx\n"
            )
        );
        let mut nothing = record(Ended::Nothing, &[], &[], "x");
        nothing.scope = &scope[..1];
        nothing.named = Some(0);
        assert_eq!(
            line(&nothing),
            "q5\t1700000000\tnothing\t42\t7\t-\tbilbo\t0\t1\t-\t-\tx\n"
        );
        let mut failed = record(Ended::Failed, &[], &[], "x");
        failed.scope = &scope[..1];
        assert_eq!(
            line(&failed),
            "q5\t1700000000\tfailed\t42\t7\t-\tbilbo\t-\t1\t-\t-\tx\n"
        );
        let carot = Expanded {
            term: "carot".to_owned(),
            near: vec!["carrot".to_owned()],
        };
        let setin = Expanded {
            term: "setin".to_owned(),
            near: vec!["set".to_owned(), "setton".to_owned()],
        };
        let mut typos = record(Ended::Hits, &[], &hits[..1], "carot setin");
        let one = [carot.clone()];
        typos.expanded = &one;
        assert_eq!(
            line(&typos),
            format!(
                "q5\t1700000000\thits\t42\t7\t-\t-\t-\t1\t{FIRST}#r3\tcarot>carrot\tcarot setin\n"
            )
        );
        let two = [carot, setin];
        typos.expanded = &two;
        assert_eq!(
            line(&typos),
            format!(
                "q5\t1700000000\thits\t42\t7\t-\t-\t-\t1\t{FIRST}#r3\tcarot>carrot,setin>set+setton\tcarot setin\n"
            )
        );
    }

    #[test]
    fn the_hits_field_lists_the_main_hits_then_the_hits_apart() {
        let main = [hit(FIRST, 3, 1, false)];
        let apart = [hit(SECOND, 2, 5, true)];
        let mut both = record(Ended::Hits, &[], &main, "x");
        both.apart = &apart;
        assert_eq!(
            line(&both),
            format!("q5\t1700000000\thits\t42\t7\t-\t-\t-\t1\t{FIRST}#r3,{SECOND}#r2-6!\t-\tx\n")
        );
        let mut alone = record(Ended::Hits, &[], &[], "x");
        alone.apart = &apart;
        assert_eq!(
            line(&alone),
            format!("q5\t1700000000\thits\t42\t7\t-\t-\t-\t1\t{SECOND}#r2-6!\t-\tx\n")
        );
        assert_eq!(
            line(&record(Ended::Hits, &[], &main, "x")),
            format!("q5\t1700000000\thits\t42\t7\t-\t-\t-\t1\t{FIRST}#r3\t-\tx\n")
        );
    }

    #[test]
    fn an_in_value_cannot_end_the_line_or_add_a_field() {
        for (given, written) in [
            ("a\tb", "a\\tb"),
            ("a\nb", "a\\nb"),
            ("a,b", "a\\,b"),
            ("a\\b", "a\\\\b"),
            ("a\\,b", "a\\\\\\,b"),
        ] {
            let scope = [given.to_owned(), "z".to_owned()];
            let mut each = record(Ended::Hits, &[], &[], "x");
            each.scope = &scope;
            each.named = Some(1);
            let text = line(&each);
            assert_eq!(
                text,
                format!("q5\t1700000000\thits\t42\t7\t-\t{written},z\t1\t1\t-\t-\tx\n")
            );
            assert_eq!(text.matches('\n').count(), 1, "{given:?}");
            assert_eq!(text.split('\t').count(), 12, "{given:?}");
        }
    }

    #[test]
    fn a_query_cannot_end_the_line_or_add_a_field() {
        for (query, written) in [
            ("a\tb", "a\\tb"),
            ("a\nb", "a\\nb"),
            ("a\r\nb", "a\\r\\nb"),
            ("a\\b", "a\\\\b"),
            ("a\\nb", "a\\\\nb"),
            ("a\u{0}b", "a\\u{0}b"),
            ("a\u{1b}[31mb", "a\\u{1b}[31mb"),
            ("a\u{7f}b", "a\\u{7f}b"),
            ("a\u{85}b", "a\\u{85}b"),
            ("a\u{2028}b", "a\u{2028}b"),
            ("ação ünï", "ação ünï"),
        ] {
            let text = line(&record(Ended::Hits, &[], &[], query));
            assert_eq!(
                text,
                format!("q5\t1700000000\thits\t42\t7\t-\t-\t-\t1\t-\t-\t{written}\n")
            );
            assert_eq!(text.matches('\n').count(), 1, "{query:?}");
            assert_eq!(text.split('\t').count(), 12, "{query:?}");
        }
        let long = "word ".repeat(10_000);
        let text = line(&record(Ended::Hits, &[], &[], &long));
        assert!(text.ends_with(&format!("\t{long}\n")));
    }

    #[test]
    fn a_time_before_1970_is_second_0() {
        let mut before = record(Ended::Nothing, &[], &[], "x");
        before.at = UNIX_EPOCH - Duration::from_secs(5);
        assert!(line(&before).starts_with("q5\t0\t"));
        before.at = UNIX_EPOCH;
        assert!(line(&before).starts_with("q5\t0\t"));
    }

    #[test]
    fn a_line_is_q5_with_the_page_before_the_hits() {
        let hits = [hit(FIRST, 3, 1, false)];
        for page in [1, 3] {
            let mut paged = record(Ended::Hits, &[], &hits, "x");
            paged.page = page;
            let text = line(&paged);
            let fields: Vec<&str> = text.trim_end_matches('\n').split('\t').collect();
            assert_eq!(fields.len(), 12, "{text:?}");
            assert_eq!(fields[0], "q5");
            assert_eq!(fields[8], page.to_string());
            assert_eq!(fields[9], format!("{FIRST}#r3"));
            assert_eq!(fields[11], "x");
        }
    }
}
