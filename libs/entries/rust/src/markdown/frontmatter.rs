use bilbo_store::id::Id;
use granit_parser::{Event, Parser, ScalarStyle};

use crate::kind::{Field, Fields};

const FENCE: &str = "---";

/// Index of the closing `---`; `lines` come without line endings, the first without a byte order mark.
pub fn close<'l>(mut lines: impl Iterator<Item = &'l str>) -> Option<usize> {
    if lines.next()? != FENCE {
        return None;
    }
    lines.position(|line| line == FENCE).map(|at| at + 1)
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
}

pub fn id(text: &str) -> Option<Id> {
    let close = close(lines(text))?;
    let mut found: Option<Option<Id>> = None;
    for line in lines(text).take(close).skip(1) {
        if found.is_some() || line.starts_with([' ', '-']) {
            continue;
        }
        if let Some(("id", value)) = line.split_once(':') {
            found = Some(value.strip_prefix(' ').and_then(Id::parse));
        }
    }
    found?
}

/// The fields of a document, for the rules of `exclude`. Lenient where `close` and `id` are exact:
/// a block taken for text here would let a private file in.
pub fn fields(bytes: &[u8]) -> Fields {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return untold("it is not UTF-8", &String::from_utf8_lossy(bytes));
    };
    match block(text) {
        Block::Absent => Fields::Told(Vec::new()),
        Block::Toml(part) => untold(TOML, part),
        Block::Json(part) => untold(JSON, part),
        Block::Open => untold("its frontmatter is not closed", text),
        Block::Closed(inner) => match told(inner) {
            Ok(fields) => Fields::Told(fields),
            Err(reason) => untold(reason, inner),
        },
    }
}

fn untold(reason: &str, text: &str) -> Fields {
    Fields::Untold {
        reason: reason.to_owned(),
        text: text.to_owned(),
    }
}

