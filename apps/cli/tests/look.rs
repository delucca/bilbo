use std::fs;
use std::path::PathBuf;

use crate::outside;

const MARKS: [char; 6] = ['■', '▲', '◆', '◇', '○', '●'];
const RAIL_GLYPHS: [char; 4] = ['◈', '◉', '◼', '◻'];
const VERBS: [&str; 12] = [
    "remember", "refresh", "recall", "digest", "read", "cite", "tag", "forget", "reindex",
    "derive", "config", "setup",
];
const PLURALS: [&str; 13] = [
    "entries",
    "chunks",
    "records",
    "calls",
    "notes",
    "files",
    "runs",
    "bytes",
    "tokens",
    "segments",
    "summaries",
    "citations",
    "words",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Message,
    Table,
    Rail,
    Report,
    Config,
    Records,
    Mixed,
}

struct Baseline {
    name: &'static str,
    family: Family,
    width: usize,
    literal: usize,
    data: &'static [&'static str],
}

const fn listed(name: &'static str, family: Family) -> Baseline {
    Baseline {
        name,
        family,
        width: 80,
        literal: 0,
        data: &[],
    }
}

const fn with_data(name: &'static str, family: Family, data: &'static [&'static str]) -> Baseline {
    Baseline {
        name,
        family,
        width: 80,
        literal: 0,
        data,
    }
}

const BASELINES: &[Baseline] = &[
    listed("cite-help", Family::Records),
    with_data(
        "cite-nothing",
        Family::Message,
        &["bilbo:01JC5Q3V7XKM4P8R2T6W9YB0DG"],
    ),
    with_data(
        "cite-ok",
        Family::Mixed,
        &["01JC5Q3V7XKM4P8R2T6W9YB0DG#r8-11", "AS2KVMSCAF#r3"],
    ),
    with_data(
        "cite-output",
        Family::Mixed,
        &[
            "01JC5Q3V7XKM4P8R2T6W9YB0DG",
            "2T6W9YB0DG#r12-21",
            "01JC5Q3V7XKM4P8R2T6W9YB0DG#r8-11",
            "01JC5Q3V7XKM4P8R2T6W9YB0DG#r28-31",
            "5c3a9e1f-0b7d-4c2e-9a41-7f2d8e6b1c03",
            "01JC5Q3V7XKM4P8R2T6W9YB0ZZ",
            "2T6W9YB0DE",
            "01JC5Q3V7XKM4P8R2T6W9YB0DE",
            "file:/home/me/notes/garden.md",
            "01JD5Q3V7XKM4P8R2T6W9YB0DE",
            "file:/home/me/notes/shed.md",
            "01M7Q9TDMQ9SBDXT8T7VKDGZVH",
            "01JC5Q3V7XKM4P8R2T6W9YB0DG#The garden log > Watering",
            "01JC5Q3V7XKM4P8R2T6W9YB0DG#r35-40",
            "A note with every kind of section a reader meets.",
            "bilbo:2T6W9YB0DG",
            "drafts/answer.md",
        ],
    ),
    listed("cite-empty", Family::Message),
    with_data(
        "cite-refused",
        Family::Message,
        &["/home/me/drafts/answer.md"],
    ),
    with_data(
        "cite-stopped",
        Family::Message,
        &[
            "bilbo:01JC5Q3V7XKM4P8R2T6W9YB0DG",
            "/home/me/.local/share/bilbo/store",
        ],
    ),
    listed("config-help", Family::Records),
    listed("config-output", Family::Config),
    with_data(
        "config-set",
        Family::Message,
        &["/home/me/.config/bilbo/config.toml"],
    ),
    with_data(
        "derive-dropped",
        Family::Message,
        &["01JC5Q3V7XKM4P8R2T6W9YB0DE"],
    ),
    with_data(
        "derive-dry-run-rows",
        Family::Mixed,
        &["01M6ZGE4KTBYYH07AS2KVMSCAF"],
    ),
    with_data(
        "derive-dry-run-summaries",
        Family::Mixed,
        &[
            "01M6ZGE4KTBYYH07AS2KVMSCAF",
            "01M7Q9TDMQ9SBDXT8T7VKDGZVH",
            "01M6ZGF2D0XH5T0S4B7W1N9RQK",
            "https://api.anthropic.com/v1/messages",
        ],
    ),
    with_data(
        "derive-dry-run-tags",
        Family::Mixed,
        &[
            "~/notes/markdown.txt",
            "https://api.anthropic.com/v1/messages",
        ],
    ),
    listed("derive-dry-run-untrusted-off", Family::Mixed),
    listed("derive-dry-run-untrusted", Family::Mixed),
    with_data(
        "derive-dry-run",
        Family::Mixed,
        &[
            "01M6ZGE4KTBYYH07AS2KVMSCAF",
            "01M7Q9TDMQ9SBDXT8T7VKDGZVH",
            "01M6ZGF2D0XH5T0S4B7W1N9RQK",
            "~/notes/markdown.txt",
            "https://api.anthropic.com/v1/messages",
        ],
    ),
    listed("derive-ended-early", Family::Message),
    listed("derive-failed", Family::Message),
    listed("derive-help", Family::Records),
    listed("derive-nothing", Family::Message),
    listed("derive-off", Family::Message),
    listed("derive-output", Family::Message),
    listed("derive-summary-only", Family::Message),
    listed("digest-help", Family::Records),
    listed("digest-output", Family::Records),
    listed("digest-summaries", Family::Records),
    listed("forget-close-failed", Family::Message),
    listed("forget-help", Family::Records),
    listed("forget-nothing", Family::Message),
    with_data(
        "forget-output",
        Family::Message,
        &[
            "01M8PBGSNP1V5M2XH197XRVRJ6",
            "01M8PBGSNP1V5M2XH197XRVRJ7",
            "01M8PBGSNP1V5M2XH197XRVRJ8",
            "01M8PBGSNP1V5M2XH197XRVRJ9",
            "file:/home/me/notes/garden.md",
            "file:/home/me/a.jsonl",
            "file:/home/me/b.md",
            "summary:x",
        ],
    ),
    Baseline {
        name: "message-narrow",
        family: Family::Message,
        width: 40,
        literal: 0,
        data: &["/notes/garden/nothere.md"],
    },
    with_data("message-os-error", Family::Message, &["~/notes/nothere.md"]),
    listed("overview", Family::Records),
    listed("read-claude-cut", Family::Records),
    listed("read-claude-outline", Family::Records),
    listed("read-claude-page", Family::Records),
    listed("read-codex-page", Family::Records),
    listed("read-help", Family::Records),
    listed("read-note-outline", Family::Records),
    listed("read-note-page", Family::Records),
    listed("recall-behind", Family::Message),
    listed("recall-empty-store", Family::Message),
    listed("recall-help", Family::Records),
    listed("recall-more", Family::Records),
    listed("recall-no-index", Family::Message),
    listed("recall-notes", Family::Records),
    listed("recall-nothing", Family::Message),
    listed("recall-output", Family::Records),
    listed("refresh-done", Family::Message),
    with_data(
        "refresh-excluded",
        Family::Message,
        &["/home/me/notes/private/seeds.md", "/home/me/notes/private"],
    ),
    listed("refresh-help", Family::Records),
    with_data(
        "refresh-left",
        Family::Message,
        &["/bilbo-no-such-folder/notes", "/bilbo-no-such-folder/vault"],
    ),
    with_data(
        "refresh-nothing",
        Family::Message,
        &["/bilbo-no-such-folder/notes", "/bilbo-no-such-folder/vault"],
    ),
    with_data(
        "refresh-trouble",
        Family::Message,
        &["/bilbo-no-such-folder/notes"],
    ),
    listed("reindex-done", Family::Message),
    listed("reindex-empty", Family::Message),
    listed("reindex-help", Family::Records),
    with_data(
        "reindex-left-out",
        Family::Message,
        &["070W3GE1R70W3GE1R70W3GE1R7", "/s/a.seg"],
    ),
    listed("reindex-output", Family::Message),
    listed("reindex-unread-only", Family::Message),
    listed("remember-done", Family::Message),
    listed("remember-empty-note", Family::Message),
    with_data(
        "remember-excluded",
        Family::Message,
        &["/home/me/notes/private/seeds.md", "/home/me/notes/private"],
    ),
    Baseline {
        name: "remember-follow-refused-inline",
        family: Family::Message,
        width: 80,
        literal: 1,
        data: &[
            "/home/me/.config/bilbo/config.toml",
            "/home/me/notes/garden/beds/2026-11/what-grows-in-the-south-bed-from-the-first-spring-on",
        ],
    },
    Baseline {
        name: "remember-follow-refused",
        family: Family::Message,
        width: 80,
        literal: 3,
        data: &[
            "/home/me/.config/bilbo/config.toml",
            "/home/me/notes/garden",
        ],
    },
    listed("remember-help", Family::Records),
    with_data(
        "remember-page-again",
        Family::Message,
        &[
            "https://example.org/garden/beds",
            "01JC5Q3V7XKM4P8R2T6W9YB0DE",
        ],
    ),
    with_data(
        "remember-page-failed",
        Family::Message,
        &["https://example.org/garden/gone"],
    ),
    with_data(
        "remember-page-kept",
        Family::Message,
        &[
            "https://example.org/garden/beds",
            "01JC5Q3V7XKM4P8R2T6W9YB0DE",
            "tag:garden",
        ],
    ),
    with_data(
        "remember-page-refused",
        Family::Message,
        &["https://example.org/garden/atlas"],
    ),
    with_data(
        "remember-lines-kept",
        Family::Message,
        &[
            "https://example.org/garden/beds",
            "01JC5Q3V7XKM4P8R2T6W9YB0DE",
        ],
    ),
    with_data(
        "remember-lines-old",
        Family::Message,
        &["https://example.org/garden/beds"],
    ),
    with_data(
        "remember-capture-bare",
        Family::Message,
        &[
            "/home/me/.local/state/bilbo/.looks/3733ee91ca9b9b0559a44dbcbd7b757e-c80e3af5c6d61b19aefd236ee1c2e875.capture",
        ],
    ),
    with_data(
        "remember-look-warnings",
        Family::Mixed,
        &[
            "~/.local/state/bilbo/.looks/3733ee91ca9b9b0559a44dbcbd7b757e-c80e3af5c6d61b19aefd236ee1c2e875.capture",
            "The Manifest",
        ],
    ),
    with_data(
        "remember-look",
        Family::Records,
        &[
            "~/.local/state/bilbo/.looks/97ec7eb9e9d5672ad163d5aa32c30bef-8ca344ca2da48dcb9507c66d8fb848c3.capture",
            "Soil",
        ],
    ),
    listed("remember-nothing-new", Family::Message),
    listed("remember-output", Family::Message),
    with_data("remember-prompt-done", Family::Rail, &["~/garden.md"]),
    with_data("remember-prompt-path", Family::Rail, &["~/garden.md"]),
    with_data("remember-prompt-refused", Family::Rail, &["~/x"]),
    listed("remember-prompt", Family::Rail),
    with_data(
        "remember-refused-held",
        Family::Message,
        &[
            "/notes/report shed.md",
            "01040G2081040G2081040G2081",
            "file:/notes/old reports/shed.md",
        ],
    ),
    listed("remember-tagged-only", Family::Message),
    listed("setup-help", Family::Records),
    listed("setup-remove", Family::Records),
    with_data("setup-report", Family::Report, &["~/notes"]),
    with_data("setup-tools", Family::Rail, &[]),
    with_data("setup-notes", Family::Rail, &[]),
    with_data(
        "setup-folders",
        Family::Rail,
        &["~/Documents/vault", "~/Documents", "~/vault", "~/Notes"],
    ),
    with_data(
        "setup-folders-add",
        Family::Rail,
        &["~/Documents/vault", "~/Documents", "~/vault", "~/Notes"],
    ),
    with_data(
        "setup-folders-typing",
        Family::Rail,
        &[
            "~/Documents/vault",
            "~/Documents",
            "~/vault",
            "~/Notes",
            "~/Field Notes",
        ],
    ),
    with_data(
        "setup-folders-typed-add-words",
        Family::Rail,
        &["~/Documents/vault", "~/Documents", "~/vault", "~/Notes"],
    ),
    with_data(
        "setup-folders-typed",
        Family::Rail,
        &[
            "~/Documents/vault",
            "~/Documents",
            "~/vault",
            "~/Notes",
            "~/Field Notes",
        ],
    ),
    with_data(
        "setup-folders-refused",
        Family::Rail,
        &[
            "~/Documents/vault",
            "~/Documents",
            "~/vault",
            "~/Notes",
            "~/nowhere",
        ],
    ),
    with_data("setup-model", Family::Rail, &[]),
    with_data("setup-way", Family::Rail, &[]),
    with_data(
        "setup-apply",
        Family::Rail,
        &["~/vault", "~/Field Notes", "~/.local/share/bilbo/notes"],
    ),
    with_data(
        "setup-walk",
        Family::Rail,
        &[
            "~/Documents/vault",
            "~/Documents",
            "~/vault",
            "~/Field Notes",
            "~/.local/share/bilbo/notes",
            "~/.config/bilbo/config.toml",
        ],
    ),
    listed("tag-changed", Family::Message),
    listed("tag-close-failed", Family::Message),
    with_data(
        "tag-entries",
        Family::Table,
        &[
            "01JC5Q3V7XKM4P8R2T6W9YB0DB",
            "01JC5Q3V7XKM4P8R2T6W9YB0DC",
            "01JC5Q3V7XKM4P8R2T6W9YB0DD",
            "file:/home/me/.claude/projects/-home-me-src-garden/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl",
            "file:/home/me/notes/garden-log.md",
        ],
    ),
    listed("tag-help", Family::Records),
    with_data("tag-list-one", Family::Table, &["tag:shed"]),
    with_data(
        "tag-list",
        Family::Table,
        &["tag:carpentry-docs", "tag:garden", "tag:rust"],
    ),
    listed("tag-none", Family::Message),
    listed("tag-unchanged", Family::Message),
    listed("usage-cite-bare", Family::Message),
    listed("usage-remember-bare", Family::Message),
    listed("usage-setup-ask", Family::Message),
    listed("usage-unknown-verb", Family::Message),
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Style {
    bold: bool,
    dim: bool,
    colour: u8,
}

#[derive(Debug, Clone, Copy)]
struct Cell {
    ch: char,
    style: Style,
}

struct Parsed {
    cells: Vec<Cell>,
    plain: String,
    faults: Vec<String>,
}

fn parse(line: &str) -> Parsed {
    let mut cells = Vec::new();
    let mut faults = Vec::new();
    let mut style = Style::default();
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ('\u{80}'..='\u{9f}').contains(&ch) {
            faults.push(format!(
                "G1: the control character U+{:04X} is not the palette's",
                u32::from(ch)
            ));
            continue;
        }
        if ch != '\u{1b}' {
            cells.push(Cell { ch, style });
            continue;
        }
        let mut code = String::new();
        let mut whole = String::from("ESC");
        let mut closed = false;
        if chars.peek() == Some(&'[') {
            chars.next();
            whole.push('[');
            while let Some(&next) = chars.peek() {
                chars.next();
                whole.push(next);
                if next == 'm' {
                    closed = true;
                    break;
                }
                if next.is_ascii_digit() || next == ';' {
                    code.push(next);
                } else {
                    break;
                }
            }
        }
        match (closed, code.as_str()) {
            (true, "1") => style.bold = true,
            (true, "2") => style.dim = true,
            (true, "22") => {
                style.bold = false;
                style.dim = false;
            }
            (true, "39") => style.colour = 0,
            (true, number) if matches!(number, "31" | "32" | "33" | "34" | "35" | "36") => {
                style.colour = number.parse().unwrap_or(0);
            }
            _ => faults.push(format!("G1: the escape `{whole}` is not the palette's")),
        }
    }
    if style != Style::default() {
        faults.push("G2: a style is open at the end of the line".to_owned());
    }
    let plain = cells.iter().map(|cell| cell.ch).collect();
    Parsed {
        cells,
        plain,
        faults,
    }
}

fn is_mark(ch: char) -> bool {
    MARKS.contains(&ch)
}

fn mark_colour(ch: char) -> Option<(u8, bool)> {
    match ch {
        '■' => Some((31, false)),
        '▲' => Some((33, false)),
        '◆' | '◉' | '◼' => Some((32, false)),
        '●' => Some((34, false)),
        '◈' => Some((36, false)),
        '◇' | '○' | '◻' => Some((0, true)),
        _ => None,
    }
}

fn coloured_right(cell: &Cell) -> bool {
    match mark_colour(cell.ch) {
        Some((colour, dim)) => {
            if dim {
                cell.style.dim && cell.style.colour == 0
            } else {
                cell.style.colour == colour
            }
        }
        None => true,
    }
}

fn data_mask(plain: &str, data: &[&str]) -> Vec<bool> {
    let chars: Vec<char> = plain.chars().collect();
    let mut mask = vec![false; chars.len()];
    for text in data {
        let wanted: Vec<char> = text.chars().collect();
        if wanted.is_empty() {
            continue;
        }
        let mut at = 0;
        while at + wanted.len() <= chars.len() {
            if chars[at..at + wanted.len()] == wanted[..] {
                for flag in &mut mask[at..at + wanted.len()] {
                    *flag = true;
                }
                at += wanted.len();
            } else {
                at += 1;
            }
        }
    }
    mask
}

fn leading_spaces(plain: &str) -> usize {
    plain.chars().take_while(|ch| *ch == ' ').count()
}

fn all_dim(cells: &[Cell]) -> bool {
    let mut any = false;
    for cell in cells.iter().filter(|cell| cell.ch != ' ') {
        any = true;
        if !cell.style.dim {
            return false;
        }
    }
    any
}

fn runs(cells: &[Cell]) -> Vec<(usize, usize, Style)> {
    let mut found: Vec<(usize, usize, Style)> = Vec::new();
    for (at, cell) in cells.iter().enumerate() {
        match found.last_mut() {
            Some(last) if last.2 == cell.style => last.1 = at + 1,
            _ => found.push((at, at + 1, cell.style)),
        }
    }
    found
}

fn text_of(cells: &[Cell], from: usize, to: usize) -> String {
    cells[from..to].iter().map(|cell| cell.ch).collect()
}

fn colours(line: &Parsed, report: bool, faults: &mut Vec<String>) {
    let all = runs(&line.cells);
    let mut first_after_mark = true;
    for (from, to, style) in all {
        match style.colour {
            0 => {}
            35 => faults.push("G5: magenta never appears".to_owned()),
            36 => {
                let text = text_of(&line.cells, from, to);
                if !text.trim_start().starts_with("bilbo ") {
                    faults.push(format!("G5: the cyan run `{text}` is no command"));
                }
            }
            colour => {
                let a_mark = from == 0 && to == 1 && is_mark(line.cells[0].ch);
                let label = report
                    && !a_mark
                    && first_after_mark
                    && line
                        .cells
                        .first()
                        .is_some_and(|cell| cell.style.colour == colour);
                if !a_mark && !label {
                    let text = text_of(&line.cells, from, to);
                    faults.push(format!(
                        "G5: the run `{text}` holds a colour that is a mark's"
                    ));
                }
            }
        }
        if from == 0 {
            first_after_mark = true;
        } else if style.colour != 0 || !text_of(&line.cells, from, to).trim().is_empty() {
            first_after_mark = false;
        }
    }
}

fn without_leading_glyph(line: &Parsed) -> Vec<Cell> {
    let glyph = line
        .cells
        .first()
        .is_some_and(|cell| is_mark(cell.ch) || RAIL_GLYPHS.contains(&cell.ch));
    line.cells
        .iter()
        .skip(usize::from(glyph))
        .copied()
        .collect()
}

fn row_colours(line: &Parsed, faults: &mut Vec<String>) {
    let rest = without_leading_glyph(line);
    let cells = &rest;
    let skipped = line.cells.len() - cells.len();
    let first = line.cells.iter().position(|cell| cell.ch != ' ');
    for (from, to, style) in runs(cells) {
        match style.colour {
            0 | 33 => {}
            35 => faults.push("G5: magenta never appears".to_owned()),
            36 => {
                let text = text_of(cells, from, to);
                if !text.trim_start().starts_with("bilbo ") {
                    faults.push(format!("G5: the cyan run `{text}` is no command"));
                }
            }
            _ => {
                let text = text_of(cells, from, to);
                faults.push(format!(
                    "G5: the run `{text}` holds a colour that is a mark's"
                ));
            }
        }
    }
    let mut yellow = false;
    let mut from = 0;
    while from < cells.len() {
        if cells[from].style.colour != 33 {
            from += 1;
            continue;
        }
        yellow = true;
        let to = from
            + cells[from..]
                .iter()
                .take_while(|cell| cell.style.colour == 33)
                .count();
        let text = text_of(cells, from, to);
        let words = text.chars().all(|ch| ch.is_ascii_lowercase() || ch == ' ')
            && !text.contains("  ")
            && text.starts_with(|ch: char| ch.is_ascii_lowercase())
            && text.ends_with(|ch: char| ch.is_ascii_lowercase());
        let after = cells.get(to).is_none_or(|cell| cell.ch == ' ');
        let before = from > 0 && cells[from - 1].ch == ' ';
        let not_first = first.is_some_and(|at| from + skipped > at);
        if !(words && after && before && not_first) {
            faults.push(format!(
                "G12: the yellow run `{text}` is not whole lowercase words after the row's first"
            ));
        }
        from = to;
    }
    if yellow && line.cells.iter().any(|cell| cell.style.dim) {
        faults.push("G13: a row with a yellow word holds a dim character".to_owned());
    }
}

fn number_block_row(line: &Parsed) -> Option<usize> {
    let spaces = leading_spaces(&line.plain);
    let digits = line
        .plain
        .chars()
        .skip(spaces)
        .take_while(char::is_ascii_digit)
        .count();
    let next: String = line.plain.chars().skip(spaces + digits).take(2).collect();
    (digits > 0 && next == "  ").then_some(digits)
}

fn number_blocks(rows: &[(usize, &Parsed)]) -> Vec<(usize, String)> {
    let mut faults = Vec::new();
    let mut at = 0;
    while at < rows.len() {
        let Some(_) = number_block_row(rows[at].1) else {
            at += 1;
            continue;
        };
        let mut end = at;
        while end < rows.len()
            && number_block_row(rows[end].1).is_some()
            && (end == at || rows[end].0 == rows[end - 1].0 + 1)
        {
            end += 1;
        }
        let longest = rows[at..end]
            .iter()
            .filter_map(|(_, line)| number_block_row(line))
            .max()
            .unwrap_or(0);
        for (number, line) in &rows[at..end] {
            let spaces = leading_spaces(&line.plain);
            let digits = number_block_row(line).unwrap_or(0);
            let bold = line.cells[spaces..spaces + digits]
                .iter()
                .all(|cell| cell.style.bold);
            let bare = line.cells[..spaces]
                .iter()
                .all(|cell| cell.style == Style::default());
            if !(bold && bare && spaces + digits == longest) {
                faults.push((
                    *number,
                    "G14: the number leading a row is not bold, or not at the block's column"
                        .to_owned(),
                ));
            }
        }
        at = end;
    }
    faults
}

fn closing_quote(chars: &[char], open: usize) -> Option<usize> {
    let quote = chars[open];
    let mut at = open + 1;
    while at < chars.len() {
        if quote == '\'' {
            if chars[at..].starts_with(&['\'', '\\', '\'', '\'']) {
                at += 4;
                continue;
            }
            if chars[at] == '\'' {
                return Some(at);
            }
        } else if chars[at] == '"' {
            let slashes = chars[open + 1..at]
                .iter()
                .rev()
                .take_while(|ch| **ch == '\\')
                .count();
            if slashes % 2 == 0 {
                return Some(at);
            }
        }
        at += 1;
    }
    None
}

fn quoted_runs(chars: &[char]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let opens = matches!(chars[at], '\'' | '"')
            && (at == 0 || matches!(chars[at - 1], ' ' | '(' | '='));
        match opens.then(|| closing_quote(chars, at)).flatten() {
            Some(end) => {
                found.push((at, end));
                at = end + 1;
            }
            None => at += 1,
        }
    }
    found
}

