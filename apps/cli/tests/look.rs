use std::fs;
use std::path::PathBuf;

const MARKS: [char; 6] = ['■', '▲', '◆', '◇', '○', '●'];
const RAIL_GLYPHS: [char; 4] = ['◈', '◉', '◼', '◻'];
const VERBS: [&str; 11] = [
    "remember", "refresh", "recall", "digest", "read", "tag", "forget", "reindex", "derive",
    "config", "setup",
];
const PLURALS: [&str; 11] = [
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
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Message,
    Table,
    Rail,
    Prompt,
    Report,
    Config,
    Records,
    Mixed,
}

struct Baseline {
    name: &'static str,
    family: Family,
    width: usize,
    literal: bool,
    data: &'static [&'static str],
}

const fn listed(name: &'static str, family: Family) -> Baseline {
    Baseline {
        name,
        family,
        width: 80,
        literal: false,
        data: &[],
    }
}

const fn with_data(name: &'static str, family: Family, data: &'static [&'static str]) -> Baseline {
    Baseline {
        name,
        family,
        width: 80,
        literal: false,
        data,
    }
}

const BASELINES: &[Baseline] = &[
    listed("config-help", Family::Records),
    listed("config-output", Family::Config),
    with_data(
        "config-set",
        Family::Message,
        &["/home/me/.config/bilbo/config.toml"],
    ),
    listed("derive-dropped", Family::Message),
    listed("derive-dry-run-rows", Family::Mixed),
    listed("derive-dry-run-summaries", Family::Mixed),
    listed("derive-dry-run-tags", Family::Mixed),
    listed("derive-dry-run-untrusted-off", Family::Mixed),
    listed("derive-dry-run-untrusted", Family::Mixed),
    listed("derive-dry-run", Family::Mixed),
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
        literal: false,
        data: &["/notes/garden/nothere.md:"],
    },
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
    listed("refresh-help", Family::Records),
    listed("refresh-nothing", Family::Message),
    listed("refresh-trouble", Family::Message),
    listed("reindex-done", Family::Message),
    listed("reindex-empty", Family::Message),
    listed("reindex-help", Family::Records),
    with_data("reindex-left-out", Family::Message, &["/s/a.seg"]),
    listed("reindex-output", Family::Message),
    listed("reindex-unread-only", Family::Message),
    listed("remember-done", Family::Message),
    listed("remember-empty-note", Family::Message),
    Baseline {
        name: "remember-follow-refused-inline",
        family: Family::Message,
        width: 80,
        literal: true,
        data: &["/home/me/.config/bilbo/config.toml"],
    },
    Baseline {
        name: "remember-follow-refused",
        family: Family::Message,
        width: 80,
        literal: true,
        data: &["/home/me/.config/bilbo/config.toml"],
    },
    listed("remember-help", Family::Records),
    listed("remember-nothing-new", Family::Message),
    listed("remember-output", Family::Message),
    listed("remember-prompt", Family::Prompt),
    with_data(
        "remember-refused-held",
        Family::Message,
        &["/notes/report shed.md", "file:/notes/old reports/shed.md"],
    ),
    listed("remember-tagged-only", Family::Message),
    listed("setup-help", Family::Records),
    listed("setup-remove", Family::Records),
    listed("setup-report", Family::Report),
    listed("setup-walk", Family::Rail),
    listed("tag-changed", Family::Message),
    listed("tag-close-failed", Family::Message),
    listed("tag-entries", Family::Table),
    listed("tag-help", Family::Records),
    listed("tag-list-one", Family::Table),
    listed("tag-list", Family::Table),
    listed("tag-none", Family::Message),
    listed("tag-unchanged", Family::Message),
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

fn bilbo_commands(line: &Parsed, mask: &[bool], faults: &mut Vec<String>) {
    let chars: Vec<char> = line.plain.chars().collect();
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
        let quotes = before.chars().filter(|ch| *ch == '\'').count();
        if quotes % 2 == 1 || before.ends_with("another ") || mask[at..end].iter().any(|flag| *flag)
        {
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

fn one_word(line: &Parsed, mask: &[bool]) -> bool {
    let indent = leading_spaces(&line.plain);
    let rest: Vec<Cell> = line.cells[indent..].to_vec();
    if rest.is_empty() {
        return true;
    }
    let text: String = rest.iter().map(|cell| cell.ch).collect();
    let bare = text.trim_end_matches(['.', ',', ':', ';', ')']);
    if !bare.contains(' ') {
        return true;
    }
    let punct = text.len() - bare.len();
    let kept = rest.len() - punct;
    if rest[..kept].iter().all(|cell| cell.style.colour == 36) {
        return true;
    }
    if bare.starts_with('\'') && bare.ends_with('\'') && bare.len() > 1 {
        return true;
    }
    mask[indent..indent + kept].iter().all(|flag| *flag)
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
    if let Some(at) = plain.find("(os error") {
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
            let literal = base.literal && !first && dim_line;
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
            if rules.g7 && !exempt && line.cells.len() > base.width && !one_word(&line, &mask) {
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
                if end.ends_with('.')
                    && !end.ends_with("...")
                    && !mask.get(last).copied().unwrap_or(false)
                {
                    faults.push("G8: the line ends in a period".to_owned());
                }
            }
            if rules.g9 && !exempt {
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
    let mut at = 0;
    while at < lines.len() {
        let parsed = parse(lines[at]);
        let first = parsed.plain.chars().next().is_some_and(is_mark);
        if first {
            let mut end = at + 1;
            while end < lines.len() && lines[end].starts_with(' ')
                || end < lines.len() && lines[end].is_empty()
            {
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
        colours(&parsed, false, &mut faults);
        number_before_plural(&parsed.plain, &mask, &mut faults);
        out.extend(
            faults
                .into_iter()
                .map(|fault| format!("line {}: {fault}", at + 1)),
        );
        at += 1;
    }
}

fn check_rail(lines: &[&str], base: &Baseline, out: &mut Vec<String>) {
    for (number, raw) in lines.iter().enumerate() {
        let at = number + 1;
        let line = parse(raw);
        let mut faults = Vec::new();
        let whole_dim = all_dim(&line.cells);
        for cell in &line.cells {
            if !(is_mark(cell.ch) || RAIL_GLYPHS.contains(&cell.ch)) {
                continue;
            }
            if whole_dim && cell.style.dim {
                continue;
            }
            if !coloured_right(cell) {
                faults.push(format!("G4: the glyph `{}` has the wrong colour", cell.ch));
            }
        }
        for (from, to, style) in runs(&line.cells) {
            if style.colour == 35 {
                faults.push("G5: magenta never appears".to_owned());
            }
            if style.colour == 36 {
                let text = text_of(&line.cells, from, to);
                let frame = text.chars().all(|ch| "┌│└├╮╯─ ◈".contains(ch));
                if !frame && !text.trim_start().starts_with("bilbo ") && to - from > 3 {
                    faults.push(format!("G5: the cyan run `{text}` is no command"));
                }
            }
        }
        if line.cells.len() > 80 {
            faults.push(format!("G7: a rail line of {} columns", line.cells.len()));
        }
        let _ = base;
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

fn check(text: &str, base: &Baseline) -> Vec<String> {
    let lines: Vec<&str> = text
        .strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .collect();
    let mut out = Vec::new();
    match base.family {
        Family::Message => message_lines(&lines, base, &MESSAGE, false, &mut out),
        Family::Prompt => message_lines(
            &lines,
            base,
            &Rules {
                g6: false,
                g7: false,
                g8: false,
                g9: false,
                g11: false,
                ..MESSAGE
            },
            false,
            &mut out,
        ),
        Family::Report => message_lines(
            &lines,
            base,
            &Rules {
                g3: false,
                g7: false,
                g8: false,
                g11: false,
                ..MESSAGE
            },
            true,
            &mut out,
        ),
        Family::Mixed => check_mixed(&lines, base, &mut out),
        Family::Rail => check_rail(&lines, base, &mut out),
        Family::Table => {
            for (number, raw) in lines.iter().enumerate() {
                let line = parse(raw);
                let mut faults = Vec::new();
                colours(&line, false, &mut faults);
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
        }
        Family::Config => {
            for (number, raw) in lines.iter().enumerate() {
                let line = parse(raw);
                out.extend(
                    line.faults
                        .iter()
                        .map(|fault| format!("line {}: {fault}", number + 1)),
                );
                for (from, to, style) in runs(&line.cells) {
                    let text = text_of(&line.cells, from, to);
                    if style.colour != 0 || style.bold {
                        out.push(format!(
                            "line {}: only the origin is styled, not `{text}`",
                            number + 1
                        ));
                    }
                    if style.dim && !(text.starts_with('(') && text.ends_with(')')) {
                        out.push(format!(
                            "line {}: the dim run `{text}` is no origin",
                            number + 1
                        ));
                    }
                }
            }
        }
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

fn files() -> Vec<String> {
    let mut found: Vec<String> = fs::read_dir(folder())
        .expect("the baselines' folder")
        .flatten()
        .filter_map(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_suffix(".human.ansi"))
                .map(str::to_owned)
        })
        .collect();
    found.sort();
    found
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
        "{RED}■{OFF}  cannot save the follow\n   {DIM}[[follow]]{PLAIN_OFF}\n   {DIM}{long} and more{PLAIN_OFF}\n   {DIM}run bilbo refresh now{PLAIN_OFF}\n"
    );
    let literal = Baseline {
        literal: true,
        ..base(Family::Message)
    };
    assert!(
        check(&text, &literal).is_empty(),
        "{:?}",
        check(&text, &literal)
    );
    let ordinary = check(&text, &base(Family::Message));
    assert!(has(&ordinary, "G7"), "{ordinary:?}");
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
fn the_numbered_prompt_is_held_to_its_own_row() {
    let text = format!(
        "{BLUE}●{OFF}  What should bilbo keep?\n   1  a note typed here\n   2  a note written in the editor\n   3  a file or folder\n   {DIM}Type 1, 2 or 3, then Enter. An empty answer keeps nothing.{PLAIN_OFF}\n"
    );
    let prompt = base(Family::Prompt);
    assert!(
        check(&text, &prompt).is_empty(),
        "{:?}",
        check(&text, &prompt)
    );
    let indented = text.replace("   2  a note", "  2  a note");
    assert!(has(&check(&indented, &prompt), "G3"));
    let as_message = check(&text, &base(Family::Message));
    assert_eq!(
        as_message
            .iter()
            .filter(|fault| fault.contains("G8"))
            .count(),
        2,
        "{as_message:?}"
    );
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
    let rail = format!("┌  Which?\n{DIM}▲  refused{PLAIN_OFF}\n└\n");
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
