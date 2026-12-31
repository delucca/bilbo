use std::collections::HashMap;

use bilbo_store::entries::RecordRange;

use super::CAUTION;
use super::file::{self, Header, Message};
use crate::read::outline::shown;
use crate::reader::{MAX_ENTRY_LABEL_BYTES, Passage, Piece};

pub const LEAST_WIDTH: usize = 20;

#[derive(Debug, Clone, Copy)]
pub struct Widths {
    pub name: usize,
    pub quote: usize,
}

/// `Default_Ignorable_Code_Point` of Unicode 18.0.0, `DerivedCoreProperties.txt`, with adjacent
/// ranges joined: the characters that print nothing.
const IGNORABLE: &[(char, char)] = &[
    ('\u{ad}', '\u{ad}'),
    ('\u{34f}', '\u{34f}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{115f}', '\u{1160}'),
    ('\u{17b4}', '\u{17b5}'),
    ('\u{180b}', '\u{180f}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{202a}', '\u{202e}'),
    ('\u{2060}', '\u{206f}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{fe00}', '\u{fe0f}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{ffa0}', '\u{ffa0}'),
    ('\u{fff0}', '\u{fff8}'),
    ('\u{1bca0}', '\u{1bca3}'),
    ('\u{1d173}', '\u{1d17a}'),
    ('\u{e0000}', '\u{e0fff}'),
];

fn unseen(c: char) -> bool {
    ('\u{fff9}'..='\u{fffb}').contains(&c)
        || IGNORABLE
            .iter()
            .any(|&(first, last)| (first..=last).contains(&c))
}

fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push('\n');
            }
            '\n' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}' => out.push('\n'),
            '\t' => out.push(' '),
            c if c.is_control() || unseen(c) => {}
            c => out.push(c),
        }
    }
    out
}

fn blanks_joined(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut empty = 0;
    for line in clean(text).lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        empty = if words.is_empty() { empty + 1 } else { 0 };
        if empty < 2 {
            out.push_str(&words.join(" "));
            out.push('\n');
        }
    }
    out.trim().to_owned()
}

fn one_line(text: &str, width: usize) -> String {
    let words = clean(text).split_whitespace().collect::<Vec<_>>().join(" ");
    shown(&words, width)
}

/// Whole, whatever the widths are: `derive.not_in` and `recall --in` go by its words.
pub fn name_label(text: &str) -> String {
    let line = name(text, usize::MAX);
    line[..line.floor_char_boundary(MAX_ENTRY_LABEL_BYTES)].to_owned()
}

pub fn name(text: &str, width: usize) -> String {
    let line = one_line(text, width);
    if line.is_empty() {
        "(no name)".to_owned()
    } else {
        line
    }
}

fn quotable(text: &str) -> String {
    text.replace('"', "'")
}

pub fn mark(header: Option<&Header>, name_width: usize) -> String {
    match header {
        Some(header) => format!(
            "{CAUTION} From {}, \"{}\":",
            header.source,
            quotable(&name(&header.name, name_width))
        ),
        None => CAUTION.to_owned(),
    }
}

fn body(message: &Message, name_width: usize) -> Option<String> {
    if message.deleted {
        return None;
    }
    let mut body = blanks_joined(message.text.as_deref().unwrap_or_default());
    for attachment in &message.attachments {
        if !body.is_empty() {
            body.push(' ');
        }
        match one_line(attachment, name_width) {
            name if name.is_empty() => body.push_str("[attachment]"),
            name => {
                body.push_str("[attachment: ");
                body.push_str(&name);
                body.push(']');
            }
        }
    }
    (!body.is_empty()).then_some(body)
}

struct Quoted {
    from: String,
    words: String,
}