fn bilbo_commands(line: &Parsed, mask: &[bool], faults: &mut Vec<String>) {
    let chars: Vec<char> = line.plain.chars().collect();
    let quoted = quoted_runs(&chars);
    for at in 0..chars.len() {
        let rest: String = chars[at..].iter().collect();
        if !rest.starts_with("bilbo ") {
            continue;
        }
        let after = &rest["bilbo ".len()..];
        let Some(verb) = VERBS.iter().find(|verb| {
            after.starts_with(*verb)
                && after[verb.len()..]
                    .chars()
                    .next()
                    .is_none_or(|next| !next.is_alphanumeric() && next != '-')
        }) else {
            continue;
        };
        let end = at + "bilbo ".len() + verb.len();
        let before: String = chars[..at].iter().collect();
        let inside = quoted.iter().any(|(from, to)| *from < at && at < *to);
        if inside || before.ends_with("another ") || mask[at..end].iter().any(|flag| *flag) {
            continue;
        }
        if !line.cells[at..end]
            .iter()
            .all(|cell| cell.style.colour == 36)
        {
            faults.push(format!(
                "G6: `bilbo {verb}` is not cyan: {}",
                chars.iter().collect::<String>()
            ));
        }
    }
}

fn one_word(line: &Parsed, mask: &[bool], after_a_mark: bool) -> bool {
    let chars: Vec<char> = line.plain.chars().collect();
    let indent = leading_spaces(&line.plain);
    let mut from = indent;
    if after_a_mark && chars.first().copied().is_some_and(is_mark) {
        from = 1;
        while chars.get(from) == Some(&' ') {
            from += 1;
        }
        return from < chars.len() && mask[from..].iter().all(|flag| *flag);
    }
    let mut to = chars.len();
    while to > from && matches!(chars[to - 1], '.' | ',' | ':' | ';' | ')') {
        to -= 1;
    }
    while from < to && chars[from] == '(' {
        from += 1;
    }
    if from >= to {
        return true;
    }
    let core = &chars[from..to];
    if !core.contains(&' ') {
        return true;
    }
    if quoted_runs(&chars).contains(&(from, to - 1)) {
        return true;
    }
    let text: String = core.iter().collect();
    if text.starts_with("bilbo ")
        && line.cells[from..to]
            .iter()
            .all(|cell| cell.style.colour == 36)
    {
        return true;
    }
    mask[from..to].iter().all(|flag| *flag)
}

fn number_before_plural(plain: &str, mask: &[bool], faults: &mut Vec<String>) {
    let chars: Vec<char> = plain.chars().collect();
    let mut at = 0;
    while at < chars.len() {
        if !chars[at].is_ascii_digit()
            || (at > 0 && (chars[at - 1].is_ascii_digit() || chars[at - 1] == ','))
        {
            at += 1;
            continue;
        }
        let mut end = at;
        while end < chars.len()
            && (chars[end].is_ascii_digit()
                || (chars[end] == ',' && chars.get(end + 1).is_some_and(char::is_ascii_digit)))
        {
            end += 1;
        }
        let number: String = chars[at..end].iter().collect();
        let rest: String = chars[end..].iter().collect();
        let masked = mask[at..end].iter().any(|flag| *flag);
        if number == "1" && !masked {
            let word: String = rest
                .trim_start_matches(' ')
                .chars()
                .take_while(|ch| ch.is_alphabetic())
                .collect();
            if rest.starts_with(' ') && PLURALS.contains(&word.as_str()) {
                faults.push(format!("G9: `1 {word}` is a plural by hand"));
            }
        }
        at = end;
    }
    for (at, _) in plain.match_indices("(os error") {
        let char_at = plain[..at].chars().count();
        if !mask.get(char_at).copied().unwrap_or(false) {
            faults.push("G9: an OS error's number is in the line".to_owned());
        }
    }
}

struct Rules {
    g3: bool,
    g6: bool,
    g7: bool,
    g8: bool,
    g9: bool,
    g11: bool,
}

const MESSAGE: Rules = Rules {
    g3: true,
    g6: true,
    g7: true,
    g8: true,
    g9: true,
    g11: true,
};

