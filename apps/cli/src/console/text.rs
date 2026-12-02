const UNITS: [&str; 3] = ["KiB", "MiB", "GiB"];

pub fn group(number: u64) -> String {
    let digits = number.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

pub fn noun<'a>(number: u64, one: &'a str, many: &'a str) -> &'a str {
    if number == 1 { one } else { many }
}

pub fn count(number: u64, one: &str, many: &str) -> String {
    format!("{} {}", group(number), noun(number, one, many))
}

pub fn size(bytes: u64) -> String {
    let bytes = u128::from(bytes);
    let Some(shift) = (1..=3)
        .rev()
        .map(|step| step * 10)
        .find(|shift| bytes >= 1 << shift)
    else {
        return count(bytes as u64, "byte", "bytes");
    };
    let unit = UNITS[(shift / 10 - 1) as usize];
    let divisor = 1u128 << shift;
    let tenths = (bytes * 10 + divisor / 2) / divisor;
    if tenths < 100 {
        format!("{}.{} {unit}", tenths / 10, tenths % 10)
    } else {
        format!("{} {unit}", group(((bytes + divisor / 2) / divisor) as u64))
    }
}

pub fn span(millis: u64) -> String {
    let seconds = millis / 1000;
    match seconds {
        0..=9 => format!("{}.{}s", seconds, millis % 1000 / 100),
        10..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m {}s", seconds / 60, seconds % 60),
        _ => format!("{}h {}m", seconds / 3600, seconds % 3600 / 60),
    }
}

fn quoted(chars: &[char], at_start: bool) -> Vec<bool> {
    let mut inside = vec![false; chars.len()];
    let mut i = 0;
    while i < chars.len() {
        let quote = chars[i];
        let opens = (quote == '\'' || quote == '"')
            && if i == 0 {
                at_start
            } else {
                matches!(chars[i - 1], ' ' | '(' | '=')
            };
        let close = if opens { closing(chars, i) } else { None };
        match close {
            Some(end) => {
                inside[i..=end].fill(true);
                i = end + 1;
            }
            None => i += 1,
        }
    }
    inside
}

fn closing(chars: &[char], open: usize) -> Option<usize> {
    let quote = chars[open];
    let mut k = open + 1;
    let mut backslashes = 0;
    while k < chars.len() {
        let c = chars[k];
        if c == quote {
            if quote == '\'' {
                if chars[k + 1..].starts_with(&['\\', '\'', '\'']) {
                    k += 4;
                    continue;
                }
                return Some(k);
            }
            if backslashes % 2 == 0 {
                return Some(k);
            }
        }
        backslashes = if c == '\\' { backslashes + 1 } else { 0 };
        k += 1;
    }
    None
}

pub fn home(text: &str, home: Option<&str>) -> String {
    let home: Vec<char> = match home.map(|home| home.trim_end_matches('/')) {
        Some(home) if home.starts_with('/') => home.chars().collect(),
        _ => return text.to_owned(),
    };
    let chars: Vec<char> = text.chars().collect();
    let inside = quoted(&chars, true);
    let mut shortened = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let after = i + home.len();
        let shortens = chars[i..].starts_with(&home)
            && !inside[i..after].contains(&true)
            && (i == 0 || matches!(chars[i - 1], ' ' | '('))
            && match chars.get(after) {
                None | Some('/' | ' ') => true,
                Some(':') => chars.get(after + 1).is_none_or(|c| *c == ' '),
                Some(_) => false,
            };
        if shortens {
            shortened.push('~');
            i = after;
        } else {
            shortened.push(chars[i]);
            i += 1;
        }
    }
    shortened
}

