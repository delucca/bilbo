//! A line of the file, and what refuses one. No reason quotes anything the file holds.

use std::collections::HashSet;
use std::time::SystemTime;

use bilbo_store::entries::Mark;
use bilbo_store::id::Id;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::kind::Refusal;

type Fields = Map<String, Value>;

const VERSION: u64 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub source: String,
    pub chat: String,
    pub name: String,
    pub part: Option<String>,
}

impl Header {
    /// Made of the identity alone, so that `forget` holds whatever the file says later. The recipe
    /// is a format: a change of it brings every forgotten entry back. The 48 bits of a mint time
    /// stay zero, so these ids sort before every minted one.
    pub fn id(&self) -> Id {
        let identity = json!(["conversation", self.source, self.chat, self.part]).to_string();
        let hash = Mark::of(identity.as_bytes()).hash;
        Id::from_bytes((hash & ((1 << 80) - 1)).to_be_bytes())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Time {
    pub instant: SystemTime,
    /// The day and minute as the exporter wrote them, `2026-12-03 14:05`.
    pub written: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    pub at: Time,
    pub from: String,
    pub text: Option<String>,
    pub reply_to: Option<String>,
    pub attachments: Vec<String>,
    pub deleted: bool,
}

fn object(line: &[u8]) -> Result<Fields, String> {
    let text = std::str::from_utf8(line).map_err(|_| "not UTF-8".to_owned())?;
    match serde_json::from_str(text) {
        Ok(Value::Object(fields)) => Ok(fields),
        _ => Err("not a JSON object".to_owned()),
    }
}

fn string<'f>(fields: &'f Fields, field: &str) -> Result<Option<&'f str>, String> {
    match fields.get(field) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("{field} is not a string")),
    }
}

fn required<'f>(fields: &'f Fields, field: &str) -> Result<&'f str, String> {
    match string(fields, field)? {
        None => Err(format!("{field} is missing")),
        Some("") => Err(format!("{field} is empty")),
        Some(text) => Ok(text),
    }
}

fn short(text: &str, allowed: fn(u8) -> bool) -> bool {
    (1..=32).contains(&text.len()) && text.bytes().all(allowed)
}

pub fn header(line: &[u8]) -> Result<Header, String> {
    let fields = object(line)?;
    // Judged first: a later version may have changed every other field.
    match fields.get("bilbo_conversation") {
        None => return Err("bilbo_conversation is missing".to_owned()),
        Some(version) => match version.as_u64() {
            Some(VERSION) => {}
            Some(later) if later > VERSION => {
                return Err(format!(
                    "bilbo_conversation is newer than this bilbo, which reads version {VERSION}"
                ));
            }
            _ => return Err(format!("bilbo_conversation is not the number {VERSION}")),
        },
    }
    let source = required(&fields, "source")?;
    if !short(source, |byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
    }) {
        return Err("source is not 1 to 32 of a-z, 0-9 and -".to_owned());
    }
    let chat = required(&fields, "id")?;
    let name = required(&fields, "name")?;
    let part = string(&fields, "part")?;
    if part.is_some_and(|part| {
        !short(part, |byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
        })
    }) {
        return Err("part is not 1 to 32 of letters, digits, '.', '_' and '-'".to_owned());
    }
    Ok(Header {
        source: source.to_owned(),
        chat: chat.to_owned(),
        name: name.to_owned(),
        part: part.map(str::to_owned),
    })
}

/// The zone is required: a time without one would be read as UTC.
fn time(text: &str) -> Result<Time, String> {
    let Ok(parsed) = OffsetDateTime::parse(text, &Rfc3339) else {
        return Err(
            if OffsetDateTime::parse(&format!("{text}Z"), &Rfc3339).is_ok() {
                "at has no zone".to_owned()
            } else {
                "at is not a time such as 2026-12-03T14:05:12-03:00".to_owned()
            },
        );
    };
    let day = text.get(..10).unwrap_or_default();
    let minute = text.get(11..16).unwrap_or_default();
    Ok(Time {
        instant: parsed.into(),
        written: format!("{day} {minute}"),
    })
}