fn message_lines(
    lines: &[&str],
    base: &Baseline,
    rules: &Rules,
    report: bool,
    out: &mut Vec<String>,
) {
    let mut in_message = false;
    let mut usage = false;
    for (number, raw) in lines.iter().enumerate() {
        let at = number + 1;
        let line = parse(raw);
        let mut faults = Vec::new();
        let plain = &line.plain;
        let first = plain.chars().next().is_some_and(is_mark);
        if plain.is_empty() {
            if !in_message {
                faults.push("G3: an empty line outside a message".to_owned());
            }
        } else if plain.trim().is_empty() {
            faults.push("G3: a line of spaces".to_owned());
        } else {
            let mask = data_mask(plain, base.data);
            let dim_line = all_dim(&line.cells);
            let trimmed = plain.trim_start();
            let literal = number >= lines.len().saturating_sub(base.literal)
                && !first
                && line.cells.iter().all(|cell| cell.style == Style::default());
            if first {
                in_message = true;
                usage = false;
            } else if trimmed.starts_with("usage:") && dim_line {
                usage = true;
            } else if usage && trimmed.starts_with("see ") {
                usage = false;
            }
            let exempt = usage || literal;
            if rules.g3 {
                if first {
                    let mut after = plain.chars().skip(1);
                    let two = after.next() == Some(' ') && after.next() == Some(' ');
                    let third = plain.chars().nth(3);
                    if !two || third.is_none_or(|ch| ch == ' ') {
                        faults.push(
                            "G3: a first line needs exactly two spaces after its mark".to_owned(),
                        );
                    }
                } else if !in_message {
                    faults.push("G3: a line under no mark".to_owned());
                } else {
                    let indent = leading_spaces(plain);
                    if (exempt && indent < 3) || (!exempt && indent != 3) {
                        faults.push(format!(
                            "G3: a line under a mark is indented {indent}, not 3"
                        ));
                    }
                }
            }
            colours(&line, report, &mut faults);
            if first {
                let glyph = line.cells[0];
                if !coloured_right(&glyph) {
                    faults.push(format!("G4: the glyph `{}` has the wrong colour", glyph.ch));
                }
                let body: Vec<Cell> = line.cells.iter().skip(1).copied().collect();
                if all_dim(&body) && glyph.style.dim {
                    faults.push("G4: a mark's line is dim whole".to_owned());
                }
                if all_dim(&line.cells) {
                    faults.push("G4: a mark's line is dim whole".to_owned());
                }
            }
            if rules.g6 && !exempt {
                bilbo_commands(&line, &mask, &mut faults);
            }
            if rules.g7
                && !literal
                && line.cells.len() > base.width
                && !one_word(&line, &mask, base.name == "remember-capture-bare")
            {
                faults.push(format!(
                    "G7: the line is {} columns, the width {}",
                    line.cells.len(),
                    base.width
                ));
            }
            if rules.g8 && !usage && !report && !literal {
                if first {
                    let word: String = plain
                        .chars()
                        .skip(3)
                        .take_while(|ch| ch.is_alphabetic())
                        .collect();
                    let mut letters = word.chars();
                    if letters.next().is_some_and(char::is_uppercase)
                        && letters.next().is_some_and(char::is_lowercase)
                    {
                        faults.push(format!("G8: `{word}` starts with a capital"));
                    }
                }
                let end = plain.trim_end();
                let last = end.chars().count().saturating_sub(1);
                if end.ends_with('.') && !mask.get(last).copied().unwrap_or(false) {
                    faults.push("G8: the line ends in a period".to_owned());
                }
            }
            if rules.g9 && !literal {
                number_before_plural(plain, &mask, &mut faults);
            }
            if rules.g11 && first && plain.starts_with('◆') {
                let body = plain.chars().skip(3).collect::<String>();
                if body.starts_with("nothing") || body.starts_with("wrote no") {
                    faults.push("G11: a done line says nothing changed".to_owned());
                }
            }
        }
        out.extend(
            line.faults
                .iter()
                .map(|fault| format!("line {at}: {fault}")),
        );
        out.extend(
            faults
                .into_iter()
                .map(|fault| format!("line {at}: {fault}")),
        );
    }
}

fn leading_glyph(line: &Parsed, faults: &mut Vec<String>) {
    if let Some(cell) = line.cells.first()
        && (is_mark(cell.ch) || RAIL_GLYPHS.contains(&cell.ch))
        && !coloured_right(cell)
    {
        faults.push(format!("G4: the glyph `{}` has the wrong colour", cell.ch));
    }
}

fn is_heading(plain: &str) -> bool {
    plain
        .strip_suffix(':')
        .is_some_and(|word| !word.is_empty() && word.chars().all(|ch| ch.is_ascii_lowercase()))
}

fn fact_key(plain: &str) -> Option<usize> {
    let colon = plain.find(": ")?;
    let key = &plain[..colon];
    let words: Vec<&str> = key.split(' ').collect();
    (words.len() <= 3
        && words
            .iter()
            .all(|word| !word.is_empty() && word.chars().all(|ch| ch.is_ascii_lowercase())))
    .then_some(colon + 1)
}

fn check_mixed(lines: &[&str], base: &Baseline, out: &mut Vec<String>) {
    let mut table_rows: Vec<(usize, Parsed)> = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let parsed = parse(lines[at]);
        let first = parsed.plain.chars().next().is_some_and(is_mark);
        if first {
            let mut end = at + 1;
            while end < lines.len() {
                let plain = parse(lines[end]).plain;
                let boundary = plain.chars().next().is_some_and(is_mark)
                    || is_heading(&plain)
                    || fact_key(&plain).is_some();
                if boundary {
                    break;
                }
                end += 1;
            }
            let mut section = Vec::new();
            message_lines(&lines[at..end], base, &MESSAGE, false, &mut section);
            out.extend(section.into_iter().map(|fault| {
                let (head, rest) = fault.split_once(": ").unwrap_or(("line 0", &fault));
                let number: usize = head.trim_start_matches("line ").parse().unwrap_or(0);
                format!("line {}: {rest}", number + at)
            }));
            at = end;
            continue;
        }
        out.extend(
            parsed
                .faults
                .iter()
                .map(|fault| format!("line {}: {fault}", at + 1)),
        );
        let mask = data_mask(&parsed.plain, base.data);
        if is_heading(&parsed.plain) {
            if !parsed.cells.iter().all(|cell| cell.style.bold) {
                out.push(format!("line {}: a heading is not bold", at + 1));
            }
        } else if let Some(key) = fact_key(&parsed.plain)
            && !parsed.cells[..key].iter().all(|cell| cell.style.dim)
        {
            out.push(format!("line {}: a fact's key is not dim", at + 1));
        }
        let mut faults = Vec::new();
        if is_heading(&parsed.plain) || fact_key(&parsed.plain).is_some() {
            colours(&parsed, false, &mut faults);
        } else {
            row_colours(&parsed, &mut faults);
        }
        leading_glyph(&parsed, &mut faults);
        number_before_plural(&parsed.plain, &mask, &mut faults);
        out.extend(
            faults
                .into_iter()
                .map(|fault| format!("line {}: {fault}", at + 1)),
        );
        if !is_heading(&parsed.plain) && fact_key(&parsed.plain).is_none() {
            table_rows.push((at, parsed));
        }
        at += 1;
    }
    let rows: Vec<(usize, &Parsed)> = table_rows.iter().map(|(at, line)| (*at, line)).collect();
    out.extend(
        number_blocks(&rows)
            .into_iter()
            .map(|(number, fault)| format!("line {}: {fault}", number + 1)),
    );
}

const FRAME_LEADS: [char; 5] = ['┌', '│', '└', '├', '◈'];
const KEY_WORDS: [&str; 11] = [
    "↑↓",
    "←→",
    "enter",
    "esc",
    "tab",
    "space",
    "backspace",
    "delete",
    "ctrl-c",
    "ctrl-d",
    "any key",
];

fn frame_bar_colour(style: Style) -> bool {
    style.dim && style.colour == 0 || matches!(style.colour, 31 | 33 | 36)
}

fn leads_a_block(cell: &Cell) -> bool {
    cell.ch == '◈' || (cell.ch == '▲' && cell.style.colour == 33)
}