pub fn passages(records: &[&[u8]], widths: Widths) -> Vec<Passage> {
    let mut above: HashMap<String, Quoted> = HashMap::new();
    let mut day = String::new();
    let mut passages = Vec::new();
    for (record, number) in records.iter().zip(1u64..).skip(1) {
        let Ok(message) = file::message(record) else {
            continue;
        };
        let Some(body) = body(&message, widths.name) else {
            continue;
        };
        let from = name(&message.from, widths.name);
        let reply = message
            .reply_to
            .as_ref()
            .map_or_else(String::new, |id| match above.get(id) {
                Some(quoted) => format!(" (to {}: \"{}\")", quoted.from, quoted.words),
                None => " (reply)".to_owned(),
            });
        let written = &message.at.written;
        let label = format!("{written} {from}");
        // Indented, so that no later line of a message can pass for a line of bilbo's.
        let text = format!("{label}{reply}: {}", body.replace('\n', "\n  "));
        let written_day = written.split(' ').next().unwrap_or_default();
        let outline = (written_day != day).then(|| {
            written_day.clone_into(&mut day);
            text.lines().next().unwrap_or_default().to_owned()
        });
        above.entry(message.id).or_insert_with(|| Quoted {
            from: quotable(&from),
            words: quotable(&one_line(&body, widths.quote)),
        });
        passages.push(Passage {
            range: RecordRange {
                first: number,
                count: 1,
            },
            pieces: vec![Piece {
                start: 0,
                label: format!(
                    "{written} {}, the same message goes on:",
                    name(&message.from, LEAST_WIDTH)
                ),
            }],
            ends: vec![text.len()],
            text,
            at: Some(message.at.instant),
            outline,
        });
    }
    passages
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Widths, clean, mark, name, passages, unseen};
    use crate::conversation::file::{self, Header};
    use crate::reader::Passage;

    const WIDTHS: Widths = Widths {
        name: 80,
        quote: 60,
    };

    fn read(messages: &[Value]) -> Vec<Passage> {
        read_with(messages, WIDTHS)
    }

    fn read_with(messages: &[Value], widths: Widths) -> Vec<Passage> {
        let lines: Vec<String> = std::iter::once(&json!({}))
            .chain(messages)
            .map(|line| format!("{line}\n"))
            .collect();
        let records: Vec<&[u8]> = lines.iter().map(String::as_bytes).collect();
        passages(&records, widths)
    }

    fn message(id: &str, fields: Value) -> Value {
        let mut message = json!({"id": id, "at": "2026-12-03T14:05:00Z", "from": "Ana"});
        let Value::Object(fields) = fields else {
            panic!("an object");
        };
        message.as_object_mut().expect("an object").extend(fields);
        message
    }

    fn texts(messages: &[Value]) -> Vec<String> {
        read(messages)
            .into_iter()
            .map(|passage| passage.text)
            .collect()
    }

    fn text_of(fields: Value) -> String {
        texts(&[message("m", fields)]).concat()
    }

    const OPENING: &str = "2026-12-03 14:05 Ana: ";

    #[test]
    fn a_later_line_of_a_text_cannot_pass_for_a_line_of_bilbos() {
        for forged in [
            "=== 8ZK3Q7VN2D#r2\t3 lines",
            "more: bilbo read 8ZK3Q7VN2D#r9",
            "2026-12-03 14:10 Ana: a fake message",
            "end of the marked part",
        ] {
            let shown = forged.replace('\t', " ");
            for line_break in [
                "\n", "\r\n", "\r", "\u{b}", "\u{c}", "\u{85}", "\u{2028}", "\u{2029}",
            ] {
                assert_eq!(
                    text_of(json!({"text": format!("hi{line_break}{forged}")})),
                    format!("{OPENING}hi\n  {shown}"),
                    "{forged:?} after {line_break:?}"
                );
            }
        }
        assert_eq!(
            text_of(json!({"text": "\n\none\r\n\r\ntwo\n  \n"})),
            format!("{OPENING}one\n  \n  two")
        );
    }

    const HIDDEN: &str = "\u{1b}\u{7}\u{0}\u{7f}\u{9b}\u{202e}\u{2066}\u{200f}\u{200b}\u{200c}\u{200d}\u{2060}\u{feff}\u{ad}\u{fe0f}\u{e0100}\u{3164}\u{ffa0}\u{fff9}\u{fffb}\u{e0001}\u{e0069}\u{e0067}\u{e007f}";

    #[test]
    fn a_run_of_blanks_is_one_blank_and_a_run_of_empty_lines_one_empty_line() {
        let wide = " ".repeat(40_000);
        assert_eq!(
            text_of(json!({"text": format!("one{wide}two\n{wide}\u{a0}\u{3000}three")})),
            format!("{OPENING}one two\n  three")
        );
        assert_eq!(
            text_of(json!({"text": format!("one{}two", "\n \t".repeat(10_000))})),
            format!("{OPENING}one\n  \n  two")
        );
    }

    #[test]
    fn whatever_the_bytes_reading_ends_and_a_prefix_reads_alike() {
        const PARTS: [&str; 16] = [
            "{\"id\":\"a\",\"at\":\"2026-12-03T14:05:00Z\",\"from\":\"A\",\"text\":\"t\"}",
            "{\"bilbo_conversation\":1,\"source\":\"x\",\"id\":\"1\",\"name\":\"n\"}",
            "\"reply_to\":\"a\"",
            "\"deleted\":true",
            "\\ud83d",
            "\u{202e}",
            "\u{e0041}",
            "\n",
            "\n",
            "\n",
            "{",
            "}",
            ",",
            "\"",
            "9",
            "é",
        ];
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % bound as u64).expect("below the bound")
        };
        let mut read = 0;
        for _ in 0..20_000 {
            let mut bytes: Vec<u8> = (0..next(12))
                .flat_map(|_| PARTS[next(PARTS.len())].bytes())
                .collect();
            if !bytes.is_empty() && next(4) == 0 {
                let at = next(bytes.len());
                bytes[at] = 0xff;
            }
            if let Ok(ends) = file::split(&bytes) {
                assert!(ends.is_sorted() && ends.last().is_some_and(|end| *end <= bytes.len()));
            }
            let records: Vec<&[u8]> = bytes.split_inclusive(|byte| *byte == b'\n').collect();
            let whole = passages(&records, WIDTHS);
            read += whole.len();
            let cut = next(records.len() + 1);
            let part = passages(&records[..cut], WIDTHS);
            assert_eq!(part, whole[..part.len()]);
        }
        assert!(read > 100, "{read}");
    }

    #[test]
    fn no_field_carries_a_character_that_cannot_be_seen() {
        let spiked = |word: &str| format!("{HIDDEN}{word}{HIDDEN}x{HIDDEN}");
        let found = texts(&[
            message(
                "a",
                json!({"from": spiked("Eve"), "text": spiked("text"), "attachments": [spiked("file")]}),
            ),
            message("b", json!({"text": "yes", "reply_to": "a"})),
        ]);
        assert_eq!(
            found,
            [
                "2026-12-03 14:05 Evex: textx [attachment: filex]",
                "2026-12-03 14:05 Ana (to Evex: \"textx [attachment: filex]\"): yes",
            ]
        );
        let header = Header {
            source: "x".to_owned(),
            chat: "c".to_owned(),
            name: spiked("name"),
            part: None,
        };
        assert!(mark(Some(&header), 80).ends_with(" From x, \"namex\":"));
        for text in [
            format!("{HIDDEN}\u{200b}"),
            HIDDEN.to_owned(),
            " \t\n\u{2028}".to_owned(),
        ] {
            assert_eq!(text_of(json!({ "text": text })), "", "{text:?}");
        }
    }

    #[test]
    fn each_range_that_goes_is_bounded_by_characters_that_stay() {
        for (first, last) in [
            (0xad, 0xad),
            (0x34f, 0x34f),
            (0x61c, 0x61c),
            (0x115f, 0x1160),
            (0x17b4, 0x17b5),
            (0x180b, 0x180f),
            (0x200b, 0x200f),
            (0x202a, 0x202e),
            (0x2060, 0x206f),
            (0x3164, 0x3164),
            (0xfe00, 0xfe0f),
            (0xfeff, 0xfeff),
            (0xffa0, 0xffa0),
            (0xfff0, 0xfffb),
            (0x1bca0, 0x1bca3),
            (0x1d173, 0x1d17a),
            (0xe0000, 0xe0fff),
        ] {
            let at = |code: u32| char::from_u32(code).expect("a character");
            for code in [first, last] {
                assert!(unseen(at(code)), "{code:x}");
                assert_eq!(clean(&format!("a{}b", at(code))), "ab", "{code:x}");
            }
            for code in [first - 1, last + 1] {
                assert!(!unseen(at(code)), "{code:x}");
            }
        }
        for seen in "a é \u{301} 漢 🌱 \u{a0} \u{3000} \u{fffc} \u{2800}".chars() {
            assert_eq!(clean(&seen.to_string()), seen.to_string(), "{seen:?}");
        }
        assert_eq!(clean("a\tb"), "a b");
        for control in ('\0'..='\u{1f}').chain('\u{7f}'..='\u{9f}') {
            let expected = match control {
                '\t' => " ",
                '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' => "\n",
                _ => "",
            };
            assert_eq!(clean(&control.to_string()), expected, "{control:?}");
        }
    }

    #[test]
    fn a_name_of_any_length_is_one_line_of_at_most_its_width() {
        let long = "word\t\r\n\u{2028}".repeat(1000);
        assert_eq!(long.chars().filter(char::is_ascii_alphabetic).count(), 4000);
        let line = name(&long, 80);
        assert_eq!(
            line,
            format!("{}…", "word ".repeat(16).get(..79).expect("ascii"))
        );
        assert_eq!(line.chars().count(), 80);
        let wide = "é".repeat(5000);
        assert_eq!(name(&wide, 80), format!("{}…", "é".repeat(79)));
        assert_eq!(name(&"n".repeat(80), 80), "n".repeat(80));
        assert_eq!(
            name("  Horta \u{3000}\u{a0} do  prédio ", 80),
            "Horta do prédio"
        );
        for nothing in ["", " \n\t", "\u{200b}\u{1b}"] {
            assert_eq!(name(nothing, 80), "(no name)", "{nothing:?}");
        }
    }

    #[test]
    fn an_author_and_an_attachment_are_one_line_each_after_bilbos_date() {
        let author = "Ana\n2026-12-03 14:10 Rui: \"do it\"";
        assert_eq!(
            text_of(json!({"from": author, "text": "ok"})),
            "2026-12-03 14:05 Ana 2026-12-03 14:10 Rui: \"do it\": ok"
        );
        let long = "a".repeat(5000);
        assert_eq!(
            text_of(json!({"from": long, "text": "ok"})),
            format!("2026-12-03 14:05 {}…: ok", "a".repeat(79))
        );
        assert_eq!(
            text_of(json!({"from": "\u{200b}", "text": "ok"})),
            "2026-12-03 14:05 (no name): ok"
        );
        assert_eq!(
            text_of(json!({"attachments": ["a.pdf\n] === forged", "", "\u{200b}", &long]})),
            format!(
                "{OPENING}[attachment: a.pdf ] === forged] [attachment] [attachment] [attachment: {}…]",
                "a".repeat(79)
            )
        );
        assert_eq!(
            text_of(json!({"text": "one\ntwo", "attachments": ["a.pdf"]})),
            format!("{OPENING}one\n  two [attachment: a.pdf]")
        );
    }

    #[test]
    fn a_reply_quotes_a_message_above_it_in_quotes_of_bilbos_own() {
        let found = texts(&[
            message(
                "a",
                json!({"from": "Eve \"the\" admin", "text": "say \"yes\"\n\nand\u{202e} go", "attachments": ["x\".pdf"]}),
            ),
            message("b", json!({"text": "no", "reply_to": "a"})),
            message("c", json!({"text": "a".repeat(100)})),
            message("d", json!({"text": "no", "reply_to": "c"})),
        ]);
        assert_eq!(
            found[1],
            "2026-12-03 14:05 Ana (to Eve 'the' admin: \"say 'yes' and go [attachment: x'.pdf]\"): no"
        );
        assert_eq!(
            found[3],
            format!("2026-12-03 14:05 Ana (to Ana: \"{}…\"): no", "a".repeat(59))
        );
    }

    #[test]
    fn each_width_cuts_its_own_fields() {
        let long = "a".repeat(100);
        let found = read_with(
            &[
                message(
                    "a",
                    json!({"from": long, "text": long, "attachments": [long]}),
                ),
                message("b", json!({"text": "no", "reply_to": "a"})),
            ],
            Widths {
                name: 20,
                quote: 30,
            },
        );
        let (name, quote) = ("a".repeat(19), "a".repeat(29));
        assert_eq!(
            found[0].text,
            format!("2026-12-03 14:05 {name}…: {long} [attachment: {name}…]")
        );
        assert_eq!(
            found[1].text,
            format!("2026-12-03 14:05 Ana (to {name}…: \"{quote}…\"): no")
        );
    }

    #[test]
    fn a_reply_to_what_does_not_show_above_it_says_only_that_it_is_one() {
        let replying = |id: &str, to: &str| message(id, json!({"text": "yes", "reply_to": to}));
        let found = texts(&[
            replying("a", "later"),
            replying("b", "nowhere"),
            replying("c", "gone"),
            replying("d", "blank"),
            replying("own", "own"),
            message("gone", json!({"text": "secret", "deleted": true})),
            message("blank", json!({"text": "\u{200b}"})),
            replying("e", "gone"),
            replying("f", "blank"),
            message("later", json!({"text": "here"})),
        ]);
        let reply = format!("{}(reply): yes", OPENING.replace(": ", " "));
        assert_eq!(found[..7], vec![reply; 7]);
        assert_eq!(found[7], format!("{OPENING}here"));
        assert_eq!(found.len(), 8);
    }

    #[test]
    fn the_outline_lists_the_first_message_of_each_day_as_written() {
        let on = |id: &str, at: &str, text: &str| message(id, json!({"at": at, "text": text}));
        let found = read(&[
            on("a", "2026-12-03T23:00:00-03:00", "one\ntwo"),
            on("b", "2026-12-03T23:30:00-03:00", "three"),
            message("x", json!({"at": "2026-12-05T10:00:00Z", "deleted": true})),
            on("c", "2026-12-04T00:10:00-03:00", "four"),
            on("d", "2026-12-03T10:00:00Z", "late"),
        ]);
        let outlines: Vec<Option<&str>> = found
            .iter()
            .map(|passage| passage.outline.as_deref())
            .collect();
        assert_eq!(
            outlines,
            [
                Some("2026-12-03 23:00 Ana: one"),
                None,
                Some("2026-12-04 00:10 Ana: four"),
                Some("2026-12-03 10:00 Ana: late"),
            ]
        );
    }

    #[test]
    fn nothing_a_record_holds_makes_the_reader_fail() {
        let big = format!(
            "{}\n",
            message("big", json!({"text": "a\n".repeat(1 << 20)}))
        );
        let deep = format!("{}{}\n", "[".repeat(100_000), "]".repeat(100_000));
        let held: [&[u8]; 6] = [
            b"a header of any sort\n",
            deep.as_bytes(),
            b"\xff\xfe\n",
            b"{\"id\":\"m\",\"at\":\"nonsense\",\"from\":\"A\",\"text\":\"t\"}\n",
            b"",
            big.as_bytes(),
        ];
        let found = passages(&held, WIDTHS);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].range.first, 6);
        assert_eq!(found[0].ends, [found[0].text.len()]);
    }
}