fn attachments(fields: &Fields) -> Result<Vec<String>, String> {
    let wrong = || "attachments is not a list of strings".to_owned();
    match fields.get("attachments") {
        None => Ok(Vec::new()),
        Some(Value::Array(names)) => names
            .iter()
            .map(|name| name.as_str().map(str::to_owned).ok_or_else(wrong))
            .collect(),
        Some(_) => Err(wrong()),
    }
}

pub fn message(line: &[u8]) -> Result<Message, String> {
    let fields = object(line)?;
    let id = required(&fields, "id")?;
    let at = time(required(&fields, "at")?)?;
    let from = required(&fields, "from")?;
    let text = string(&fields, "text")?;
    let reply_to = string(&fields, "reply_to")?;
    let attachments = attachments(&fields)?;
    let deleted = match fields.get("deleted") {
        None => false,
        Some(Value::Bool(deleted)) => *deleted,
        Some(_) => return Err("deleted is not true or false".to_owned()),
    };
    Ok(Message {
        id: id.to_owned(),
        at,
        from: from.to_owned(),
        text: text.map(str::to_owned),
        reply_to: reply_to.map(str::to_owned),
        attachments,
        deleted,
    })
}

/// A record a line, the header's first. A file with no complete header is refused, so that no
/// entry is ever made whose identity is not known.
pub fn split(bytes: &[u8]) -> Result<Vec<usize>, Refusal> {
    let complete = bytes
        .split_inclusive(|&byte| byte == b'\n')
        .take_while(|line| line.ends_with(b"\n"));
    let mut ends = Vec::new();
    let mut ids = HashSet::new();
    let mut end = 0;
    for (line, number) in complete.zip(1u64..) {
        let refused = |reason: String| Refusal(format!("line {number}: {reason}"));
        if number == 1 {
            header(line).map_err(refused)?;
        } else if !ids.insert(message(line).map_err(refused)?.id) {
            return Err(refused("id stands on an earlier line too".to_owned()));
        }
        end += line.len();
        ends.push(end);
    }
    if ends.is_empty() {
        return Err(Refusal("line 1: no complete header line".to_owned()));
    }
    Ok(ends)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use bilbo_store::id::Id;

    use super::{Header, Message, Time, header, message, split, time};
    use crate::kind::Refusal;

    const HEADER: &str =
        r#"{"bilbo_conversation":1,"source":"whatsapp","id":"g-1","name":"Secretname"}"#;
    const MESSAGE: &str =
        r#"{"id":"m1","at":"2026-12-03T14:05:12-03:00","from":"Secretfrom","text":"Secrettext"}"#;

    fn file(lines: &[&str]) -> Vec<u8> {
        lines
            .iter()
            .flat_map(|line| [*line, "\n"])
            .collect::<String>()
            .into_bytes()
    }

    fn refusal(bytes: &[u8]) -> String {
        match split(bytes) {
            Err(Refusal(reason)) => reason,
            Ok(ends) => panic!("taken: {ends:?} of {}", String::from_utf8_lossy(bytes)),
        }
    }

    fn with_header(field: &str, value: &str) -> String {
        let mut fields = serde_json::from_str::<serde_json::Value>(HEADER).expect("json");
        replace(&mut fields, field, value)
    }

    fn with_message(field: &str, value: &str) -> String {
        let mut fields = serde_json::from_str::<serde_json::Value>(MESSAGE).expect("json");
        replace(&mut fields, field, value)
    }

    /// An empty value takes the field out.
    fn replace(fields: &mut serde_json::Value, field: &str, value: &str) -> String {
        let object = fields.as_object_mut().expect("an object");
        if value.is_empty() {
            object.remove(field);
        } else {
            object.insert(
                field.to_owned(),
                serde_json::from_str(value).expect("a value"),
            );
        }
        fields.to_string()
    }

    #[test]
    fn each_header_that_is_refused_says_its_line_and_field_and_nothing_of_the_file() {
        let source = "line 1: source is not 1 to 32 of a-z, 0-9 and -";
        let part = "line 1: part is not 1 to 32 of letters, digits, '.', '_' and '-'";
        let newer = "line 1: bilbo_conversation is newer than this bilbo, which reads version 1";
        let not_one = "line 1: bilbo_conversation is not the number 1";
        let long = format!("\"{}\"", "a".repeat(33));
        for (field, value, reason) in [
            (
                "bilbo_conversation",
                "",
                "line 1: bilbo_conversation is missing",
            ),
            ("bilbo_conversation", "2", newer),
            ("bilbo_conversation", "31337", newer),
            ("bilbo_conversation", "0", not_one),
            ("bilbo_conversation", "1.0", not_one),
            ("bilbo_conversation", "-1", not_one),
            ("bilbo_conversation", "\"1\"", not_one),
            ("bilbo_conversation", "null", not_one),
            ("source", "", "line 1: source is missing"),
            ("source", "\"\"", "line 1: source is empty"),
            ("source", "null", "line 1: source is not a string"),
            ("source", "7", "line 1: source is not a string"),
            ("source", "\"Secret\"", source),
            ("source", "\"a b\"", source),
            ("source", "\"a_b\"", source),
            ("source", "\"é\"", source),
            ("source", &long, source),
            ("id", "", "line 1: id is missing"),
            ("id", "\"\"", "line 1: id is empty"),
            ("id", "1", "line 1: id is not a string"),
            ("name", "", "line 1: name is missing"),
            ("name", "\"\"", "line 1: name is empty"),
            ("name", "[\"Secretname\"]", "line 1: name is not a string"),
            ("part", "\"\"", part),
            ("part", "\"Secret/part\"", part),
            ("part", "\"é\"", part),
            ("part", &long, part),
            ("part", "null", "line 1: part is not a string"),
            ("part", "2026", "line 1: part is not a string"),
        ] {
            let line = with_header(field, value);
            assert_eq!(refusal(&file(&[&line])), reason, "{line}");
        }
    }

    #[test]
    fn each_message_that_is_refused_says_its_line_and_field_and_nothing_of_the_file() {
        let not_a_time = "line 3: at is not a time such as 2026-12-03T14:05:12-03:00";
        let list = "line 3: attachments is not a list of strings";
        for (field, value, reason) in [
            ("id", "", "line 3: id is missing"),
            ("id", "\"\"", "line 3: id is empty"),
            ("id", "4", "line 3: id is not a string"),
            ("id", "null", "line 3: id is not a string"),
            ("at", "", "line 3: at is missing"),
            ("at", "\"\"", "line 3: at is empty"),
            ("at", "1764770000", "line 3: at is not a string"),
            ("at", "\"Secretat\"", not_a_time),
            ("at", "\"2026-12-03\"", not_a_time),
            ("at", "\"2026-13-03T14:05:12Z\"", not_a_time),
            ("at", "\"2026-02-30T14:05:12Z\"", not_a_time),
            ("at", "\"2026-12-03T14:05Z\"", not_a_time),
            ("at", "\"2026-12-03T14:05:12-0300\"", not_a_time),
            ("at", "\"2026-12-03T14:05:12 -03:00\"", not_a_time),
            ("at", "\"2026-12-03T14:05:12\"", "line 3: at has no zone"),
            (
                "at",
                "\"2026-12-03T14:05:12.250\"",
                "line 3: at has no zone",
            ),
            ("from", "", "line 3: from is missing"),
            ("from", "\"\"", "line 3: from is empty"),
            ("from", "false", "line 3: from is not a string"),
            ("text", "null", "line 3: text is not a string"),
            ("text", "[\"Secrettext\"]", "line 3: text is not a string"),
            ("reply_to", "1", "line 3: reply_to is not a string"),
            ("reply_to", "null", "line 3: reply_to is not a string"),
            ("attachments", "\"a.pdf\"", list),
            ("attachments", "[1]", list),
            ("attachments", "[\"a.pdf\",null]", list),
            ("attachments", "null", list),
            (
                "deleted",
                "\"true\"",
                "line 3: deleted is not true or false",
            ),
            ("deleted", "null", "line 3: deleted is not true or false"),
            ("deleted", "1", "line 3: deleted is not true or false"),
        ] {
            let line = with_message(field, value);
            let first = with_message("id", "\"m0\"");
            assert_eq!(refusal(&file(&[HEADER, &first, &line])), reason, "{line}");
        }
    }

    #[test]
    fn a_line_that_is_no_json_object_or_no_utf8_refuses_the_file() {
        let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
        let nested = format!("{{\"id\":{deep}}}");
        for line in [
            "",
            "   ",
            "Secretline",
            "[]",
            "\"text\"",
            "4",
            "null",
            "{\"id\":",
            "{} {}",
            "{\"id\":\"\\ud800\"}",
            &deep,
            &nested,
        ] {
            assert_eq!(
                refusal(&file(&[HEADER, line])),
                "line 2: not a JSON object",
                "{line:.60}"
            );
            assert_eq!(refusal(&file(&[line])), "line 1: not a JSON object");
        }
        let marked = format!("\u{feff}{HEADER}");
        assert_eq!(refusal(&file(&[&marked])), "line 1: not a JSON object");
        let mut bytes = file(&[HEADER, MESSAGE]);
        bytes.extend_from_slice(b"{\"id\":\"\xff\"}\n");
        assert_eq!(refusal(&bytes), "line 3: not UTF-8");
        assert_eq!(refusal(b"\xff\n"), "line 1: not UTF-8");
    }

    #[test]
    fn a_file_with_no_complete_header_is_refused() {
        let half = &HEADER.as_bytes()[..30];
        for bytes in [b"".as_slice(), half, HEADER.as_bytes()] {
            assert_eq!(refusal(bytes), "line 1: no complete header line");
        }
        assert_eq!(refusal(b"\n"), "line 1: not a JSON object");
        assert_eq!(
            refusal(&file(&[MESSAGE])),
            "line 1: bilbo_conversation is missing"
        );
    }

    #[test]
    fn an_id_that_stands_twice_refuses_the_file() {
        let edited = with_message("text", "\"Secretedit\"");
        assert_eq!(
            refusal(&file(&[HEADER, MESSAGE, &edited])),
            "line 3: id stands on an earlier line too"
        );
        let deleted = with_message("deleted", "true");
        assert_eq!(
            refusal(&file(&[HEADER, &deleted, MESSAGE])),
            "line 3: id stands on an earlier line too"
        );
    }

    #[test]
    fn what_the_format_leaves_open_is_taken_a_record_a_line() {
        let header = with_header("part", "\"2026-12.a_B\"");
        let unknown_header = with_header("exported_by", "{\"any\":[null]}");
        let header_of_32 = with_header("source", &format!("\"{}\"", "a0-".repeat(10) + "zz"));
        let spaced = with_header("name", "\" \"");
        let bare = r#"{"id":"b","at":"2026-12-03T14:05:12Z","from":"A"}"#;
        let unknown = with_message("reactions", "[\"+1\"]");
        let empty = with_message("text", "\"\"");
        let nothing = with_message("attachments", "[]");
        let undeleted = with_message("deleted", "false");
        let lost = with_message("reply_to", "\"\"");
        let crlf = format!("{MESSAGE}\r");
        for lines in [
            vec![header.as_str()],
            vec![unknown_header.as_str()],
            vec![header_of_32.as_str()],
            vec![spaced.as_str()],
            vec![HEADER, bare],
            vec![HEADER, &unknown],
            vec![HEADER, &empty],
            vec![HEADER, &nothing],
            vec![HEADER, &undeleted],
            vec![HEADER, &lost],
            vec![HEADER, &crlf],
        ] {
            let bytes = file(&lines);
            let ends = split(&bytes).unwrap_or_else(|refused| panic!("{refused}: {lines:?}"));
            assert_eq!(ends.len(), lines.len(), "{lines:?}");
            assert_eq!(ends.last(), Some(&bytes.len()));
        }
    }

    #[test]
    fn an_unfinished_last_line_is_no_record_and_is_not_looked_at() {
        let whole = file(&[HEADER, MESSAGE]);
        for unfinished in ["{\"id\":\"m2\",", "Secretgarbage", MESSAGE] {
            let mut bytes = whole.clone();
            bytes.extend_from_slice(unfinished.as_bytes());
            assert_eq!(
                split(&bytes),
                Ok(vec![HEADER.len() + 1, whole.len()]),
                "{unfinished}"
            );
        }
    }

    #[test]
    fn a_good_line_is_read_field_by_field() {
        assert_eq!(
            header(HEADER.as_bytes()),
            Ok(Header {
                source: "whatsapp".to_owned(),
                chat: "g-1".to_owned(),
                name: "Secretname".to_owned(),
                part: None,
            })
        );
        let line = r#"{"id":"m2","at":"2026-12-03T14:07:40-03:00","from":"Rui","text":"t","reply_to":"m1","attachments":["a","b"],"deleted":true}"#;
        assert_eq!(
            message(line.as_bytes()),
            Ok(Message {
                id: "m2".to_owned(),
                at: Time {
                    instant: at(1_796_317_660, 0),
                    written: "2026-12-03 14:07".to_owned(),
                },
                from: "Rui".to_owned(),
                text: Some("t".to_owned()),
                reply_to: Some("m1".to_owned()),
                attachments: vec!["a".to_owned(), "b".to_owned()],
                deleted: true,
            })
        );
    }

    fn at(seconds: u64, nanos: u32) -> SystemTime {
        UNIX_EPOCH + Duration::new(seconds, nanos)
    }

    #[test]
    fn a_time_is_its_instant_and_the_day_and_minute_as_written() {
        // 2026-12-03T17:05:12Z.
        let instant = at(1_796_317_512, 0);
        for (text, written, expected) in [
            ("2026-12-03T14:05:12-03:00", "2026-12-03 14:05", instant),
            ("2026-12-03T17:05:12Z", "2026-12-03 17:05", instant),
            ("2026-12-03T17:05:12+00:00", "2026-12-03 17:05", instant),
            ("2026-12-03T17:05:12-00:00", "2026-12-03 17:05", instant),
            ("2026-12-04T02:50:12+09:45", "2026-12-04 02:50", instant),
            (
                "2026-12-03T17:05:12.5Z",
                "2026-12-03 17:05",
                at(1_796_317_512, 500_000_000),
            ),
            (
                "2026-12-03T17:05:12.1234567891234Z",
                "2026-12-03 17:05",
                at(1_796_317_512, 123_456_789),
            ),
            // Taken besides the documented form: another separator and a small z.
            ("2026-12-03t17:05:12z", "2026-12-03 17:05", instant),
            ("2026-12-03 17:05:12Z", "2026-12-03 17:05", instant),
            ("2026-12-03_17:05:12Z", "2026-12-03 17:05", instant),
            ("2026-12-03\n17:05:12Z", "2026-12-03 17:05", instant),
            // And a leap second, at the end of a month alone.
            (
                "2026-12-31T23:59:60Z",
                "2026-12-31 23:59",
                at(1_798_761_599, 999_999_999),
            ),
        ] {
            assert_eq!(
                time(text),
                Ok(Time {
                    instant: expected,
                    written: written.to_owned(),
                }),
                "{text:?}"
            );
        }
        assert!(time("2026-12-03T23:59:60Z").is_err());
        assert!(time("2026-12-03T17:05:12+24:00").is_err());
        assert!(time("0000-01-01T00:00:00+23:00").is_ok());
        assert!(time("9999-12-31T23:59:59-23:00").is_ok());
    }

    fn identity(source: &str, chat: &str, part: Option<&str>) -> Id {
        Header {
            source: source.to_owned(),
            chat: chat.to_owned(),
            name: "any".to_owned(),
            part: part.map(str::to_owned),
        }
        .id()
    }

    /// The literal holds the recipe: a change of it brings every forgotten entry back.
    #[test]
    fn the_id_of_a_fixed_identity_never_changes() {
        let id = identity("whatsapp", "120363041234567890@g.us", Some("2026-12"));
        assert_eq!(id.to_string(), "0000000000N55CG8FCA4TKD3K1");
        assert_eq!(id.to_bytes()[..6], [0; 6]);
    }

    #[test]
    fn the_id_moves_with_the_identity_and_with_nothing_else() {
        let renamed = header(with_header("name", "\"Another\"").as_bytes()).expect("a header");
        let first = header(HEADER.as_bytes()).expect("a header");
        assert_eq!(renamed.id(), first.id());

        let mut ids = [
            identity("ab", "c", None),
            identity("a", "bc", None),
            identity("a", "c", None),
            identity("ab", "c", Some("d")),
            identity("ab", "cd", None),
            identity("ab", "c", Some("")),
            identity("ab", "c", Some("null")),
            identity("ab", "c\",\"d", None),
            identity("abc", "d", None),
        ]
        .to_vec();
        let all = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all);
    }
}