fn block_corner(parsed: &[Parsed], from: usize) -> Option<usize> {
    for (at, line) in parsed.iter().enumerate().skip(from + 1) {
        match line.plain.chars().next() {
            Some('└') => return Some(at),
            Some('│') | None => {}
            _ => return None,
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Radio,
    YesNo,
    Tools,
    Folders,
    Typed,
}

fn ask_of(question: &str) -> Ask {
    if question == "Which file or folder?"
        || question.starts_with("bilbo can't use that path")
        || question.contains("API key")
    {
        return Ask::Typed;
    }
    match question {
        "Search your own notes too?"
        | "Should a model write notes about your sessions?"
        | "Apply these changes?" => Ask::YesNo,
        "Which folders should bilbo search?" => Ask::Folders,
        "Which tools should bilbo work with?" => Ask::Tools,
        _ => Ask::Radio,
    }
}

fn second_position(chars: &[char]) -> Option<usize> {
    let text: String = chars.iter().skip(4).collect();
    let at = text.find(" / ")?;
    let index = 4 + text[..at].chars().count() + 3;
    (index + 1 < chars.len()).then_some(index)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Control,
    ToolBox,
    FolderBox,
    AddAtRest,
    AddBeingTyped,
    AddRefused,
    Detail,
}

fn row_kinds(ask: Ask, parsed: &[Parsed], lead: usize, corner: usize) -> Vec<(usize, Kind)> {
    let rows: Vec<usize> = (lead + 1..corner)
        .filter(|at| parsed[*at].plain.chars().count() > 1)
        .collect();
    let led_by_space = |at: usize| parsed[at].plain.chars().nth(3) == Some(' ');
    let keys = &parsed[corner].plain;
    let refused = parsed[lead]
        .cells
        .first()
        .is_some_and(|cell| cell.ch == '▲');
    let add = rows.iter().copied().rfind(|at| !led_by_space(*at));
    let mut details = 0;
    rows.iter()
        .map(|at| {
            let kind = match ask {
                Ask::Folders if Some(*at) == add => {
                    if refused {
                        Kind::AddRefused
                    } else if keys.contains("space check or uncheck") {
                        Kind::AddAtRest
                    } else {
                        Kind::AddBeingTyped
                    }
                }
                Ask::Folders if add.is_some_and(|add| *at > add) => Kind::Detail,
                Ask::Folders => Kind::FolderBox,
                Ask::Tools if refused && led_by_space(*at) && details < 2 && *at > rows[0] => {
                    details += 1;
                    Kind::Detail
                }
                Ask::Tools => {
                    details = 0;
                    Kind::ToolBox
                }
                _ => Kind::Control,
            };
            (*at, kind)
        })
        .collect()
}

fn control_faults(ask: Ask, kind: Kind, chars: &[char], cells: &[Cell]) -> Vec<String> {
    let mut faults = Vec::new();
    if ask == Ask::Typed {
        return faults;
    }
    let (selected, unselected) = match ask {
        Ask::Tools | Ask::Folders => ('◼', '◻'),
        _ => ('◉', '○'),
    };
    let glyph_at = |index: usize, faults: &mut Vec<String>| {
        let ch = chars[index];
        let cell = &cells[index];
        if ch == selected {
            if cell.style.colour != 32 || cell.style.dim {
                faults.push(format!("G4: the chosen `{ch}` is not green"));
            }
        } else if ch == unselected {
            if !(cell.style.dim && cell.style.colour == 0) {
                faults.push(format!("G4: the unchosen `{ch}` is not dim"));
            }
        } else {
            faults.push(format!(
                "G4: where `{selected}` or `{unselected}` stands there is `{ch}`"
            ));
        }
    };
    let bare = |faults: &mut Vec<String>| {
        if chars.get(4) != Some(&' ') {
            faults.push("G4: a control is followed by one space".to_owned());
        }
    };
    match kind {
        Kind::Detail => {}
        Kind::AddAtRest => {
            let rest: String = chars.iter().skip(3).collect();
            if rest != "+ Add a folder"
                || !cells[3..]
                    .iter()
                    .filter(|cell| cell.ch != ' ')
                    .all(|cell| cell.style.dim)
            {
                faults.push("G4: the add row at rest is `+ Add a folder`, dim whole".to_owned());
            }
        }
        Kind::AddBeingTyped => {
            if chars.get(3) != Some(&'+') || cells[3].style.colour != 36 || cells[3].style.dim {
                faults.push("G4: the add row being typed leads with a cyan `+`".to_owned());
            }
            bare(&mut faults);
        }
        Kind::AddRefused => {
            if chars.get(3) != Some(&'▲') || cells[3].style.colour != 33 || cells[3].style.dim {
                faults.push("G4: a refused add row leads with a yellow `▲`".to_owned());
            }
            bare(&mut faults);
        }
        Kind::ToolBox | Kind::FolderBox | Kind::Control => {
            if chars.get(3).is_none_or(|ch| *ch == ' ') {
                faults.push(
                    "G4: a row of a question holds no control at its first position".to_owned(),
                );
            } else {
                glyph_at(3, &mut faults);
                if kind != Kind::Control {
                    bare(&mut faults);
                }
            }
        }
    }
    if ask == Ask::YesNo && chars.get(3).is_some_and(|ch| *ch != ' ') {
        match second_position(chars) {
            Some(index) => {
                glyph_at(index, &mut faults);
                if (chars[3] == selected) == (chars[index] == selected) {
                    faults.push("G4: a Yes/No row holds one chosen option".to_owned());
                }
            }
            None => faults.push("G4: a Yes/No row has two options".to_owned()),
        }
    }
    faults
}

fn corner_segments(chars: &[char]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut from = 3;
    while from <= chars.len() {
        let mut to = from;
        while to < chars.len()
            && !(chars[to] == ' '
                && chars.get(to + 1) == Some(&'·')
                && chars.get(to + 2) == Some(&' '))
        {
            to += 1;
        }
        let end = chars[from..to]
            .iter()
            .position(|ch| *ch == ' ')
            .map_or(to, |gap| from + gap);
        found.push((from, end));
        from = to + 3;
    }
    found
}

fn check_rail(lines: &[&str], out: &mut Vec<String>) {
    let parsed: Vec<Parsed> = lines.iter().map(|raw| parse(raw)).collect();
    let mut lead: Option<(char, u8)> = None;
    let mut open = false;
    let mut ask: Option<Ask> = None;
    let mut kinds: Vec<(usize, Kind)> = Vec::new();
    for (number, line) in parsed.iter().enumerate() {
        let at = number + 1;
        let mut faults = Vec::new();
        let whole_dim = all_dim(&line.cells);
        let chars: Vec<char> = line.plain.chars().collect();
        let first = line.cells.first().copied();
        if let Some(cell) = first
            && leads_a_block(&cell)
        {
            lead = Some((cell.ch, cell.style.colour));
            open = block_corner(&parsed, number).is_some();
            let question: String = chars.iter().skip(3).collect();
            ask = open.then(|| ask_of(&question));
            kinds = match (ask, block_corner(&parsed, number)) {
                (Some(ask), Some(corner)) => row_kinds(ask, &parsed, number, corner),
                _ => Vec::new(),
            };
        }
        if let Some(lead_cell) = first {
            let in_block = open && matches!(lead_cell.ch, '│' | '└');
            if whole_dim && lead_cell.style.dim && !in_block {
            } else if is_mark(lead_cell.ch) || lead_cell.ch == '◈' {
                if !coloured_right(&lead_cell) {
                    faults.push(format!(
                        "G4: the glyph `{}` has the wrong colour",
                        lead_cell.ch
                    ));
                }
            } else if matches!(lead_cell.ch, '┌' | '│' | '└' | '├') {
                let right = if in_block {
                    Some(lead_cell.style.colour) == lead.map(|(_, colour)| colour)
                        && !lead_cell.style.dim
                } else {
                    frame_bar_colour(lead_cell.style)
                };
                if !right {
                    faults.push(format!(
                        "G4: the frame's `{}` is in a colour its block does not give it",
                        lead_cell.ch
                    ));
                }
            }
        }
        let on_a_row = matches!(chars.first(), Some('│' | '└'))
            && chars.get(1) == Some(&' ')
            && chars.get(2) == Some(&' ');
        let second = if ask == Some(Ask::YesNo) {
            second_position(&chars)
        } else {
            None
        };
        if on_a_row
            && chars[0] == '│'
            && let Some(ask) = ask
        {
            let kind = kinds
                .iter()
                .find(|(at, _)| *at == number)
                .map_or(Kind::Control, |(_, kind)| *kind);
            faults.extend(control_faults(ask, kind, &chars, &line.cells));
        }
        let corner = chars.first() == Some(&'└');
        let keyed = corner
            && !whole_dim
            && first.is_some_and(|cell| cell.style.colour == 36 || cell.style.colour == 33);
        let refusal_text = keyed
            && line.cells.len() > 3
            && line.cells[3..]
                .iter()
                .filter(|cell| cell.ch != ' ')
                .all(|cell| cell.style.colour == 33);
        if keyed && !refusal_text {
            for (from, to) in corner_segments(&chars) {
                if from >= to {
                    continue;
                }
                let word: String = chars[from..to].iter().collect();
                let cyan = line.cells[from..to]
                    .iter()
                    .all(|cell| cell.style.colour == 36);
                let is_key = KEY_WORDS.contains(&word.to_lowercase().as_str());
                if is_key && !cyan {
                    faults.push(format!("G5: the key `{word}` is not cyan"));
                }
                if !is_key
                    && line.cells[from..to]
                        .iter()
                        .any(|cell| cell.style.colour == 36)
                {
                    faults.push(format!("G5: the cyan word `{word}` is no key"));
                }
            }
        }
        for (from, to, style) in runs(&line.cells) {
            if style.colour == 35 {
                faults.push("G5: magenta never appears".to_owned());
            }
            let single = to - from == 1;
            let row_yellow = first.is_some_and(|cell| cell.style.colour == 33);
            let second_option = second == Some(from);
            let choosing = matches!(
                ask,
                Some(Ask::Radio | Ask::YesNo | Ask::Tools | Ask::Folders)
            );
            let allowed = match style.colour {
                31 => from == 0,
                32 | 34 => single && (from == 0 || (from == 3 && choosing) || second_option),
                33 => (single && (from == 0 || from == 3)) || row_yellow || line.cells[0].ch == '▲',
                _ => true,
            };
            if !allowed {
                faults.push(format!(
                    "G5: the run `{}` holds a colour the rail gives to a lead or a control only",
                    text_of(&line.cells, from, to)
                ));
            }
            if style.colour != 36 {
                continue;
            }
            let text = text_of(&line.cells, from, to);
            let frame = from == 0 && single && FRAME_LEADS.contains(&line.cells[0].ch);
            let command = text.trim_start().starts_with("bilbo ");
            let plus = from == 3 && text == "+" && line.cells[0].ch == '│';
            let key = keyed
                && corner_segments(&chars)
                    .iter()
                    .any(|(a, b)| *a == from && *b == to)
                && KEY_WORDS.contains(&text.to_lowercase().as_str());
            if !(frame || command || key || plus) {
                faults.push(format!("G5: the cyan run `{text}` is no command or key"));
            }
        }
        if line.cells.len() > bilbo_cli::console::frame::WIDTH {
            faults.push(format!("G7: a rail line of {} columns", line.cells.len()));
        }
        if corner {
            lead = None;
            open = false;
            ask = None;
        }
        out.extend(
            line.faults
                .iter()
                .map(|fault| format!("line {at}: {fault}")),
        );
        out.extend(
            faults
                .into_iter()
                .map(|fault| format!("line {at}: {fault}")),
        );
    }
}

fn origin_of(plain: &str) -> Option<usize> {
    let chars: Vec<char> = plain.chars().collect();
    let equals = plain.find(" = ")?;
    let mut at = plain[..equals].chars().count() + 3;
    let mut quoted = false;
    let mut depth = 0usize;
    while at < chars.len() {
        let ch = chars[at];
        if quoted {
            if ch == '\\' {
                at += 1;
            } else if ch == '"' {
                quoted = false;
            }
        } else if ch == '"' {
            quoted = true;
        } else if matches!(ch, '[' | '{') {
            depth += 1;
        } else if matches!(ch, ']' | '}') {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && ch == ' ' && chars.get(at + 1) == Some(&' ') {
            let start = at + 2;
            return (chars.get(start) == Some(&'(') && chars.last() == Some(&')')).then_some(start);
        }
        at += 1;
    }
    None
}

fn check_config(lines: &[&str], out: &mut Vec<String>) {
    for (number, raw) in lines.iter().enumerate() {
        let at = number + 1;
        let line = parse(raw);
        out.extend(
            line.faults
                .iter()
                .map(|fault| format!("line {at}: {fault}")),
        );
        if line.plain.is_empty() {
            continue;
        }
        let origin = origin_of(&line.plain);
        let Some(origin) = origin else {
            out.push(format!("line {at}: a row has no origin"));
            continue;
        };
        for (index, cell) in line.cells.iter().enumerate() {
            let plain_cell = !cell.style.dim && !cell.style.bold && cell.style.colour == 0;
            let origin_cell = cell.style.dim && !cell.style.bold && cell.style.colour == 0;
            if index < origin && !plain_cell {
                out.push(format!(
                    "line {at}: only the origin is styled, not `{}` at column {index}",
                    cell.ch
                ));
                break;
            }
            if index >= origin && !origin_cell {
                out.push(format!(
                    "line {at}: the origin is not dim at column {index}"
                ));
                break;
            }
        }
    }
}

fn check_report(lines: &[&str], base: &Baseline, out: &mut Vec<String>) {
    let split = lines
        .iter()
        .position(|line| line.is_empty())
        .unwrap_or(lines.len());
    let mut column = None;
    for (number, raw) in lines[..split].iter().enumerate() {
        let at = number + 1;
        let line = parse(raw);
        let mut faults = Vec::new();
        let mask = data_mask(&line.plain, base.data);
        if line.plain.starts_with(' ') {
            let plain_cells = line.cells.iter().all(|cell| cell.style == Style::default());
            let indent = leading_spaces(&line.plain);
            match column {
                Some(label_end) if indent == label_end + 2 && plain_cells => {}
                Some(label_end) => faults.push(format!(
                    "a continuation of a sentence starts at column {indent}, not at {} and plain",
                    label_end + 2
                )),
                None => faults.push("a continuation with no row above it".to_owned()),
            }
            bilbo_commands(&line, &mask, &mut faults);
            number_before_plural(&line.plain, &mask, &mut faults);
            out.extend(
                line.faults
                    .iter()
                    .map(|fault| format!("line {at}: {fault}")),
            );
            out.extend(
                faults
                    .into_iter()
                    .map(|fault| format!("line {at}: {fault}")),
            );
            continue;
        }
        let glyph = line.cells.first().copied();
        let Some(glyph) = glyph.filter(|cell| is_mark(cell.ch)) else {
            faults.push("a row of the report starts with no mark".to_owned());
            out.extend(
                faults
                    .into_iter()
                    .map(|fault| format!("line {at}: {fault}")),
            );
            continue;
        };
        if !coloured_right(&glyph) {
            faults.push(format!("G4: the glyph `{}` has the wrong colour", glyph.ch));
        }
        let spaced = line
            .cells
            .get(1)
            .zip(line.cells.get(2))
            .is_some_and(|(a, b)| {
                a.ch == ' '
                    && b.ch == ' '
                    && a.style == Style::default()
                    && b.style == Style::default()
            });
        let label = runs(&line.cells).into_iter().find(|run| run.0 == 3);
        match label {
            Some((from, to, style))
                if spaced
                    && !style.bold
                    && style.dim == glyph.style.dim
                    && (style.dim || style.colour != 0) =>
            {
                if text_of(&line.cells, from, to).trim().is_empty() {
                    faults.push("the label is empty".to_owned());
                }
                match column {
                    None => column = Some(to),
                    Some(expected) if expected != to => {
                        faults.push(format!("the label column ends at {to}, not at {expected}"));
                    }
                    Some(_) => {}
                }
                let rest = &line.cells[to.min(line.cells.len())..];
                let gap = rest.get(..2).is_some_and(|gap| {
                    gap.iter()
                        .all(|cell| cell.ch == ' ' && cell.style == Style::default())
                });
                let sentence = rest.get(2).is_some_and(|cell| cell.ch != ' ');
                if !gap || !sentence || rest.iter().any(|cell| cell.style != Style::default()) {
                    faults.push(
                        "the sentence after the label is not plain, two spaces from it".to_owned(),
                    );
                }
            }
            _ => faults.push("a row's label is not in its mark's style".to_owned()),
        }
        colours(&line, true, &mut faults);
        bilbo_commands(&line, &mask, &mut faults);
        number_before_plural(&line.plain, &mask, &mut faults);
        out.extend(
            line.faults
                .iter()
                .map(|fault| format!("line {at}: {fault}")),
        );
        out.extend(
            faults
                .into_iter()
                .map(|fault| format!("line {at}: {fault}")),
        );
    }
    if split + 1 < lines.len() {
        let mut after = Vec::new();
        let rules = Rules {
            g3: false,
            g7: false,
            g8: false,
            g11: false,
            ..MESSAGE
        };
        message_lines(&lines[split + 1..], base, &rules, false, &mut after);
        out.extend(after.into_iter().map(|fault| {
            let (head, rest) = fault.split_once(": ").unwrap_or(("line 0", &fault));
            let number: usize = head.trim_start_matches("line ").parse().unwrap_or(0);
            format!("line {}: {rest}", number + split + 1)
        }));
    }
}

fn check(text: &str, base: &Baseline) -> Vec<String> {
    let lines: Vec<&str> = text
        .strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .collect();
    let mut out = Vec::new();
    match base.family {
        Family::Message => message_lines(&lines, base, &MESSAGE, false, &mut out),
        Family::Report => check_report(&lines, base, &mut out),
        Family::Mixed => check_mixed(&lines, base, &mut out),
        Family::Rail => check_rail(&lines, &mut out),
        Family::Table => {
            let parsed: Vec<Parsed> = lines.iter().map(|raw| parse(raw)).collect();
            for (number, line) in parsed.iter().enumerate() {
                let mut faults = Vec::new();
                row_colours(line, &mut faults);
                leading_glyph(line, &mut faults);
                number_before_plural(&line.plain, &data_mask(&line.plain, base.data), &mut faults);
                out.extend(
                    line.faults
                        .iter()
                        .map(|fault| format!("line {}: {fault}", number + 1)),
                );
                out.extend(
                    faults
                        .into_iter()
                        .map(|fault| format!("line {}: {fault}", number + 1)),
                );
            }
            let rows: Vec<(usize, &Parsed)> = parsed.iter().enumerate().collect();
            out.extend(
                number_blocks(&rows)
                    .into_iter()
                    .map(|(number, fault)| format!("line {}: {fault}", number + 1)),
            );
        }
        Family::Config => check_config(&lines, &mut out),
        Family::Records => {
            for (number, raw) in lines.iter().enumerate() {
                let line = parse(raw);
                out.extend(
                    line.faults
                        .iter()
                        .map(|fault| format!("line {}: {fault}", number + 1)),
                );
            }
        }
    }
    out
}

#[expect(
    clippy::disallowed_methods,
    reason = "Bazel names the baselines' folder through SNAPSHOTS"
)]
fn folder() -> PathBuf {
    match std::env::var("SNAPSHOTS") {
        Ok(one) => {
            let runfiles = runfiles::Runfiles::create().expect("runfiles");
            runfiles
                .rlocation(one)
                .expect("a baseline is in the runfiles")
                .parent()
                .expect("a baseline has a parent")
                .to_path_buf()
        }
        Err(_) => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots"),
    }
}

fn baseline_names(
    items: impl IntoIterator<Item = std::io::Result<std::ffi::OsString>>,
) -> std::io::Result<Vec<String>> {
    use std::os::unix::ffi::OsStrExt;
    let mut found = Vec::new();
    for item in items {
        let name = item?;
        if !name.as_bytes().ends_with(b".human.ansi") {
            continue;
        }
        let text = name.to_string_lossy();
        let stem = text.strip_suffix(".human.ansi").unwrap_or(&text);
        found.push(stem.to_owned());
    }
    found.sort();
    Ok(found)
}

fn files() -> Vec<String> {
    let entries = fs::read_dir(folder()).expect("the baselines' folder");
    baseline_names(entries.map(|entry| entry.map(|entry| entry.file_name())))
        .expect("every entry of the baselines' folder is read")
}

#[test]
fn every_human_baseline_follows_the_rules() {
    let mut faults = Vec::new();
    for base in BASELINES {
        let path = folder().join(format!("{}.human.ansi", base.name));
        let text =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        for fault in check(&text, base) {
            faults.push(format!("{}: {fault}", base.name));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

fn mismatches(found: &[String], listed: &[&str]) -> (Vec<String>, Vec<String>) {
    let unlisted = found
        .iter()
        .filter(|name| !listed.contains(&name.as_str()))
        .cloned()
        .collect();
    let missing = listed
        .iter()
        .filter(|name| !found.contains(&(**name).to_owned()))
        .map(|name| (*name).to_owned())
        .collect();
    (unlisted, missing)
}

#[test]
fn every_listed_view_has_its_baseline_and_every_baseline_is_listed() {
    let listed: Vec<&str> = BASELINES.iter().map(|base| base.name).collect();
    let (unlisted, missing) = mismatches(&files(), &listed);
    assert!(
        unlisted.is_empty(),
        "a baseline no rule reads: {unlisted:?}"
    );
    assert!(
        missing.is_empty(),
        "a listed view with no file: {missing:?}"
    );
}

const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const BLUE: &str = "\x1b[34m";
const CYAN: &str = "\x1b[36m";
const OFF: &str = "\x1b[39m";
const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const PLAIN_OFF: &str = "\x1b[22m";

fn base(family: Family) -> Baseline {
    listed("test", family)
}

fn found(text: &str) -> Vec<String> {
    check(text, &base(Family::Message))
}

fn has(faults: &[String], rule: &str) -> bool {
    faults.iter().any(|fault| fault.contains(rule))
}

#[test]
fn a_glyph_in_another_colour_is_found() {
    let green_info = found(&format!("{GREEN}●{OFF}  noted\n"));
    assert!(
        has(&green_info, "G4") && has(&green_info, "`●`"),
        "{green_info:?}"
    );
    let blue_same = found(&format!("{BLUE}◇{OFF}  nothing new\n"));
    assert!(
        has(&blue_same, "G4") && has(&blue_same, "`◇`"),
        "{blue_same:?}"
    );
    assert!(found(&format!("{BLUE}●{OFF}  noted\n")).is_empty());
}

#[test]
fn a_colour_on_words_is_found() {
    let yellow = found(&format!("{YELLOW}▲{OFF}  {YELLOW}careful{OFF}\n"));
    assert!(has(&yellow, "G5"), "{yellow:?}");
    let cyan = found(&format!("{BLUE}●{OFF}  a {CYAN}kind{OFF} word\n"));
    assert!(has(&cyan, "G5") && has(&cyan, "no command"), "{cyan:?}");
    let magenta = found("\x1b[35mx\x1b[39m\n");
    assert!(has(&magenta, "magenta"), "{magenta:?}");
}

#[test]
fn a_command_in_the_default_colour_is_found() {
    let bare = found(&format!(
        "{BLUE}●{OFF}  the index is behind; bilbo refresh brings it up to date\n"
    ));
    assert!(has(&bare, "G6"), "{bare:?}");
    assert!(found(&format!("{BLUE}●{OFF}  another bilbo derive is running\n")).is_empty(),);
    assert!(
        found(&format!(
            "{BLUE}●{OFF}  another bilbo is writing the store; requested another pass over the follows\n"
        ))
        .is_empty()
    );
    assert!(
        found(&format!(
            "{BLUE}●{OFF}  run {CYAN}bilbo refresh{OFF} again\n"
        ))
        .is_empty()
    );
}

#[test]
fn a_style_left_open_is_found() {
    let open = found(&format!("{BLUE}●{OFF}  {DIM}dim\n"));
    assert!(has(&open, "G2"), "{open:?}");
}

#[test]
fn a_mark_with_one_space_and_a_detail_indented_two_are_found() {
    let one = found(&format!("{GREEN}◆{OFF} remembered\n"));
    assert!(has(&one, "G3"), "{one:?}");
    let two = found(&format!(
        "{GREEN}◆{OFF}  remembered\n  {DIM}2 new{PLAIN_OFF}\n"
    ));
    assert!(has(&two, "G3"), "{two:?}");
}

#[test]
fn a_message_past_the_width_is_found_and_a_long_word_is_let_through() {
    let words = vec!["word"; 19].join(" ");
    let wide = found(&format!("{BLUE}●{OFF}  {words}\n"));
    assert!(has(&wide, "G7"), "{wide:?}");
    let path = format!("/home/me/{}", "a".repeat(87));
    assert!(found(&format!("{RED}■{OFF}  cannot read\n   {path}:\n")).is_empty());
    let beside = found(&format!(
        "{RED}■{OFF}  cannot read\n   the file {path}: broken\n"
    ));
    assert!(has(&beside, "G7"), "{beside:?}");
    let command = format!("bilbo {}", "x".repeat(90));
    assert!(found(&format!("{RED}■{OFF}  cannot\n   {CYAN}{command}{OFF}\n")).is_empty());
}

#[test]
fn a_literals_line_is_let_through_whole() {
    let long = format!("path = \"/home/me/{}\"", "a".repeat(100));
    let text = format!(
        "{RED}■{OFF}  cannot save the follow\n   [[follow]]\n   {long} and more\n   run bilbo refresh now\n"
    );
    let literal = Baseline {
        literal: 3,
        ..base(Family::Message)
    };
    assert!(
        check(&text, &literal).is_empty(),
        "{:?}",
        check(&text, &literal)
    );
    let ordinary = check(&text, &base(Family::Message));
    assert!(has(&ordinary, "G7"), "{ordinary:?}");
    a_mark_and_one_long_word_is_let_through_only_in_the_capture_bare_baseline();
}

fn a_mark_and_one_long_word_is_let_through_only_in_the_capture_bare_baseline() {
    let path = format!(
        "/home/me/.local/state/bilbo/.looks/{}.capture",
        "a".repeat(80)
    );
    let text = format!("{RED}■{OFF}  {path}\n   is a capture a look holds\n");
    let named = |name: &'static str| Baseline {
        name,
        data: &[],
        ..base(Family::Message)
    };
    let data: &'static [&'static str] =
        Box::leak(Box::new([Box::leak(path.into_boxed_str()) as &str]));
    let bare = Baseline {
        data,
        ..named("remember-capture-bare")
    };
    assert!(check(&text, &bare).is_empty(), "{:?}", check(&text, &bare));
    let other = Baseline {
        data,
        ..named("remember-page-kept")
    };
    assert!(
        has(&check(&text, &other), "G7"),
        "{:?}",
        check(&text, &other)
    );
    assert!(has(&check(&text, &named("remember-capture-bare")), "G7"));
}

#[test]
fn a_text_named_as_data_is_not_read_as_prose() {
    let label = "file:/home/me/notes/bilbo read 1 files/what grows in the south beds from the first spring on.md";
    let text = format!("{RED}■{OFF}  cannot read\n   {label}\n");
    let named = Baseline {
        data: &[
            "file:/home/me/notes/bilbo read 1 files/what grows in the south beds from the first spring on.md",
        ],
        ..base(Family::Message)
    };
    assert!(
        check(&text, &named).is_empty(),
        "{:?}",
        check(&text, &named)
    );
    let unnamed = check(&text, &base(Family::Message));
    assert!(
        has(&unnamed, "G6") && has(&unnamed, "G9") && has(&unnamed, "G7"),
        "{unnamed:?}"
    );
    let ends = Baseline {
        data: &["file:/home/me/notes/report."],
        ..base(Family::Message)
    };
    let held = format!(
        "{BLUE}●{OFF}  forgot 01JC5Q3V7XKM4P8R2T6W9YB0DE: its label was file:/home/me/notes/report.\n"
    );
    assert!(check(&held, &ends).is_empty(), "{:?}", check(&held, &ends));
    assert!(has(
        &found(&format!("{DIM}○{PLAIN_OFF}  nothing matched.\n")),
        "G8"
    ));
}

#[test]
fn an_empty_line_inside_a_message_is_let_through() {
    assert!(found(&format!("{RED}■{OFF}  it failed\n\n   because\n")).is_empty());
    let spaces = found(&format!("{RED}■{OFF}  it failed\n  \n   because\n"));
    assert!(has(&spaces, "G3"), "{spaces:?}");
}

#[test]
fn no_done_line_says_nothing() {
    assert!(has(
        &found(&format!("{GREEN}◆{OFF}  nothing new to remember\n")),
        "G11"
    ));
    assert!(has(
        &found(&format!("{GREEN}◆{OFF}  wrote no notes\n")),
        "G11"
    ));
    assert!(found(&format!("{DIM}◇{PLAIN_OFF}  nothing new to remember\n")).is_empty());
    assert!(found(&format!("{YELLOW}▲{OFF}  wrote no notes\n")).is_empty());
    assert!(found(&format!("{GREEN}◆{OFF}  updated 2 entries\n")).is_empty());
}

#[test]
fn a_line_with_a_wrong_prefix_is_still_a_messages_line() {
    let wrong = found(&format!(
        "{GREEN}◆{OFF} remembered\n  {DIM}two{PLAIN_OFF}\n{DIM}none{PLAIN_OFF}\n"
    ));
    assert_eq!(
        wrong.iter().filter(|fault| fault.contains("G3")).count(),
        3,
        "{wrong:?}"
    );
    let usage = format!(
        "{RED}■{OFF}  missing <query>\n   {DIM}usage: bilbo recall <query>...{PLAIN_OFF}\n   {DIM}          [--in <label>]...{PLAIN_OFF}\n   {CYAN}see{OFF}\n"
    );
    let ok = found(&usage.replace(
        &format!("{CYAN}see{OFF}"),
        &format!("{DIM}see {OFF}{CYAN}bilbo recall --help{OFF}"),
    ));
    assert!(!has(&ok, "G3"), "{ok:?}");
}

#[test]
fn a_dimmed_line_is_let_through_on_the_rail_only() {
    let dimmed = found(&format!("{DIM}▲  refused{PLAIN_OFF}\n"));
    assert!(has(&dimmed, "G4"), "{dimmed:?}");
    let rail =
        format!("{DIM}┌{PLAIN_OFF}  Which?\n{DIM}▲  refused{PLAIN_OFF}\n{DIM}└{PLAIN_OFF}\n");
    assert!(
        check(&rail, &base(Family::Rail)).is_empty(),
        "{:?}",
        check(&rail, &base(Family::Rail))
    );
}

#[test]
fn a_number_is_read_whole() {
    for text in ["wrote 31 notes", "21 entries", "1,001 entries"] {
        assert!(
            found(&format!("{GREEN}◆{OFF}  {text}\n")).is_empty(),
            "{text}"
        );
    }
    assert!(has(&found(&format!("{GREEN}◆{OFF}  1 notes\n")), "G9"));
}

#[test]
fn what_a_person_typed_is_no_command() {
    assert!(
        found(&format!(
            "{YELLOW}▲{OFF}  --in 'bilbo read' names no entry\n"
        ))
        .is_empty()
    );
    assert!(has(
        &found(&format!("{YELLOW}▲{OFF}  --in bilbo read names no entry\n")),
        "G6"
    ));
}

#[test]
fn a_usage_forms_dots_are_no_closing_period() {
    let usage = format!(
        "{RED}■{OFF}  missing <query>\n   {DIM}usage: bilbo recall <query>...{PLAIN_OFF}\n"
    );
    assert!(found(&usage).is_empty(), "{:?}", found(&usage));
    assert!(has(
        &found(&format!("{DIM}○{PLAIN_OFF}  nothing matched.\n")),
        "G8"
    ));
}

#[test]
fn a_mixed_baseline_is_read_by_section() {
    let ok = format!(
        "{DIM}○{PLAIN_OFF}  derive is off\n   {DIM}derive.enabled is false{PLAIN_OFF}\n{DIM}kinds:{PLAIN_OFF} session\n{DIM}not due:{PLAIN_OFF} 12 covered\n{DIM}this run:{PLAIN_OFF} 20 calls for 14 entries\n{BOLD}entries:{PLAIN_OFF}\n{BOLD}01M6ZGE4KTBYYH07AS2KVMSCAF{PLAIN_OFF}  covered  {}  12\n",
        "x".repeat(120)
    );
    let mixed = base(Family::Mixed);
    assert!(check(&ok, &mixed).is_empty(), "{:?}", check(&ok, &mixed));
    for key in ["kinds:", "not due:", "this run:"] {
        let bad = ok.replace(&format!("{DIM}{key}{PLAIN_OFF}"), key);
        let faults = check(&bad, &mixed);
        assert!(
            faults.iter().any(|fault| fault.contains("key is not dim")),
            "{key}: {faults:?}"
        );
    }
    let heading = ok.replace(&format!("{BOLD}entries:{PLAIN_OFF}"), "entries:");
    assert!(
        check(&heading, &mixed)
            .iter()
            .any(|fault| fault.contains("heading is not bold"))
    );
}

#[test]
fn a_capital_and_a_closing_period_are_found_off_the_rail_only() {
    assert!(has(
        &found(&format!("{GREEN}◆{OFF}  Remembered 2 entries\n")),
        "G8"
    ));
    assert!(has(
        &found(&format!("{DIM}○{PLAIN_OFF}  nothing matched.\n")),
        "G8"
    ));
    let rail = format!("{CYAN}◈{OFF}  Which tools should bilbo work with?\n");
    assert!(check(&rail, &base(Family::Rail)).is_empty());
    assert!(found(&format!("{RED}■{OFF}  HOME is not set\n")).is_empty());
}

#[test]
fn a_plural_by_hand_and_a_raw_os_error_are_found() {
    assert!(has(
        &found(&format!("{GREEN}◆{OFF}  kept 1 entries\n")),
        "G9"
    ));
    let raw = found(&format!(
        "{RED}■{OFF}  cannot read x: No such file (os error 2)\n"
    ));
    assert!(has(&raw, "OS error"), "{raw:?}");
}

#[test]
fn an_answered_block_drawn_dim_whole_is_let_through() {
    let text = format!(
        "{DIM}◇  Which tools?{PLAIN_OFF}\n{DIM}│  Claude, ▲ none{PLAIN_OFF}\n{DIM}│{PLAIN_OFF}\n"
    );
    assert!(
        check(&text, &base(Family::Rail)).is_empty(),
        "{:?}",
        check(&text, &base(Family::Rail))
    );
}

#[test]
fn an_escape_that_is_not_the_palettes_is_found() {
    assert!(has(&found("\x1b[91mx\x1b[39m\n"), "G1"));
    assert!(has(&found("a\x1b[2Ab\n"), "G1"));
}

#[test]
fn a_record_is_read_for_its_escapes_only() {
    let records = base(Family::Records);
    let text = format!(
        "◆  Remembered 2 entries.\nbilbo read x\n{}\n",
        "z".repeat(200)
    );
    assert!(check(&text, &records).is_empty());
    assert!(has(&check(&format!("{text}{DIM}open\n"), &records), "G2"));
}

#[test]
fn a_usage_form_is_dim_and_no_command() {
    let usage = format!(
        "{RED}■{OFF}  missing <query>\n   {DIM}usage: bilbo recall <query>...{PLAIN_OFF}\n"
    );
    assert!(found(&usage).is_empty());
}

#[test]
fn a_baseline_in_no_family_is_found() {
    let listed = ["setup-report", "tag-list"];
    let on_disk = vec!["setup-report".to_owned(), "a-new-view".to_owned()];
    let (unlisted, missing) = mismatches(&on_disk, &listed);
    assert_eq!(unlisted, ["a-new-view"]);
    assert_eq!(missing, ["tag-list"]);
}

#[test]
fn setups_report_keeps_its_approved_form() {
    let text = format!(
        "{GREEN}◆{OFF}  {GREEN}Agents' notes     {OFF}  Created ~/notes\n{DIM}○{PLAIN_OFF}  {DIM}Codex             {PLAIN_OFF}  Not found on this machine\n\n{GREEN}◆{OFF}  Setup done: 5 set up\n   {DIM}To change an answer later, run{PLAIN_OFF} {CYAN}bilbo setup --ask{OFF}\n"
    );
    let report = base(Family::Report);
    assert!(
        check(&text, &report).is_empty(),
        "{:?}",
        check(&text, &report)
    );
}

#[test]
fn a_real_baseline_with_one_wrong_colour_is_found() {
    let path = folder().join("remember-done.human.ansi");
    let text = fs::read_to_string(path).expect("a baseline");
    let done = BASELINES
        .iter()
        .find(|base| base.name == "remember-done")
        .expect("listed");
    assert!(check(&text, done).is_empty());
    let wrong = text.replacen("\x1b[32m◆", "\x1b[34m◆", 1);
    assert!(has(&check(&wrong, done), "G4"));
}

fn real(name: &str) -> (String, &'static Baseline) {
    let text = fs::read_to_string(folder().join(format!("{name}.human.ansi"))).expect("a baseline");
    let base = BASELINES
        .iter()
        .find(|base| base.name == name)
        .expect("listed");
    (text, base)
}

fn open_frame(keys: &str) -> String {
    format!(
        "{CYAN}◈{OFF}  What should bilbo keep?\n{CYAN}│{OFF}  {GREEN}◉{OFF} A note typed here\n{CYAN}│{OFF}  {DIM}○ A note written in the editor{PLAIN_OFF}\n{CYAN}└{OFF}  {keys}\n"
    )
}

#[test]
fn the_rails_keys_frame_and_controls_are_read_where_they_stand() {
    let rail = base(Family::Rail);
    let keys = format!(
        "{CYAN}↑↓{OFF} {DIM}move{PLAIN_OFF}{DIM} · {PLAIN_OFF}{CYAN}Enter{OFF} {DIM}choose{PLAIN_OFF}{DIM} · {PLAIN_OFF}{CYAN}Esc{OFF} {DIM}cancel{PLAIN_OFF}"
    );
    let ok = open_frame(&keys);
    assert!(check(&ok, &rail).is_empty(), "{:?}", check(&ok, &rail));
    let other_word = ok.replace(&format!("{CYAN}Enter{OFF}"), &format!("{CYAN}kind{OFF}"));
    assert!(
        has(&check(&other_word, &rail), "G5"),
        "a short cyan word on the keys line"
    );
    let in_prose = ok.replace("A note typed here", &format!("press {CYAN}Enter{OFF} now"));
    assert!(
        has(&check(&in_prose, &rail), "G5"),
        "a key word off the keys line"
    );
    let green_bar = ok.replacen(&format!("{CYAN}│{OFF}"), &format!("{GREEN}│{OFF}"), 1);
    assert!(has(&check(&green_bar, &rail), "G4"), "a green bar");
    let blue_control = ok.replacen(&format!("{GREEN}◉{OFF}"), &format!("{BLUE}◉{OFF}"), 1);
    assert!(has(&check(&blue_control, &rail), "G4"), "a blue control");
    let whole_line = ok.replacen(
        &format!("{CYAN}│{OFF}  {DIM}○ A note written in the editor{PLAIN_OFF}"),
        &format!("{CYAN}│  a long cyan line{OFF}"),
        1,
    );
    assert!(has(&check(&whole_line, &rail), "G5"), "a cyan line");
    let path = format!(
        "{CYAN}◈{OFF}  Which file or folder?\n{CYAN}│{OFF}  ~/notes/◉ ○ ◼ ◻ here\n{CYAN}└{OFF}  {CYAN}Enter{OFF} {DIM}keep{PLAIN_OFF}{DIM} · {PLAIN_OFF}{CYAN}Esc{OFF} {DIM}cancel{PLAIN_OFF}\n"
    );
    assert!(check(&path, &rail).is_empty(), "{:?}", check(&path, &rail));
    let yes_no = format!(
        "{CYAN}◈{OFF}  Search your own notes too?\n{CYAN}│{OFF}  {GREEN}◉{OFF} Yes / {DIM}○{PLAIN_OFF} No\n{CYAN}└{OFF}  {CYAN}←→{OFF} {DIM}choose{PLAIN_OFF}{DIM} · {PLAIN_OFF}{CYAN}enter{OFF} {DIM}continue{PLAIN_OFF}\n"
    );
    assert!(
        check(&yes_no, &rail).is_empty(),
        "{:?}",
        check(&yes_no, &rail)
    );
    let wrong_second = yes_no.replace(&format!("{DIM}○{PLAIN_OFF}"), &format!("{GREEN}○{OFF}"));
    assert!(has(&check(&wrong_second, &rail), "G4"));
}

#[test]
fn a_quote_is_a_whole_run_by_the_text_rules() {
    let unpainted = format!("{RED}■{OFF}  bilbo couldn't confirm the key; run bilbo setup --ask\n");
    assert!(has(&found(&unpainted), "G6"), "{:?}", found(&unpainted));
    let typed = format!("{YELLOW}▲{OFF}  --in \"bilbo read\" names no entry\n");
    assert!(found(&typed).is_empty(), "{:?}", found(&typed));
    let after = format!("{YELLOW}▲{OFF}  --in 'it'\\''s' names no entry; run bilbo refresh\n");
    assert!(has(&found(&after), "G6"), "{:?}", found(&after));
    let escaped = format!("{YELLOW}▲{OFF}  --in \"a\\\\\" bilbo read\n");
    assert!(has(&found(&escaped), "G6"), "{:?}", found(&escaped));
    let open = format!("{YELLOW}▲{OFF}  it's bilbo read\n");
    assert!(has(&found(&open), "G6"));
}

#[test]
fn a_line_over_the_width_is_one_word_one_quoted_run_one_command_or_one_data_span() {
    let long = "a ".repeat(50);
    let quoted = format!("{RED}■{OFF}  cannot read\n   \"/home/me/{long}x\":\n");
    assert!(found(&quoted).is_empty(), "{:?}", found(&quoted));
    let two =
        format!("{RED}■{OFF}  cannot read\n   '/home/me/{long}x' and then '/home/me/{long}y'\n");
    assert!(has(&found(&two), "G7"), "{:?}", found(&two));
    let named = Baseline {
        data: &["/home/me/aaaaaaaaaa"],
        ..base(Family::Message)
    };
    let padded = format!(
        "{RED}■{OFF}  cannot read\n   /home/me/aaaaaaaaaa and some other words that go on and on until the width is spent here\n"
    );
    assert!(has(&check(&padded, &named), "G7"));
}

#[test]
fn a_usage_section_lifts_the_command_and_the_period_rules_only() {
    let wide = "word ".repeat(19);
    let usage =
        format!("{RED}■{OFF}  missing <query>\n   {DIM}usage: bilbo recall {wide}{PLAIN_OFF}\n");
    assert!(has(&found(&usage), "G7"), "{:?}", found(&usage));
    let raw = format!(
        "{RED}■{OFF}  missing <query>\n   {DIM}usage: bilbo recall (os error 2){PLAIN_OFF}\n"
    );
    assert!(has(&found(&raw), "OS error"), "{:?}", found(&raw));
    let (text, usage_base) = real("usage-unknown-verb");
    assert!(check(&text, usage_base).is_empty());
}

#[test]
fn a_messages_section_holds_until_a_fact_or_a_heading() {
    let (text, mixed) = real("derive-dry-run-untrusted-off");
    assert!(check(&text, mixed).is_empty(), "{:?}", check(&text, mixed));
    let detail = "   \x1b[2mderive.enabled is false\x1b[22m";
    assert!(text.contains(detail), "{text:?}");
    let no_indent = text.replacen(detail, "\x1b[2mderive.enabled is false\x1b[22m", 1);
    assert!(
        check(&no_indent, mixed)
            .iter()
            .any(|fault| fault.contains("G3")),
        "{:?}",
        check(&no_indent, mixed)
    );
}

#[test]
fn a_mixed_sections_lines_are_told_apart_by_their_decoded_text() {
    let mixed = base(Family::Mixed);
    let ok =
        format!("{DIM}○{PLAIN_OFF}  derive is off\n   {DIM}derive.enabled is false{PLAIN_OFF}\n");
    assert!(check(&ok, &mixed).is_empty(), "{:?}", check(&ok, &mixed));
    let early =
        format!("{DIM}○{PLAIN_OFF}  derive is off\n{DIM}  derive.enabled is false{PLAIN_OFF}\n");
    assert!(
        has(&check(&early, &mixed), "G3"),
        "{:?}",
        check(&early, &mixed)
    );
}

#[test]
fn setups_report_locates_its_label_column() {
    let (text, report) = real("setup-report");
    assert!(
        check(&text, report).is_empty(),
        "{:?}",
        check(&text, report)
    );
    let row = "\x1b[32m◆\x1b[39m  \x1b[32mAgents' notes     \x1b[39m  Created ~/notes";
    assert!(text.contains(row));
    let whole = text.replacen(
        row,
        "\x1b[32m◆\x1b[39m  \x1b[32mAgents' notes       Created ~/notes\x1b[39m",
        1,
    );
    assert!(
        !check(&whole, report).is_empty(),
        "the whole row in the label's colour"
    );
    let bare = text.replacen(
        row,
        "\x1b[32m◆\x1b[39m  Agents' notes       Created ~/notes",
        1,
    );
    assert!(!check(&bare, report).is_empty(), "a label with no colour");
    let short = text.replacen(
        row,
        "\x1b[32m◆\x1b[39m  \x1b[32mAgents' notes\x1b[39m  Created ~/notes",
        1,
    );
    assert!(
        !check(&short, report).is_empty(),
        "a label column that ends elsewhere"
    );
    let wrong = text.replacen(
        row,
        "\x1b[32m◆\x1b[39m  \x1b[34mAgents' notes     \x1b[39m  Created ~/notes",
        1,
    );
    assert!(
        !check(&wrong, report).is_empty(),
        "a label in another colour"
    );
    let summary = text.split("\n\n").nth(1).expect("the summary");
    let alone = |row: &str| format!("{row}\n\n{summary}");
    assert!(check(&alone(row), report).is_empty(), "one row, as it is");
    let whole_alone =
        alone("\x1b[32m◆\x1b[39m  \x1b[32mAgents' notes       Created ~/notes\x1b[39m");
    assert!(
        !check(&whole_alone, report).is_empty(),
        "one row, whole in the label's colour"
    );
    let unlabelled = alone("\x1b[32m◆\x1b[39m  Agents' notes       Created ~/notes");
    assert!(
        !check(&unlabelled, report).is_empty(),
        "one row, no label colour"
    );
    let dim_label = alone("\x1b[32m◆\x1b[39m  \x1b[2mAgents' notes     \x1b[22m  Created ~/notes");
    assert!(
        !check(&dim_label, report).is_empty(),
        "one row, a dim label on a done mark"
    );
    let styled_sentence = alone(
        "\x1b[32m◆\x1b[39m  \x1b[32mAgents' notes     \x1b[39m  \x1b[1mCreated\x1b[22m ~/notes",
    );
    assert!(
        !check(&styled_sentence, report).is_empty(),
        "one row, a bold word in the sentence"
    );
}

fn setups_report(steps: &[(&'static str, bilbo_setup::report::Status, &str)]) -> String {
    use bilbo_cli::setup::plan::Case;
    use bilbo_cli::setup::screen::{Place, Scheduler};
    use bilbo_cli::setup::view::{KeyLine, Person, sentences};
    use bilbo_setup::report::Report;
    let mut report = Report::default();
    for (step, status, detail) in steps {
        report.push(step, *status, (*detail).to_owned());
    }
    let person = Person {
        notes: "~/notes".to_owned(),
        notes_made: true,
        notes_followed: false,
        refresh: 10,
        derive: 30,
        scheduler: Scheduler::Found,
        home: std::path::PathBuf::from("/home/me"),
        model: Case::Sends,
        key: Some(KeyLine::Saved(Place::Keychain)),
        found: vec!["claude"],
    };
    let painted = bilbo_cli::console::view::View {
        columns: 80,
        home: None,
        ..bilbo_cli::console::view::View::HUMAN
    };
    format!("{}\n", sentences(&report, &person, &painted).join("\n"))
}

#[test]
fn the_report_of_a_failed_step_passes_its_bold_tally() {
    use bilbo_setup::report::Status;
    let text = setups_report(&[
        ("notes", Status::Installed, "made /home/me/notes"),
        ("claude", Status::Installed, "bilbo@bilbo"),
        (
            "refresh-timer",
            Status::Failed,
            "launchctl bootstrap failed",
        ),
        ("derive-timer", Status::Installed, "every 30m"),
    ]);
    assert!(text.contains("\x1b[1m"), "the tally is bold: {text:?}");
    assert!(
        text.contains("steps failed") || text.contains("step failed"),
        "{text:?}"
    );
    let faults = check(&text, &base(Family::Report));
    assert!(faults.is_empty(), "{faults:?}");
    let plain_label = text.replacen("\x1b[31m", "", 1);
    assert!(!check(&plain_label, &base(Family::Report)).is_empty());
}

#[test]
fn a_wrapped_sentence_of_the_report_continues_at_the_sentence_column() {
    use bilbo_setup::report::Status;
    let long = "launchctl bootstrap failed after it waited for the agent to load and the agent never answered in time";
    let text = setups_report(&[
        ("notes", Status::Installed, "made /home/me/notes"),
        ("refresh-timer", Status::Failed, long),
    ]);
    let lines: Vec<&str> = text.lines().collect();
    let wrapped = lines
        .iter()
        .position(|line| line.starts_with(&" ".repeat(23)))
        .expect("a continuation");
    let report = base(Family::Report);
    assert!(
        check(&text, &report).is_empty(),
        "{:?}",
        check(&text, &report)
    );
    let mut shifted: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
    shifted[wrapped].insert(0, ' ');
    let shifted = format!("{}\n", shifted.join("\n"));
    assert!(
        !check(&shifted, &report).is_empty(),
        "a continuation one column off"
    );
    let mut early: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
    early[wrapped] = early[wrapped].trim_start().to_owned();
    let early = format!("{}\n", early.join("\n"));
    assert!(
        !check(&early, &report).is_empty(),
        "a continuation with no indent"
    );
    let first = lines
        .iter()
        .position(|line| line.contains("Created"))
        .expect("a row");
    let mut extra: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
    extra[first] = extra[first].replacen("  Created", "   Created", 1);
    let extra = format!("{}\n", extra.join("\n"));
    assert!(
        !check(&extra, &report).is_empty(),
        "an extra space before the sentence"
    );
}

#[test]
fn the_origin_is_found_after_the_whole_rendered_value() {
    let (text, config) = real("config-output");
    let default = "\x1b[2m(default)\x1b[22m";
    let whole = text.replacen(default, "\x1b[2m(/tmp/a  (old)/config.toml:5)\x1b[22m", 1);
    assert!(
        check(&whole, config).is_empty(),
        "{:?}",
        check(&whole, config)
    );
    let cut = text.replacen(default, "\x1b[2m(/tmp/a\x1b[22m  (old)/config.toml:5)", 1);
    assert!(
        !check(&cut, config).is_empty(),
        "the origin split inside a file name"
    );
    let quoted = text.replacen(
        "\"/home/u/.local/share/bilbo/store\"  \x1b[2m(default)\x1b[22m",
        "\"/a  (b)\"  \x1b[2m(default)\x1b[22m",
        1,
    );
    assert!(
        check(&quoted, config).is_empty(),
        "{:?}",
        check(&quoted, config)
    );
}

#[test]
fn the_config_listing_dims_its_last_field_exactly() {
    let (text, config) = real("config-output");
    assert!(
        check(&text, config).is_empty(),
        "{:?}",
        check(&text, config)
    );
    let undimmed = text.replace("\x1b[2m(default)\x1b[22m", "(default)");
    assert!(!check(&undimmed, config).is_empty(), "no origin is dim");
    let inside = text.replacen(
        "\"/home/u/.local/share/bilbo/store\"",
        "\"\x1b[2m(custom)\x1b[22m\"",
        1,
    );
    assert!(
        !check(&inside, config).is_empty(),
        "a dim word inside a value"
    );
    let swapped = text.replacen(
        "\"/home/u/.local/share/bilbo/store\"  \x1b[2m(default)\x1b[22m",
        "\x1b[2m\"/home/u/.local/share/bilbo/store\"\x1b[22m  (default)",
        1,
    );
    assert!(
        !check(&swapped, config).is_empty(),
        "the value dim and the origin plain"
    );
}

#[test]
fn a_table_or_fact_rows_leading_glyph_has_its_colour() {
    let (text, entries) = real("tag-entries");
    assert!(check(&text, entries).is_empty());
    let wrong = format!("{RED}●{OFF}  {}", text);
    assert!(
        has(&check(&wrong, entries), "G4"),
        "{:?}",
        check(&wrong, entries)
    );
    let rows = format!("{BOLD}entries:{PLAIN_OFF}\n{RED}●{OFF}  covered\n");
    assert!(has(&check(&rows, &base(Family::Mixed)), "G4"));
}

#[test]
fn every_raw_os_error_on_a_line_is_checked_against_its_own_data_span() {
    let named = Baseline {
        data: &["/notes/a (os error 2).md"],
        ..base(Family::Message)
    };
    let hidden = format!(
        "{RED}■{OFF}  cannot read /notes/a (os error 2).md: Permission denied (os error 13)\n"
    );
    assert!(
        has(&check(&hidden, &named), "OS error"),
        "{:?}",
        check(&hidden, &named)
    );
    let only = format!("{RED}■{OFF}  cannot read /notes/a (os error 2).md: permission denied\n");
    assert!(
        check(&only, &named).is_empty(),
        "{:?}",
        check(&only, &named)
    );
}

#[test]
fn three_dots_end_no_prose_line() {
    assert!(has(
        &found(&format!("{DIM}○{PLAIN_OFF}  nothing matched...\n")),
        "G8"
    ));
    let named = Baseline {
        data: &["wait for..."],
        ..base(Family::Message)
    };
    assert!(check(&format!("{BLUE}●{OFF}  asked: wait for...\n"), &named).is_empty());
}

#[test]
fn the_c1_controls_are_no_palette() {
    let records = base(Family::Records);
    assert!(has(&check("x\u{9b}2Jy\n", &records), "G1"));
    assert!(has(&check("x\u{85}y\n", &records), "G1"));
    let (text, base) = real("read-claude-page");
    assert!(check(&text, base).is_empty());
    assert!(has(&check(&format!("\u{9b}2J{text}"), base), "G1"));
}

#[test]
fn the_folders_names_are_read_whole_and_a_bad_one_is_reported() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let items = || -> Vec<std::io::Result<OsString>> {
        vec![
            Ok(OsString::from("b.human.ansi")),
            Ok(OsString::from("a.human.ansi")),
            Ok(OsString::from("a.txt")),
        ]
    };
    assert_eq!(baseline_names(items()).expect("names"), ["a", "b"]);
    let mut failing = items();
    failing.push(Err(std::io::Error::other("a listing error")));
    assert!(baseline_names(failing).is_err());
    let mut bad = items();
    let mut raw = vec![0xff, 0xfe];
    raw.extend_from_slice(b".human.ansi");
    bad.push(Ok(OsString::from_vec(raw)));
    let names = baseline_names(bad).expect("names");
    let listed: Vec<&str> = BASELINES.iter().map(|base| base.name).collect();
    let (unlisted, _) = mismatches(&names, &listed);
    assert_eq!(unlisted.len(), 3, "{unlisted:?}");
    assert!(unlisted.iter().any(|name| name.contains('\u{fffd}')));
}

#[test]
fn every_named_text_is_in_its_baseline_as_rendered() {
    for base in BASELINES {
        let text = fs::read_to_string(folder().join(format!("{}.human.ansi", base.name)))
            .expect("a baseline");
        let plain: String = text
            .lines()
            .map(|line| parse(line).plain)
            .collect::<Vec<_>>()
            .join("\n");
        for named in base.data {
            assert!(
                plain.contains(named),
                "{}: `{named}` is not shown",
                base.name
            );
            assert!(
                !named.ends_with(':'),
                "{}: `{named}` holds the colon bilbo writes after it",
                base.name
            );
        }
    }
}

#[test]
fn the_two_refusals_of_a_follow_are_literals_beside_their_ordinary_neighbours() {
    use bilbo_cli::console::view::View;
    use bilbo_cli::remember::save::{Refusal, Remedy};
    let config = std::path::PathBuf::from("/home/me/.config/bilbo/config.toml");
    let at = bilbo_entries::follows::Follow {
        path: std::path::PathBuf::from("/home/me/notes/garden"),
        kind: Some("markdown".to_owned()),
    };
    let long = bilbo_entries::follows::Follow {
        path: std::path::PathBuf::from(
            "/home/me/notes/garden/beds/2026-11/what-grows-in-the-south-bed-from-the-first-spring-on",
        ),
        kind: Some("markdown".to_owned()),
    };
    let tables = Refusal {
        config: config.clone(),
        reason: "it is a symbolic link".to_owned(),
        remedy: Remedy::Tables(bilbo_cli::remember::save::table(&at)),
    }
    .message();
    let inline = Refusal {
        config,
        reason: "it declares follow as an inline array".to_owned(),
        remedy: Remedy::ArrayItem(bilbo_cli::console::settings::inline_follow(&long)),
    }
    .message();
    for (name, message) in [
        ("remember-follow-refused", &tables),
        ("remember-follow-refused-inline", &inline),
    ] {
        let rendered = format!("{}\n", message.lines(&View::HUMAN).join("\n"));
        let (on_disk, literal) = real(name);
        assert_eq!(rendered, on_disk, "{name} is the verb's own refusal");
        assert!(
            check(&rendered, literal).is_empty(),
            "{name}: {:?}",
            check(&rendered, literal)
        );
        let ordinary = Baseline {
            literal: 0,
            ..base(Family::Message)
        };
        let faults = check(&rendered, &ordinary);
        assert_eq!(
            !faults.is_empty(),
            name.ends_with("inline"),
            "{name}: {faults:?}"
        );
        let (head, rest) = rendered.split_once('\n').expect("a head");
        let neighbour = format!("{head}\n   {}\n{rest}", "word ".repeat(19));
        assert!(has(&check(&neighbour, literal), "G7"), "{name}");
    }
}

#[test]
fn the_prompts_baselines_are_a_rail_with_their_keys_in_cyan() {
    for name in [
        "remember-prompt",
        "remember-prompt-path",
        "remember-prompt-refused",
        "remember-prompt-done",
    ] {
        let (text, rail) = real(name);
        assert_eq!(rail.family, Family::Rail, "{name}");
        assert!(
            check(&text, rail).is_empty(),
            "{name}: {:?}",
            check(&text, rail)
        );
    }
    let (text, rail) = real("remember-prompt");
    assert!(text.contains("\x1b[36mEnter\x1b[39m"));
    for (wrong, why) in [
        (
            text.replacen("\x1b[36mEnter\x1b[39m", "\x1b[32mEnter\x1b[39m", 1),
            "a green key",
        ),
        (
            text.replacen("\x1b[36mEnter\x1b[39m", "\x1b[36mEntry\x1b[39m", 1),
            "a cyan word that is no key",
        ),
        (
            text.replacen("\x1b[36m│\x1b[39m", "\x1b[32m│\x1b[39m", 1),
            "a green bar",
        ),
        (
            text.replacen("\x1b[32m◉\x1b[39m", "\x1b[34m◉\x1b[39m", 1),
            "a blue control",
        ),
        (
            text.replacen("\x1b[36m◈\x1b[39m", "\x1b[34m◈\x1b[39m", 1),
            "a blue lead",
        ),
    ] {
        assert_ne!(wrong, text, "{why}");
        assert!(!check(&wrong, rail).is_empty(), "{why}");
    }
    let (text, rail) = real("remember-prompt-refused");
    let green = text.replacen("\x1b[33m▲\x1b[39m", "\x1b[32m▲\x1b[39m", 1);
    assert!(!check(&green, rail).is_empty(), "a green warning lead");
}

#[test]
fn a_rows_kind_is_told_by_its_question_before_the_colour_rules_apply() {
    let rail = base(Family::Rail);
    let keys_choose = format!(
        "{CYAN}←→{OFF} {DIM}choose{PLAIN_OFF}{DIM} · {PLAIN_OFF}{CYAN}enter{OFF} {DIM}continue{PLAIN_OFF}"
    );
    let second = format!(
        "{CYAN}◈{OFF}  Search your own notes too?\n{CYAN}│{OFF}  {DIM}○{PLAIN_OFF} Yes / {GREEN}◉{OFF} No\n{CYAN}└{OFF}  {keys_choose}\n"
    );
    assert!(
        check(&second, &rail).is_empty(),
        "{:?}",
        check(&second, &rail)
    );
    let blue = second.replace(&format!("{GREEN}◉{OFF}"), &format!("{BLUE}◉{OFF}"));
    assert!(!check(&blue, &rail).is_empty(), "a blue second option");
    let path = format!(
        "{CYAN}◈{OFF}  Which file or folder?\n{CYAN}│{OFF}  ◉ notes.md\n{CYAN}└{OFF}  {CYAN}Enter{OFF} {DIM}keep{PLAIN_OFF}{DIM} · {PLAIN_OFF}{CYAN}Esc{OFF} {DIM}clear{PLAIN_OFF}\n"
    );
    assert!(check(&path, &rail).is_empty(), "{:?}", check(&path, &rail));
    let refused = format!(
        "{YELLOW}▲{OFF}  What is your Anthropic API key?\n{YELLOW}│{OFF}  ***\n{YELLOW}└{OFF}  {YELLOW}The key contains a space. Use Backspace to correct it.{OFF}\n"
    );
    assert!(
        check(&refused, &rail).is_empty(),
        "{:?}",
        check(&refused, &rail)
    );
    let green_text = refused.replace(&format!("{YELLOW}The key"), &format!("{GREEN}The key"));
    assert!(
        !check(&green_text, &rail).is_empty(),
        "a green sentence on the corner"
    );
}

#[test]
fn a_block_gives_its_bars_their_colour_and_each_key_its_style() {
    let (text, rail) = real("remember-prompt");
    assert!(check(&text, rail).is_empty());
    for (wrong, why) in [
        (
            text.replacen("\x1b[36m│\x1b[39m", "\x1b[33m│\x1b[39m", 1),
            "a yellow bar inside the open choice block",
        ),
        (
            text.replacen("\x1b[36m│\x1b[39m", "\x1b[31m│\x1b[39m", 1),
            "a red bar inside the open choice block",
        ),
        (
            text.replacen("\x1b[36mEnter\x1b[39m", "Enter", 1),
            "an unpainted key",
        ),
        (
            text.replacen("\x1b[36mEsc\x1b[39m", "\x1b[2mEsc\x1b[22m", 1),
            "a dim key",
        ),
    ] {
        assert_ne!(wrong, text, "{why}");
        assert!(!check(&wrong, rail).is_empty(), "{why}");
    }
}

fn an_id(token: &str) -> bool {
    token.len() == 26
        && token
            .chars()
            .all(|ch| ch.is_ascii_digit() || (ch.is_ascii_uppercase() && !"ILOU".contains(ch)))
}

fn outside_looking(token: &str) -> bool {
    let leads = [
        "/",
        "~/",
        "file:",
        "tag:",
        "note:",
        "summary:",
        "forgotten:",
        "http://",
        "https://",
    ];
    (leads.iter().any(|lead| token.starts_with(lead)) && token.len() > 2) || an_id(token)
}

fn unnamed_in(name: &str, data: &[&str]) -> Vec<String> {
    let mut unnamed = Vec::new();
    let text = fs::read_to_string(folder().join(format!("{name}.human.ansi"))).expect("a baseline");
    for line in text.lines() {
        let plain = parse(line).plain;
        let mask = data_mask(&plain, data);
        let mut at = 0;
        for token in plain.split(' ') {
            let width = token.chars().count();
            let punctuation = |c: char| matches!(c, '\'' | '"' | '(' | ')' | ',' | '.' | ':' | ';');
            let bare = token.trim_matches(punctuation);
            let lead = token.chars().take_while(|c| punctuation(*c)).count();
            let from = at + lead;
            let covered = (from..from + bare.chars().count())
                .all(|index| mask.get(index).copied().unwrap_or(false));
            if outside_looking(bare) && !covered {
                unnamed.push(format!("{name}: `{bare}`"));
            }
            at += width + 1;
        }
    }
    unnamed
}

#[test]
fn every_outside_looking_text_of_a_baseline_is_named_as_its_data() {
    let mut unnamed = Vec::new();
    for base in BASELINES {
        if matches!(base.family, Family::Records | Family::Config) {
            continue;
        }
        unnamed.extend(unnamed_in(base.name, base.data));
    }
    assert!(unnamed.is_empty(), "{}", unnamed.join("\n"));
}

fn registration_faults(name: &str, registered: &[&str]) -> Vec<String> {
    let fixtures = outside::of(name);
    let mut faults = Vec::new();
    for value in fixtures {
        if !registered.contains(value) {
            faults.push(format!(
                "{name}: the fixture shows `{value}`, which is not registered whole"
            ));
        }
    }
    for value in registered {
        if !fixtures.contains(value) {
            faults.push(format!(
                "{name}: `{value}` is registered and no fixture shows it"
            ));
        }
    }
    faults
}

#[test]
fn every_registration_is_the_list_of_the_values_its_fixture_shows() {
    let mut faults = Vec::new();
    for base in BASELINES {
        faults.extend(registration_faults(base.name, base.data));
    }
    for (name, _) in outside::VALUES {
        if !BASELINES.iter().any(|base| base.name == *name) {
            faults.push(format!("{name}: a fixture's values and no baseline"));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn every_outside_value_a_fixture_shows_stands_in_its_baseline_whole() {
    let mut faults = Vec::new();
    for (name, values) in outside::VALUES {
        let text =
            fs::read_to_string(folder().join(format!("{name}.human.ansi"))).expect("a baseline");
        let plain: String = text
            .lines()
            .map(|line| parse(line).plain)
            .collect::<Vec<_>>()
            .join("\n");
        for value in *values {
            if !stands_whole(&plain, value, remembers_a_page(name)) {
                faults.push(format!("{name}: `{value}`"));
            }
        }
    }
    assert!(
        faults.is_empty(),
        "not shown as a whole field:\n{}",
        faults.join("\n")
    );
}

fn remembers_a_page(name: &str) -> bool {
    name.starts_with("remember-page") || name.starts_with("remember-lines")
}

fn stands_whole(plain: &str, value: &str, page_message: bool) -> bool {
    const ENDS: [&str; 9] = [
        " and ", " in ", " with ", " or ", " to ", " is ", " (", " ·", "  ",
    ];
    const PAGE_ENDS: [&str; 2] = [" as ", " again:"];
    plain.lines().any(|line| {
        line.match_indices(value).any(|(at, _)| {
            let before = line[..at].chars().next_back();
            let after = &line[at + value.len()..];
            before.is_none_or(|ch| ch == ' ' || ch == '(' || ch == '"')
                && (after.trim_start().is_empty()
                    || after.trim_start().starts_with('│')
                    || after.starts_with([',', ';', ')', ':', '"'])
                    || (after.starts_with('/') && after[1..].trim_start().is_empty())
                    || (after.starts_with('.')
                        && (after.len() == 1 || after[1..].starts_with(' ')))
                    || ENDS.iter().any(|end| after.starts_with(end))
                    || (page_message && PAGE_ENDS.iter().any(|end| after.starts_with(end))))
        })
    })
}

#[test]
fn a_value_is_a_whole_field_only_between_the_frames_own_separators() {
    assert!(stands_whole("│  ◼ ~/Field Notes", "~/Field Notes", false));
    assert!(stands_whole(
        "Search your notes in ~/vault and ~/Field Notes, and never",
        "~/Field Notes",
        false
    ));
    assert!(stands_whole("in ~/Field Notes.", "~/Field Notes", false));
    assert!(!stands_whole(
        "│  ◼ ~/Field Notes archive",
        "~/Field Notes",
        false
    ));
    assert!(!stands_whole("│  ◼ x~/Field Notes", "~/Field Notes", false));
    assert!(!stands_whole(
        "│  ◼ ~/Field Notes/inner",
        "~/Field Notes",
        false
    ));
    assert!(!stands_whole(
        "│  ◼ ~/Field Notes as archived",
        "~/Field Notes",
        false
    ));
    assert!(stands_whole(
        "kept ~/Field Notes as archived",
        "~/Field Notes",
        true
    ));
}

#[test]
fn a_registration_cut_short_or_left_out_is_found_against_the_fixtures_own_values() {
    for (name, values) in outside::VALUES {
        assert!(registration_faults(name, values).is_empty(), "{name}");
        for left in 0..values.len() {
            let fewer: Vec<&str> = values
                .iter()
                .enumerate()
                .filter(|(at, _)| *at != left)
                .map(|(_, value)| *value)
                .collect();
            assert!(
                !registration_faults(name, &fewer).is_empty(),
                "{name} without `{}`",
                values[left]
            );
        }
        for (at, value) in values.iter().enumerate() {
            if let Some((head, _)) = value.split_once(' ') {
                let mut cut: Vec<&str> = values.to_vec();
                cut[at] = head;
                assert!(
                    !registration_faults(name, &cut).is_empty(),
                    "{name}: `{value}` cut to `{head}`"
                );
            }
        }
    }
}

fn rows_of(question: &str, rows: &[String], keys: &str) -> String {
    let mut text = format!("{CYAN}◈{OFF}  {question}\n");
    for row in rows {
        text.push_str(row);
        text.push('\n');
    }
    text.push_str(&format!("{CYAN}└{OFF}  {keys}\n"));
    text
}

fn keys_of(view: &bilbo_cli::console::view::View) -> String {
    bilbo_cli::console::frame::keys_line(
        view,
        &[
            ("↑↓", "move"),
            ("space", "check or uncheck"),
            ("enter", "continue"),
        ],
    )
}

fn add_row_at_rest() -> String {
    format!("{CYAN}│{OFF}  \x1b[2m+ Add a folder\x1b[22m")
}

#[test]
fn a_checked_row_a_production_function_drew_is_a_control_and_its_label_is_no_second_option() {
    use bilbo_cli::console::frame::{Asking, list_row};
    let view = bilbo_cli::console::view::View::HUMAN;
    let rail = base(Family::Rail);
    let question = "Which folders should bilbo search?";
    let rows = |label: &str| {
        vec![
            list_row(&view, Asking::Open, true, label, true),
            list_row(&view, Asking::Open, false, "~/Field Notes", false),
            add_row_at_rest(),
        ]
    };
    for label in ["~/vault", "~/beds / ◉ seed", "~/ ◉seed"] {
        let text = rows_of(question, &rows(label), &keys_of(&view));
        assert!(
            check(&text, &rail).is_empty(),
            "{label}: {:?}",
            check(&text, &rail)
        );
    }
    let drawn = rows("~/beds / ◉ seed");
    let blue = rows_of(
        question,
        &[
            drawn[0].replacen("\x1b[32m", "\x1b[34m", 1),
            drawn[1].clone(),
            drawn[2].clone(),
        ],
        &keys_of(&view),
    );
    assert!(!check(&blue, &rail).is_empty(), "a blue checked folder");
    let radio_glyph = rows_of(
        question,
        &[
            drawn[0].replacen("◼", "◉", 1),
            drawn[1].clone(),
            drawn[2].clone(),
        ],
        &keys_of(&view),
    );
    assert!(
        !check(&radio_glyph, &rail).is_empty(),
        "a radio glyph in a question of checks"
    );
}

#[test]
fn only_a_yes_no_question_has_a_second_option_and_it_is_checked() {
    use bilbo_cli::console::frame::{Asking, yes_no_row};
    let view = bilbo_cli::console::view::View::HUMAN;
    let rail = base(Family::Rail);
    let question = "Should a model write notes about your sessions?";
    let keys = bilbo_cli::console::frame::keys_line(&view, &[("Enter", "choose")]);
    let row = yes_no_row(&view, Asking::Open, false, ("Yes", "No"));
    let text = rows_of(question, std::slice::from_ref(&row), &keys);
    assert!(check(&text, &rail).is_empty(), "{:?}", check(&text, &rail));
    let dull = row.replacen("\x1b[32m◉", "\x1b[34m◉", 1);
    assert_ne!(dull, row);
    assert!(
        !check(&rows_of(question, &[dull], &keys), &rail).is_empty(),
        "the chosen second option in a colour that is not green"
    );
    let both = row.replacen("○", "◉", 1);
    assert!(
        !check(&rows_of(question, &[both], &keys), &rail).is_empty(),
        "two chosen options"
    );
}

#[test]
fn each_control_position_has_its_glyph_and_its_colour() {
    let (text, rail) = real("remember-prompt");
    for (wrong, why) in [
        (
            text.replacen("\x1b[32m◉\x1b[39m", "\x1b[32m●\x1b[39m", 1),
            "a green dot where the chosen control stands",
        ),
        (
            text.replacen("\x1b[2m○ A note written", "\x1b[2m● A note written", 1),
            "a dim dot where an unchosen control stands",
        ),
        (
            text.replacen("\x1b[32m◉\x1b[39m", "\x1b[32m◼\x1b[39m", 1),
            "a checkbox among a choice's radio controls",
        ),
        (
            text.replacen("\x1b[32m◉\x1b[39m", "\x1b[32m+\x1b[39m", 1),
            "a green plus where the chosen control stands",
        ),
        (
            text.replacen("\x1b[32m◉\x1b[39m", "\x1b[36m+\x1b[39m", 1),
            "a cyan plus where the chosen control stands: the add row is the folders' alone",
        ),
        (
            text.replacen("\x1b[2m○ A file", "\x1b[2m+ A file", 1),
            "a plus where an unchosen control stands",
        ),
    ] {
        assert_ne!(wrong, text, "{why}");
        assert!(!check(&wrong, rail).is_empty(), "{why}");
    }
}

#[test]
fn a_refusals_bar_stays_yellow_on_the_line_that_is_dim_as_a_whole() {
    let (text, rail) = real("remember-prompt-refused");
    let bar = "\x1b[33m│\x1b[39m  \x1b[2m'~/x'";
    assert!(text.contains(bar), "{text:?}");
    let dim = text.replacen(bar, "\x1b[2m│\x1b[22m  \x1b[2m'~/x'", 1);
    assert!(!check(&dim, rail).is_empty(), "a dim bar in the open block");
}

#[test]
fn a_refusals_block_keeps_its_yellow_bar_and_corner() {
    let (text, rail) = real("remember-prompt-refused");
    let bar = "\x1b[33m│\x1b[39m  ~/x";
    assert!(text.contains(bar), "{text:?}");
    let red = text.replacen(bar, "\x1b[31m│\x1b[39m  ~/x", 1);
    assert!(
        !check(&red, rail).is_empty(),
        "a red bar before the typed path"
    );
    let corner = text.replacen("\x1b[33m└\x1b[39m", "\x1b[36m└\x1b[39m", 1);
    assert!(
        !check(&corner, rail).is_empty(),
        "a cyan corner in a refused block"
    );
}

#[test]
fn each_row_kind_production_draws_has_its_glyph_and_its_colour() {
    for (name, held, changed, why) in [
        (
            "setup-tools",
            "\x1b[32m◼\x1b[39m \x1b[2mClaude Code",
            "\x1b[36m+\x1b[39m \x1b[2mClaude Code",
            "a tool's checkbox as a cyan plus",
        ),
        (
            "setup-tools",
            "\x1b[2m◻\x1b[22m Codex",
            "\x1b[2m●\x1b[22m Codex",
            "a tool's unchecked box as a dim dot",
        ),
        (
            "setup-folders",
            "\x1b[2m+ Add a folder\x1b[22m",
            "+ Add a folder",
            "the add row at rest not dim",
        ),
        (
            "setup-folders",
            "\x1b[32m◼\x1b[39m",
            "\x1b[32m ",
            "a folder's checkbox as a green space",
        ),
        (
            "setup-folders",
            "\x1b[32m◼\x1b[39m \x1b[2m~/vault",
            "\x1b[36m+\x1b[39m \x1b[2m~/vault",
            "a folder's checkbox as a cyan plus",
        ),
        (
            "setup-folders",
            "\x1b[32m◼\x1b[39m \x1b[2m~/vault",
            "\x1b[32m \x1b[39m \x1b[2m~/vault",
            "a folder's checkbox as a green space closed before the separator",
        ),
        (
            "setup-folders",
            "\x1b[2m+ Add a folder\x1b[22m",
            "\x1b[36m+\x1b[39m Add a folder",
            "the add row at rest drawn as if it were being typed",
        ),
        (
            "setup-folders-typed-add-words",
            "\x1b[36m+\x1b[39m Add a folder",
            "\x1b[2m+ Add a folder\x1b[22m",
            "the add row with typed words drawn as if it were at rest",
        ),
        (
            "setup-folders-typing",
            "\x1b[36m+\x1b[39m ~/Fi",
            "\x1b[32m+\x1b[39m ~/Fi",
            "the add row being typed with a green plus",
        ),
        (
            "setup-folders-refused",
            "\x1b[33m▲\x1b[39m ~/nowhere",
            "\x1b[32m▲\x1b[39m ~/nowhere",
            "the refused add row's mark in green",
        ),
        (
            "setup-folders-refused",
            "\x1b[33m▲\x1b[39m ~/nowhere",
            "\x1b[33m◼\x1b[39m ~/nowhere",
            "the refused add row led by a checkbox",
        ),
        (
            "remember-prompt",
            "\x1b[32m◉\x1b[39m A note typed here",
            "\x1b[32m \x1b[39m A note typed here",
            "a radio's chosen control as a green space",
        ),
        (
            "setup-notes",
            "\x1b[2m○\x1b[22m Yes / \x1b[32m◉\x1b[39m No",
            "\x1b[2m○\x1b[22m Yes / \x1b[2m○\x1b[22m No",
            "a Yes/No pair with no chosen option",
        ),
    ] {
        let (text, base) = real(name);
        assert!(
            check(&text, base).is_empty(),
            "{name}: {:?}",
            check(&text, base)
        );
        assert!(text.contains(held), "{name} does not hold {held:?}");
        let wrong = text.replacen(held, changed, 1);
        assert!(!check(&wrong, base).is_empty(), "{why}");
    }
}

fn yellow(text: &str) -> String {
    format!("{YELLOW}{text}{OFF}")
}

fn bold(text: &str) -> String {
    format!("{BOLD}{text}{PLAIN_OFF}")
}

fn faults_of(text: &str, family: Family) -> Vec<String> {
    check(text, &base(family))
}

fn exactly(faults: &[String], rule: &str) -> bool {
    faults.len() == 1 && has(faults, rule)
}

#[test]
fn a_yellow_run_in_a_row_is_whole_lowercase_words_after_the_rows_first() {
    let row = |middle: &str| format!(" {}  {middle}  x\n{}  y\n", bold("3"), bold("11"));
    for family in [Family::Table, Family::Mixed] {
        let passing = faults_of(&row(&yellow("not found")), family);
        assert!(passing.is_empty(), "{passing:?}");
        for (text, why) in [
            (
                format!(
                    " {BOLD}{YELLOW}3{OFF}{PLAIN_OFF}  not found  x\n{}  y\n",
                    bold("11")
                ),
                "yellow on the leading number",
            ),
            (
                format!(" {}  x\n", yellow("not found")),
                "yellow on the row's first thing",
            ),
            (
                row(&format!("{}t found", yellow("no"))),
                "ends inside a word",
            ),
            (row(&yellow("Not found")), "a capital"),
            (row(&yellow("2 entries")), "a digit"),
            (row(&yellow("no entry ")), "a painted space"),
        ] {
            let faults = faults_of(&text, family);
            assert!(exactly(&faults, "G12"), "{why}: {faults:?}");
        }
    }
    for glyph in [YELLOW, CYAN] {
        let text = format!("{glyph}●{OFF}  x\n");
        let faults = faults_of(&text, Family::Table);
        assert!(exactly(&faults, "G4"), "{faults:?}");
    }
    let late = yellow("late");
    let glyph_first = faults_of(&format!("{BLUE}●{OFF}  {late}\n"), Family::Table);
    assert!(glyph_first.is_empty(), "{glyph_first:?}");
    let split = format!("id  {YELLOW}la{BOLD}te{PLAIN_OFF}{OFF}\n");
    let one_word = faults_of(&split, Family::Table);
    assert!(one_word.is_empty(), "{one_word:?}");
    let message = found(&format!("{BLUE}●{OFF}  a {} here\n", yellow("word")));
    assert!(exactly(&message, "G5"), "{message:?}");
    for name in ["remember-prompt-refused", "setup-report"] {
        let (text, base) = real(name);
        assert!(check(&text, base).is_empty(), "{name}");
    }
}

#[test]
fn a_row_with_a_yellow_run_dims_nothing() {
    let dim = |text: &str| format!("{DIM}{text}{PLAIN_OFF}");
    let glyph = format!("{DIM}◇{PLAIN_OFF}  id  {}\n", yellow("late"));
    let faults = faults_of(&glyph, Family::Table);
    assert!(exactly(&faults, "G13"), "{faults:?}");
    for family in [Family::Table, Family::Mixed] {
        let row = |last: &str| {
            format!(
                " {}  {}  {last}\n{}  y\n",
                bold("3"),
                yellow("not found"),
                bold("11")
            )
        };
        let faults = faults_of(&row(&dim("x")), family);
        assert!(exactly(&faults, "G13"), "{faults:?}");
        let plain = format!(
            " {}  not found  {}\n{}  y\n",
            bold("3"),
            dim("x"),
            bold("11")
        );
        assert!(faults_of(&plain, family).is_empty());
        assert!(faults_of(&row("x"), family).is_empty());
    }
}

#[test]
fn leading_digits_of_consecutive_rows_are_bold_and_end_at_one_column() {
    let one = |first: &str, second: &str| faults_of(&format!("{first}\n{second}\n"), Family::Table);
    let eleven = format!("{}  b", bold("11"));
    let passing = one(&format!(" {}  a", bold("3")), &eleven);
    assert!(passing.is_empty(), "{passing:?}");
    for (first, why) in [
        (
            format!("{}  a", bold("3")),
            "at the line's start over a longer one",
        ),
        (" 3  a".to_owned(), "digits that are not bold"),
        (
            format!("{}  a", bold(" 3")),
            "a bold that takes the space before",
        ),
    ] {
        let faults = one(&first, &eleven);
        assert!(exactly(&faults, "G14"), "{why}: {faults:?}");
        assert!(faults[0].starts_with("line 1:"), "{why}: {faults:?}");
    }
    let both = one("3  a", &eleven);
    assert!(exactly(&both, "G14"), "{both:?}");
    let three = format!("{}  a\n{eleven}\n{}  c\n", bold("3"), bold("12"));
    let faults = faults_of(&three, Family::Table);
    assert!(exactly(&faults, "G14"), "{faults:?}");
    assert!(faults[0].starts_with("line 1:"), "{faults:?}");
    for name in ["tag-entries", "tag-list"] {
        let (text, base) = real(name);
        let faults = check(&text, base);
        assert!(!has(&faults, "G14"), "{name}: {faults:?}");
    }
}