/// A whole path: shortened only when it is the home or goes on from it after a `/`.
pub fn home_path(path: &str, home: Option<&str>) -> String {
    let Some(home) = home
        .map(|home| home.trim_end_matches('/'))
        .filter(|home| home.starts_with('/'))
    else {
        return path.to_owned();
    };
    match path.strip_prefix(home) {
        Some("") => "~".to_owned(),
        Some(rest) if rest.starts_with('/') => format!("~{rest}"),
        _ => path.to_owned(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part<'a> {
    Words(&'a str),
    Whole(&'a str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Words(String),
    Whole(String),
}

enum Atom {
    Space,
    Text(Piece),
}

fn atoms(parts: &[Part]) -> Vec<Atom> {
    let mut chars: Vec<char> = Vec::new();
    let mut wholes: Vec<Option<&str>> = Vec::new();
    for part in parts {
        match *part {
            Part::Words(text) => {
                for c in text.chars() {
                    chars.push(c);
                    wholes.push(None);
                }
            }
            Part::Whole("") => {}
            Part::Whole(text) => {
                chars.push('x');
                wholes.push(Some(text));
            }
        }
    }
    let inside = quoted(&chars, true);
    let mut atoms = Vec::new();
    let mut text = String::new();
    let flush = |text: &mut String, atoms: &mut Vec<Atom>| {
        if !text.is_empty() {
            atoms.push(Atom::Text(Piece::Words(std::mem::take(text))));
        }
    };
    for ((c, inside), whole) in chars.into_iter().zip(inside).zip(wholes) {
        if let Some(whole) = whole {
            flush(&mut text, &mut atoms);
            atoms.push(Atom::Text(Piece::Whole(whole.to_owned())));
        } else if c == ' ' && !inside {
            flush(&mut text, &mut atoms);
            atoms.push(Atom::Space);
        } else {
            text.push(c);
        }
    }
    flush(&mut text, &mut atoms);
    atoms
}

fn width_of(piece: &Piece) -> usize {
    match piece {
        Piece::Words(text) | Piece::Whole(text) => text.chars().count(),
    }
}

pub fn wrap(parts: &[Part], width: usize, indent: usize) -> Vec<Vec<Piece>> {
    let room = width.saturating_sub(indent).max(1);
    let mut words: Vec<(usize, Vec<Piece>)> = Vec::new();
    let mut gap = 0;
    let mut open = false;
    for atom in atoms(parts) {
        match atom {
            Atom::Space => {
                gap += 1;
                open = false;
            }
            Atom::Text(piece) if open => {
                if let Some((_, pieces)) = words.last_mut() {
                    pieces.push(piece);
                }
            }
            Atom::Text(piece) => {
                words.push((gap, vec![piece]));
                gap = 0;
                open = true;
            }
        }
    }
    let mut lines: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut used = 0;
    for (gap, pieces) in words {
        let length: usize = pieces.iter().map(width_of).sum();
        let first = used == 0 && lines.len() == 1;
        let breaks = !first && used + gap + length > room;
        let mut gap = gap;
        if breaks {
            let trailing = (gap - 1).min(room.saturating_sub(used));
            if let (true, Some(line)) = (trailing > 0, lines.last_mut()) {
                line.push(Piece::Words(" ".repeat(trailing)));
            }
            gap -= 1 + trailing;
            lines.push(vec![Piece::Words(" ".repeat(indent))]);
            used = 0;
        }
        if let (true, Some(line)) = (gap > 0, lines.last_mut()) {
            line.push(Piece::Words(" ".repeat(gap)));
        }
        used += gap + length;
        if let Some(line) = lines.last_mut() {
            line.extend(pieces);
        }
    }
    if let (true, Some(line)) = (gap > 0, lines.last_mut()) {
        line.push(Piece::Words(" ".repeat(gap)));
    }
    for line in &mut lines {
        let mut merged: Vec<Piece> = Vec::new();
        for piece in line.drain(..) {
            match (merged.last_mut(), piece) {
                (Some(Piece::Words(into)), Piece::Words(more)) => into.push_str(&more),
                (_, piece) => merged.push(piece),
            }
        }
        *line = merged;
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::{Part, Piece, count, group, home, home_path, size, span, wrap};

    #[test]
    fn a_whole_path_is_shortened_only_at_the_home_or_below_it() {
        let at = |path: &str| home_path(path, Some("/home/me"));
        assert_eq!(at("/home/me other/rules"), "/home/me other/rules");
        assert_eq!(at("/home/me/rules"), "~/rules");
        assert_eq!(at("/home/me"), "~");
        assert_eq!(at("/home/meadow/x"), "/home/meadow/x");
        assert_eq!(home_path("/home/me/x", None), "/home/me/x");
        assert_eq!(home_path("/home/me/x", Some("relative")), "/home/me/x");
        assert_eq!(home_path("/home/me/x", Some("/home/me/")), "~/x");
    }

    fn lines(parts: &[Part], width: usize, indent: usize) -> Vec<String> {
        wrap(parts, width, indent)
            .into_iter()
            .map(|line| {
                line.into_iter()
                    .map(|piece| match piece {
                        Piece::Words(text) | Piece::Whole(text) => text,
                    })
                    .collect()
            })
            .collect()
    }

    fn words(text: &str, width: usize) -> Vec<String> {
        lines(&[Part::Words(text)], width, 3)
    }

    #[test]
    fn numbers_on_a_terminal_are_grouped_by_thousands() {
        let grouped: Vec<String> = [0, 999, 1000, 1_234_567].into_iter().map(group).collect();
        assert_eq!(grouped, ["0", "999", "1,000", "1,234,567"]);
    }

    #[test]
    fn a_count_is_grouped_and_its_noun_follows_its_number() {
        let counts: Vec<String> = [0, 1, 2, 1000, 1_234_567]
            .into_iter()
            .map(|number| count(number, "entry", "entries"))
            .collect();
        assert_eq!(
            counts,
            [
                "0 entries",
                "1 entry",
                "2 entries",
                "1,000 entries",
                "1,234,567 entries"
            ]
        );
        assert_eq!(count(0, "token", "tokens"), "0 tokens");
        assert_eq!(count(1, "token", "tokens"), "1 token");
    }

    #[test]
    fn a_size_is_bytes_then_the_settings_units() {
        let cases: [(u64, &str); 14] = [
            (0, "0 bytes"),
            (1, "1 byte"),
            (1023, "1,023 bytes"),
            (1024, "1.0 KiB"),
            (4710, "4.6 KiB"),
            (4933, "4.8 KiB"),
            (10_188, "9.9 KiB"),
            (10_189, "10 KiB"),
            (10_240, "10 KiB"),
            (56_789, "55 KiB"),
            (1_048_575, "1,024 KiB"),
            (1_048_576, "1.0 MiB"),
            (2_097_152, "2.0 MiB"),
            (1_073_741_824, "1.0 GiB"),
        ];
        for (bytes, expected) in cases {
            assert_eq!(size(bytes), expected, "{bytes}");
        }
    }

    #[test]
    fn a_span_has_tenths_under_ten_seconds_and_two_units_from_a_minute() {
        let cases: [(u64, &str); 12] = [
            (0, "0.0s"),
            (99, "0.0s"),
            (790, "0.7s"),
            (9999, "9.9s"),
            (10_000, "10s"),
            (48_200, "48s"),
            (59_999, "59s"),
            (60_000, "1m 0s"),
            (125_000, "2m 5s"),
            (3_599_999, "59m 59s"),
            (3_600_000, "1h 0m"),
            (3_840_000, "1h 4m"),
        ];
        for (millis, expected) in cases {
            assert_eq!(span(millis), expected, "{millis}");
        }
    }

    #[test]
    fn a_path_under_home_starts_at_a_tilde_only_where_a_path_starts() {
        let cases = [
            ("/home/me/notes/x.md", "~/notes/x.md"),
            (
                "cannot read /home/me/x.md: no such file or folder",
                "cannot read ~/x.md: no such file or folder",
            ),
            ("(/home/me/x)", "(~/x)"),
            ("/home/me", "~"),
            ("set it in /home/me", "set it in ~"),
            (
                "its label was file:/home/me/notes/x.md",
                "its label was file:/home/me/notes/x.md",
            ),
            ("path = \"/home/me/notes\"", "path = \"/home/me/notes\""),
            ("--in=/home/me/x", "--in=/home/me/x"),
            ("/home/meadow/x", "/home/meadow/x"),
            (
                "bilbo remember '/home/me/my notes/a.md' keeps it again",
                "bilbo remember '/home/me/my notes/a.md' keeps it again",
            ),
            ("'a /home/me/x'", "'a /home/me/x'"),
            (
                "\"x /home/me/y\" and /home/me/z",
                "\"x /home/me/y\" and ~/z",
            ),
            ("'unclosed /home/me/x", "'unclosed ~/x"),
            ("got 'a /home/me/x", "got 'a ~/x"),
            ("see /home/me+archive/a.md", "see /home/me+archive/a.md"),
            ("see /home/me.old/a.md", "see /home/me.old/a.md"),
            (
                "cannot read /home/me: it is a folder",
                "cannot read ~: it is a folder",
            ),
            (
                "see /home/me,archive/a.md and /home/me:old/b.md",
                "see /home/me,archive/a.md and /home/me:old/b.md",
            ),
            ("cannot read /home/me:", "cannot read ~:"),
        ];
        for (text, expected) in cases {
            assert_eq!(home(text, Some("/home/me")), expected, "{text}");
        }
        assert_eq!(
            home("see /tmp/a 'b/x'", Some("/tmp/a 'b")),
            "see /tmp/a 'b/x'"
        );
        assert_eq!(home("see /home/me/notes", Some("/home/me/")), "see ~/notes");
        assert_eq!(
            home("see /home/me/notes", Some("/home/me//")),
            "see ~/notes"
        );
    }

    #[test]
    fn no_home_shortens_nothing() {
        let text = "cannot read /home/me/x.md";
        for none in [None, Some("me"), Some("/"), Some("")] {
            assert_eq!(home(text, none), text, "{none:?}");
        }
        assert_eq!(home("/x", Some("/")), "/x");
        assert_eq!(home("see / and (/)", Some("/")), "see / and (/)");
        assert_eq!(home("see / and (/)", Some("//")), "see / and (/)");
    }

    #[test]
    fn an_apostrophe_inside_a_word_opens_no_quote() {
        let cases = [
            (
                "cannot make the note's folder /home/me/notes/.bilbo-note-7: permission denied",
                "cannot make the note's folder ~/notes/.bilbo-note-7: permission denied",
            ),
            (
                "the note's folder /home/me/x and the skill's file",
                "the note's folder ~/x and the skill's file",
            ),
            (
                "the entries' labels are under /home/me/x",
                "the entries' labels are under ~/x",
            ),
            (
                "it's in '/home/me/a b' and /home/me/c",
                "it's in '/home/me/a b' and ~/c",
            ),
            ("--in='/home/me/a b'", "--in='/home/me/a b'"),
            (
                "('/home/me/a b') and /home/me/c",
                "('/home/me/a b') and ~/c",
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(home(text, Some("/home/me")), expected, "{text}");
        }
        assert_eq!(
            words("the note's folder and the skill's file are in place", 30),
            ["the note's folder and the", "   skill's file are in place"]
        );
        assert_eq!(
            words("it names --in='/home/me/a b' twice", 30),
            ["it names", "   --in='/home/me/a b' twice"]
        );
        assert_eq!(
            words("it also names ('/home/me/a b') twice", 30),
            ["it also names", "   ('/home/me/a b') twice"]
        );
    }

    #[test]
    fn a_shell_word_with_an_apostrophe_is_one_quoted_run() {
        let cases = [
            (
                "bilbo remember '/home/me/it'\\''s /home/me/b' keeps /home/me/c",
                "bilbo remember '/home/me/it'\\''s /home/me/b' keeps ~/c",
            ),
            (
                "got \"a \\\" /home/me/x\" and /home/me/z",
                "got \"a \\\" /home/me/x\" and ~/z",
            ),
            (
                "got \"a\\\\\" and /home/me/z \"b\"",
                "got \"a\\\\\" and ~/z \"b\"",
            ),
            (
                "got \"a \\\\\\\" /home/me/x\" and /home/me/z",
                "got \"a \\\\\\\" /home/me/x\" and ~/z",
            ),
            (
                "got \"a\\\\\\\\\" and /home/me/z \"b\"",
                "got \"a\\\\\\\\\" and ~/z \"b\"",
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(home(text, Some("/home/me")), expected, "{text}");
        }
        assert_eq!(
            words(
                "passed over '/home/me/it'\\''s here/a.md': its entry was forgotten",
                30
            ),
            [
                "passed over",
                "   '/home/me/it'\\''s here/a.md':",
                "   its entry was forgotten"
            ]
        );
        assert_eq!(
            words("it got \"a\\\\\" and then the rest of a long \"line\"", 30),
            [
                "it got \"a\\\\\" and then the",
                "   rest of a long \"line\""
            ]
        );
    }

    #[test]
    fn a_text_wraps_by_words_and_a_long_word_stands_alone() {
        let text = "cannot read ~/notes/garden/nothere.md: no such file or folder";
        assert_eq!(
            words(text, 40),
            [
                "cannot read",
                "   ~/notes/garden/nothere.md: no such",
                "   file or folder"
            ]
        );
        let path = "~/notes/garden/beds/2026-11/what-grows-in-the-south-bed-4.md";
        let refused = format!("refused {path}: too large");
        let wrapped = words(&refused, 40);
        assert_eq!(
            wrapped,
            [
                "refused".to_owned(),
                format!("   {path}:"),
                "   too large".to_owned()
            ]
        );
        for (text, wrapped) in [(text, words(text, 40)), (refused.as_str(), wrapped)] {
            let joined: Vec<&str> = wrapped.iter().map(|line| line.trim_start()).collect();
            assert_eq!(joined.join(" "), text);
        }
        assert_eq!(words("short", 40), ["short"]);
        assert_eq!(words("", 40), [""]);
        let detail = wrap(&[Part::Words("one two three four")], 14, 5);
        assert_eq!(
            detail,
            [
                vec![Piece::Words("one two".into())],
                vec![Piece::Words("     three".into())],
                vec![Piece::Words("     four".into())],
            ]
        );
    }

    #[test]
    fn a_wrap_keeps_every_other_space_and_a_narrow_window_gets_a_word_a_line() {
        assert_eq!(words("a  b c", 40), ["a  b c"]);
        assert_eq!(words("usage:  bilbo x", 13), ["usage: ", "   bilbo x"]);
        assert_eq!(lines(&[Part::Words("go   read")], 5, 0), ["go  ", "read"]);
        for width in [2, 3] {
            assert_eq!(words("one two three", width), ["one", "   two", "   three"]);
        }
        assert_eq!(lines(&[Part::Words("ok  ")], 40, 3), ["ok  "]);
        assert_eq!(lines(&[Part::Words("   ")], 40, 3), ["   "]);
    }

    #[test]
    fn a_quoted_run_is_one_word_to_the_wrap() {
        assert_eq!(
            words(
                "passed over '/home/me/my notes/a.md': its entry was forgotten",
                30
            ),
            [
                "passed over",
                "   '/home/me/my notes/a.md':",
                "   its entry was forgotten"
            ]
        );
        assert_eq!(
            words("got \"a b c d e f g h\"", 10),
            ["got", "   \"a b c d e f g h\""]
        );
        assert_eq!(words("'a b c", 7), ["'a b", "   c"]);
        let across = [Part::Words("got 'a "), Part::Whole("x"), Part::Words(" b'")];
        assert_eq!(lines(&across, 10, 3), ["got", "   'a x b'"]);
        assert_eq!(lines(&across, 8, 3), ["got", "   'a x b'"]);
        assert_eq!(
            wrap(&across, 10, 3)[1],
            [
                Piece::Words("   'a ".into()),
                Piece::Whole("x".into()),
                Piece::Words(" b'".into())
            ]
        );
        assert_eq!(
            lines(&[Part::Words("x 'a "), Part::Words("b' y")], 9, 3),
            ["x", "   'a b'", "   y"]
        );
    }

    #[test]
    fn a_whole_part_is_never_broken() {
        let parts = [
            Part::Words("the index is behind; "),
            Part::Whole("bilbo refresh"),
            Part::Words(" brings it up to date"),
        ];
        let wrapped = wrap(&parts, 33, 3);
        assert_eq!(
            lines(&parts, 33, 3),
            [
                "the index is behind;",
                "   bilbo refresh brings it up to",
                "   date"
            ]
        );
        assert_eq!(
            wrapped[1]
                .iter()
                .filter(|piece| **piece == Piece::Whole("bilbo refresh".into()))
                .count(),
            1
        );
        assert_eq!(
            lines(
                &[
                    Part::Words("see "),
                    Part::Whole("bilbo read 01M8PBGSNP1V5M2XH197XRVRJ6#g1")
                ],
                20,
                3
            ),
            ["see", "   bilbo read 01M8PBGSNP1V5M2XH197XRVRJ6#g1"]
        );
        assert_eq!(
            lines(&[Part::Words("ok "), Part::Whole("")], 5, 3),
            lines(&[Part::Words("ok ")], 5, 3)
        );
        assert_eq!(lines(&[Part::Words("ok "), Part::Whole("")], 5, 3), ["ok "]);
        let touching = [Part::Words("go "), Part::Whole("read"), Part::Words(":")];
        assert_eq!(lines(&touching, 10, 3), ["go", "   read:"]);
        assert_eq!(
            wrap(&touching, 10, 3)[1],
            [
                Piece::Words("   ".into()),
                Piece::Whole("read".into()),
                Piece::Words(":".into())
            ]
        );
    }
}