enum Block<'t> {
    Absent,
    Toml(&'t str),
    Json(&'t str),
    Open,
    Closed(&'t str),
}

fn block(text: &str) -> Block<'_> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut at = 0;
    // A lone CR breaks a line for YAML too.
    let mut lines = text.split_inclusive(['\n', '\r']).map(|line| {
        let start = at;
        at += line.len();
        (start, at, line.trim_end())
    });
    let Some((_, opened, first)) = lines.find(|(_, _, line)| !line.is_empty()) else {
        return Block::Absent;
    };
    let mut up_to = |end: &str| {
        lines
            .find(|&(_, _, line)| line == end)
            .map_or(text, |(_, at, _)| &text[..at])
    };
    match first {
        "+++" => Block::Toml(up_to("+++")),
        first if first.starts_with('{') => Block::Json(up_to("}")),
        FENCE => lines
            .find(|&(_, _, line)| line == FENCE || line == "...")
            .map_or(Block::Open, |(start, _, _)| {
                Block::Closed(&text[opened..start])
            }),
        _ => Block::Absent,
    }
}

const TOML: &str = "its frontmatter is TOML, which bilbo does not read";
const JSON: &str = "its frontmatter is JSON, which bilbo does not read";
const NOT_YAML: &str = "its frontmatter is not valid YAML";
const NOT_FIELDS: &str = "its frontmatter is not one set of fields";

struct Open {
    mapping: bool,
    at_key: bool,
}

/// Each field with every text found under it at any depth, so no shape of a value hides one.
fn told(block: &str) -> Result<Vec<Field>, &'static str> {
    // The parser takes a NUL for the end of the text.
    if block.contains('\0') {
        return Err(NOT_YAML);
    }
    let mut fields: Vec<Field> = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    let mut documents = 0;
    // A quoted or bracketed value that goes on at the column of its key would take the fields below
    // into itself.
    let strict = granit_parser::options! { strict_indentation: true };
    for next in Parser::new_from_str_with_options(block, strict) {
        let Ok((event, _)) = next else {
            return Err(NOT_YAML);
        };
        match event {
            Event::StreamStart { .. } | Event::StreamEnd { .. } | Event::DocumentEnd { .. } => {
                continue;
            }
            Event::DocumentStart { .. } => {
                documents += 1;
                if documents > 1 {
                    return Err("its frontmatter holds more than one document");
                }
                continue;
            }
            Event::MappingStart { .. } | Event::SequenceStart { .. } => {
                let mapping = matches!(event, Event::MappingStart { .. });
                match open.last() {
                    None if !mapping => return Err(NOT_FIELDS),
                    Some(top) if open.len() == 1 && top.at_key => {
                        return Err("its frontmatter has a field whose name is no text");
                    }
                    _ => {}
                }
                open.push(Open {
                    mapping,
                    at_key: mapping,
                });
                continue;
            }
            Event::MappingEnd { .. } | Event::SequenceEnd { .. } => {
                open.pop();
            }
            Event::Scalar { value, style, .. } => {
                let plain = style.is_plain();
                let omitted = matches!(style, ScalarStyle::Plain { implicit: true, .. });
                let at_key = open.last().is_some_and(|top| top.at_key);
                if at_key && plain && value == "<<" {
                    return Err("its frontmatter has a merge key");
                }
                if open.is_empty() {
                    if !(plain && matches!(&*value, "" | "~" | "null" | "Null" | "NULL")) {
                        return Err(NOT_FIELDS);
                    }
                } else if open.len() == 1 && at_key {
                    fields.push(Field {
                        name: value.into_owned(),
                        values: Vec::new(),
                    });
                } else if !omitted && let Some(field) = fields.last_mut() {
                    field.values.push(value.into_owned());
                }
            }
            Event::Alias { .. } => return Err("its frontmatter has an alias"),
            _ => return Err(NOT_YAML),
        }
        if let Some(top) = open.last_mut()
            && top.mapping
        {
            top.at_key = !top.at_key;
        }
    }
    Ok(fields)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::exclude::{Rule, Rules, Verdict};
    use crate::files::Memory;
    use crate::markdown::Markdown;

    fn ruled() -> Rules {
        Rules::new(
            &[Rule::Field {
                name: "sensitivity".into(),
                values: vec!["restricted".into()],
            }],
            &Memory::new(),
        )
    }

    fn judged(document: &[u8]) -> Verdict {
        ruled().document(&Markdown::default(), document)
    }

    fn named() -> Verdict {
        Verdict::Excluded("exclude names the field sensitivity with the value restricted".into())
    }

    #[test]
    fn a_document_that_names_the_ruled_value_is_excluded_in_every_form() {
        let forms = [
            ("plain", "---\nsensitivity: restricted\n---\ntext\n"),
            ("on the next line", "---\nsensitivity:\n  restricted\n---\n"),
            (
                "indented keys",
                "---\n  title: x\n  sensitivity: restricted\n---\n",
            ),
            ("flow mapping", "---\n{sensitivity: restricted}\n---\n"),
            (
                "flow sequence",
                "---\nsensitivity: [public, restricted]\n---\n",
            ),
            ("items", "---\nsensitivity:\n- public\n- restricted\n---\n"),
            ("nested items", "---\nsensitivity:\n- - restricted\n---\n"),
            (
                "nested mapping",
                "---\nsensitivity:\n  level: restricted\n---\n",
            ),
            ("nested key", "---\nsensitivity:\n  restricted: true\n---\n"),
            ("wiki link", "---\nsensitivity: [[restricted]]\n---\n"),
            ("literal block", "---\nsensitivity: |\n  restricted\n---\n"),
            ("folded block", "---\nsensitivity: >-\n  restricted\n---\n"),
            ("comments", "---\n# c\nsensitivity: restricted # c\n---\n"),
            ("crlf", "---\r\nsensitivity: restricted\r\n---\r\n"),
            ("cr alone", "---\rsensitivity: restricted\r---\r"),
            ("bom", "\u{feff}---\nsensitivity: restricted\n---\n"),
            (
                "double quoted",
                "---\n\"sensitivity\": \"restricted\"\n---\n",
            ),
            ("single quoted", "---\n'sensitivity': 'restricted'\n---\n"),
            ("escaped", "---\nsensitivity: \"restricte\\x64\"\n---\n"),
            ("tagged", "---\nsensitivity: !level restricted\n---\n"),
            ("anchored", "---\nsensitivity: &a restricted\n---\n"),
            ("case and space", "---\nSensitivity : ' Restricted '\n---\n"),
            (
                "twice, first",
                "---\nsensitivity: restricted\nsensitivity: public\n---\n",
            ),
            (
                "twice, last",
                "---\nsensitivity: public\nsensitivity: restricted\n---\n",
            ),
            (
                "trailing space on the fences",
                "--- \nsensitivity: restricted\n---\t\n",
            ),
            (
                "closed by dots",
                "---\nsensitivity: restricted\n...\ntext\n",
            ),
            (
                "blank lines before",
                "\n \n---\nsensitivity: restricted\n---\n",
            ),
            (
                "indented fence inside",
                "---\na: |\n  ---\nsensitivity: restricted\n---\n",
            ),
        ];
        for (name, document) in forms {
            assert_eq!(judged(document.as_bytes()), named(), "{name}");
        }
    }

    #[test]
    fn a_document_that_may_name_the_ruled_value_and_cannot_be_told_is_never_clear() {
        let forms: [(&str, &[u8], &str); 24] = [
            (
                "a flow mapping's key without a space",
                b"---\nsensitivity:restricted\n---\n",
                NOT_FIELDS,
            ),
            (
                "a key without a space after another",
                b"---\ntitle: x\nsensitivity:restricted\n---\n",
                NOT_YAML,
            ),
            (
                "items with no key before them",
                b"---\n- sensitivity: restricted\n---\n",
                NOT_FIELDS,
            ),
            (
                "an item with no space",
                b"---\nsensitivity:\n-restricted\nx: y\n---\n",
                NOT_YAML,
            ),
            (
                "text after a closed quote",
                b"---\nsensitivity: \"restricted\" x\n---\n",
                NOT_YAML,
            ),
            (
                "a value that is no YAML",
                b"---\ntitle: a: b\nsensitivity: restricted\n---\n",
                NOT_YAML,
            ),
            (
                "not closed",
                b"---\nsensitivity: restricted\n",
                "its frontmatter is not closed",
            ),
            (
                "closed by an indented fence",
                b"---\nsensitivity: restricted\n  ---\n",
                "its frontmatter is not closed",
            ),
            (
                "an alias",
                b"---\na: &a restricted\nsensitivity: *a\n---\n",
                "its frontmatter has an alias",
            ),
            (
                "a merge key",
                b"---\n<<: {sensitivity: restricted}\n---\n",
                "its frontmatter has a merge key",
            ),
            (
                "a nested merge key",
                b"---\nsensitivity: {<<: {a: b}}\n---\n",
                "its frontmatter has a merge key",
            ),
            (
                "a second document",
                b"---\nsensitivity: public\n--- x\nsensitivity: restricted\n---\n",
                "its frontmatter holds more than one document",
            ),
            (
                "a name that is no text",
                b"---\n[a]: 1\nsensitivity: restricted\n---\n",
                "its frontmatter has a field whose name is no text",
            ),
            (
                "a NUL",
                b"---\ntitle: x\0\nsensitivity: restricted\n---\n",
                NOT_YAML,
            ),
            (
                "a quoted name in a broken block",
                b"---\n\"Sensitivity\" : restricted\n]\n---\n",
                NOT_YAML,
            ),
            ("TOML", b"+++\nsensitivity = \"restricted\"\n+++\n", TOML),
            (
                "TOML with a quoted name",
                b"+++\n\"sensitivity\" = \"restricted\"\n+++\n",
                TOML,
            ),
            (
                "not UTF-8",
                b"---\nsensitivity: restricted\n\xff\n---\n",
                "it is not UTF-8",
            ),
            (
                "a single quote that hides the field",
                b"---\ntitle: 'Twas the night\nsensitivity: restricted\nowner: the boys'\n---\n",
                NOT_YAML,
            ),
            (
                "a double quote that hides the field",
                b"---\ntitle: \"Twas\nsensitivity: restricted\nx\"\n---\n",
                NOT_YAML,
            ),
            (
                "a bracket that hides the field",
                b"---\ntitle: [Twas\nsensitivity: restricted\n]\n---\n",
                NOT_YAML,
            ),
            (
                "JSON",
                b"{\n  \"sensitivity\": \"restricted\"\n}\ntext\n",
                JSON,
            ),
            (
                "JSON on one line",
                b"{\"sensitivity\":\"restricted\"}\ntext\n",
                JSON,
            ),
            (
                "JSON that is not closed",
                b"{\n  \"a\": {\n  }, \"sensitivity\": \"restricted\"\n",
                JSON,
            ),
        ];
        for (name, document, why) in forms {
            assert_eq!(judged(document), Verdict::Untold(why.into()), "{name}");
        }
        assert_ne!(
            judged("---\n\u{feff}sensitivity: restricted\n---\n".as_bytes()),
            Verdict::Clear,
            "a byte order mark inside the block"
        );
    }

    #[test]
    fn a_document_that_names_nothing_ruled_is_clear() {
        let forms = [
            ("no frontmatter", "sensitivity: restricted\n"),
            ("empty", ""),
            ("an empty block", "---\n---\nsensitivity: restricted\n"),
            ("a null block", "---\nnull\n---\n"),
            ("comments alone", "---\n# sensitivity: restricted\n---\n"),
            ("another value", "---\nsensitivity: public\n---\n"),
            ("no value", "---\nsensitivity:\nrestricted: yes\n---\n"),
            ("another field", "---\nstatus: restricted\n---\n"),
            ("a nested name", "---\nx:\n  sensitivity: restricted\n---\n"),
            (
                "the value in a text",
                "---\nsensitivity: not restricted\n---\n",
            ),
            ("a fence with text", "--- x\nsensitivity: restricted\n---\n"),
            (
                "a rule across the page, and the bare word",
                "---\nour sensitivity to restricted data\n",
            ),
            (
                "broken, and the bare word",
                "---\ntitle: a: b\nabout: sensitivity\n---\n",
            ),
            (
                "broken, and no word",
                "---\ntitle: a: b\n---\nsensitivity: restricted\n",
            ),
            ("TOML without the name", "+++\ntitle = 'x'\n+++\n"),
            ("JSON without the name", "{\n  \"title\": \"x\"\n}\n"),
            (
                "the name after a JSON block",
                "{\n  \"title\": \"x\"\n}  \nsensitivity: restricted\n",
            ),
            (
                "braces, and the bare word",
                "{{title}}\nour sensitivity to restricted data\n",
            ),
            (
                "a brace that is not first",
                "Notes\n{\n  \"sensitivity\": \"restricted\"\n}\n",
            ),
            (
                "a quoted value over a blank line",
                "---\ntitle: \"one\n\n  two\"\nsensitivity: public\n---\n",
            ),
            (
                "a quoted value that goes on indented",
                "---\ntitle: 'one\n two'\nsensitivity: public\n---\n",
            ),
        ];
        for (name, document) in forms {
            assert_eq!(judged(document.as_bytes()), Verdict::Clear, "{name}");
        }
    }

    #[test]
    fn the_fields_of_a_block_are_every_text_under_each_name() {
        let told = |document: &str| match fields(document.as_bytes()) {
            Fields::Told(fields) => fields
                .into_iter()
                .map(|field| format!("{}={}", field.name, field.values.join(",")))
                .collect::<Vec<_>>()
                .join(" "),
            Fields::Untold { reason, .. } => reason,
        };
        assert_eq!(
            told("---\na: true\nb:\nc: [1, {d: e}]\n\"f\": ''\ng: null\n---\n"),
            "a=true b= c=1,d,e f= g=null"
        );
    }

    #[test]
    fn a_page_is_judged_by_its_frontmatter_and_a_pdf_is_not() {
        let kinds: Vec<Box<dyn Kind>> = vec![Box::new(Markdown::default())];
        let page = |bytes: &[u8]| ruled().page(&kinds, bytes);
        assert_eq!(
            page(b"---\nsensitivity: restricted\n---\n<p>text</p>\n"),
            named()
        );
        assert_eq!(
            page(b"%PDF-1.7\n\xff sensitivity: restricted\n"),
            Verdict::Clear
        );
    }

    #[test]
    fn a_kind_with_frontmatter_reads_its_fields() {
        assert!(Markdown::default().fields().is_some());
        assert!(ruled().reads(&Markdown::default()));
        assert_eq!(
            ruled().path(Path::new("/v/a.md")),
            Verdict::Clear,
            "a field rule names no path"
        );
    }

    use crate::kind::Kind;

    const VALID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE";

    fn valid() -> Option<Id> {
        Id::parse(VALID)
    }

    #[test]
    fn a_frontmatter_id_that_is_a_canonical_ulid_is_proposed() {
        let document = include_str!("../../fixtures/markdown/note.md");
        assert_eq!(id(document), valid());
        assert!(valid().is_some());
    }

    #[test]
    fn no_id_is_proposed_without_a_usable_one() {
        let cases = [
            ("no frontmatter", "# Title\n".to_string()),
            ("unclosed", format!("---\nid: {VALID}\n")),
            (
                "lowercase",
                "---\nid: 01jc5q3v7xkm4p8r2t6w9yb0de\n---\n".into(),
            ),
            (
                "25 chars",
                "---\nid: 01JC5Q3V7XKM4P8R2T6W9YB0D\n---\n".into(),
            ),
            ("no space", format!("---\nid:{VALID}\n---\n")),
            ("two spaces", format!("---\nid:  {VALID}\n---\n")),
            ("trailing space", format!("---\nid: {VALID} \n---\n")),
            (
                "only an item under sources",
                format!("---\nsources:\n  - id: {VALID}\n---\n"),
            ),
            (
                "a second id after an invalid first",
                format!("---\nid: nope\nid: {VALID}\n---\n"),
            ),
            (
                "after the block",
                format!("---\ntitle: x\n---\nid: {VALID}\n"),
            ),
            ("empty text", String::new()),
        ];
        for (name, text) in cases {
            assert_eq!(id(&text), None, "{name}");
        }
    }

    #[test]
    fn a_note_that_is_only_frontmatter_keeps_its_id() {
        assert_eq!(id(&format!("---\nid: {VALID}\n---")), valid());
        assert_eq!(id(&format!("---\r\nid: {VALID}\r\n---")), valid());
    }

    #[test]
    fn a_block_closes_at_the_first_later_fence() {
        let close = |text: &str| super::close(text.lines());
        assert_eq!(close("---\nid: x\n---\nbody\n---\n"), Some(2));
        assert_eq!(close("---\n---\n"), Some(1));
        assert_eq!(close("---\nid: x\n"), None);
        assert_eq!(close("# Title\n---\n"), None);
        assert_eq!(close("--- \nid: x\n---\n"), None);
        assert_eq!(close(""), None);
    }

    #[test]
    fn a_bom_and_crlf_lines_do_not_hide_the_id() {
        assert_eq!(id(include_str!("../../fixtures/markdown/bom.md")), valid());
        let crlf = include_str!("../../fixtures/markdown/crlf.md");
        assert!(
            crlf.matches("\r\n").count() == 6 && crlf.matches('\n').count() == 6,
            "crlf.md must end each of its six lines in CR LF: .gitattributes keeps them with -text"
        );
        assert_eq!(id(crlf), valid());
    }
}
