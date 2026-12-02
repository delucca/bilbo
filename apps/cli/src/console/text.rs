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

pub fn count(number: u64, one: &str, many: &str) -> String {
    format!("{} {}", group(number), if number == 1 { one } else { many })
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

pub fn home(text: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|home| home.starts_with('/') && *home != "/") else {
        return text.to_owned();
    };
    let mut shortened = String::with_capacity(text.len());
    let mut at = 0;
    let mut before: Option<char> = None;
    while at < text.len() {
        let rest = &text[at..];
        let c = rest.chars().next().unwrap_or(' ');
        if c == '\'' || c == '"' {
            let end = rest[1..].find(c).map_or(rest.len(), |close| close + 2);
            shortened.push_str(&rest[..end]);
            before = rest[..end].chars().next_back();
            at += end;
            continue;
        }
        if let Some(after) = rest.strip_prefix(home) {
            let ends = after
                .chars()
                .next()
                .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.')));
            if before.is_none_or(|c| c == ' ' || c == '(') && ends {
                shortened.push('~');
                before = Some('~');
                at += home.len();
                continue;
            }
        }
        shortened.push(c);
        before = Some(c);
        at += c.len_utf8();
    }
    shortened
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

struct Token<'a> {
    gap: usize,
    text: &'a str,
    whole: bool,
}

fn tokens<'a>(parts: &[Part<'a>]) -> Vec<Token<'a>> {
    let mut tokens = Vec::new();
    let mut gap = 0;
    for part in parts {
        match *part {
            Part::Whole(text) => {
                tokens.push(Token {
                    gap,
                    text,
                    whole: true,
                });
                gap = 0;
            }
            Part::Words(text) => {
                let mut at = 0;
                while at < text.len() {
                    let rest = &text[at..];
                    if rest.starts_with(' ') {
                        gap += 1;
                        at += 1;
                        continue;
                    }
                    let mut end = 0;
                    let mut quote = None;
                    for (i, c) in rest.char_indices() {
                        if let Some(q) = quote {
                            if c == q {
                                quote = None;
                            }
                        } else if c == ' ' {
                            break;
                        } else if i == 0 && (c == '\'' || c == '"') && rest[1..].contains(c) {
                            quote = Some(c);
                        }
                        end = i + c.len_utf8();
                    }
                    tokens.push(Token {
                        gap,
                        text: &rest[..end],
                        whole: false,
                    });
                    gap = 0;
                    at += end;
                }
            }
        }
    }
    tokens
}

pub fn wrap(parts: &[Part], width: usize, indent: usize) -> Vec<Vec<Piece>> {
    let room = width.saturating_sub(indent).max(1);
    let tokens = tokens(parts);
    let mut lines: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut used = 0;
    for token in tokens {
        let length = token.text.chars().count();
        let first = used == 0 && lines.len() == 1;
        let breaks = !first && token.gap > 0 && used + token.gap + length > room;
        let gap = if breaks { token.gap - 1 } else { token.gap };
        if breaks {
            lines.push(vec![Piece::Words(" ".repeat(indent))]);
            used = 0;
        }
        if let (true, Some(line)) = (gap > 0, lines.last_mut()) {
            line.push(Piece::Words(" ".repeat(gap)));
        }
        used += gap + length;
        let text = token.text.to_owned();
        if let Some(line) = lines.last_mut() {
            line.push(if token.whole {
                Piece::Whole(text)
            } else {
                Piece::Words(text)
            });
        }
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
    use super::{Part, Piece, count, group, home, size, span, wrap};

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
            ("'unclosed /home/me/x", "'unclosed /home/me/x"),
        ];
        for (text, expected) in cases {
            assert_eq!(home(text, Some("/home/me")), expected, "{text}");
        }
    }

    #[test]
    fn no_home_shortens_nothing() {
        let text = "cannot read /home/me/x.md";
        for none in [None, Some("me"), Some("/"), Some("")] {
            assert_eq!(home(text, none), text, "{none:?}");
        }
        assert_eq!(home("/x", Some("/")), "/x");
        assert_eq!(home("see / and (/)", Some("/")), "see / and (/)");
    }

    #[test]
    fn a_text_wraps_by_words_and_a_long_word_stands_alone() {
        assert_eq!(
            words(
                "cannot read ~/notes/garden/nothere.md: no such file or folder",
                40
            ),
            [
                "cannot read",
                "   ~/notes/garden/nothere.md: no such",
                "   file or folder"
            ]
        );
        let long = "/home/me/notes/garden/a-very-long-name-that-will-not-fit-in-the-room.md";
        assert_eq!(
            words(&format!("refused {long}: too large"), 40),
            [
                "refused".to_owned(),
                format!("   {long}:"),
                "   too large".to_owned()
            ]
        );
        assert_eq!(words("short", 40), ["short"]);
        assert_eq!(words("", 40), [""]);
    }

    #[test]
    fn a_wrap_keeps_every_other_space_and_a_narrow_window_gets_a_word_a_line() {
        assert_eq!(words("a  b c", 40), ["a  b c"]);
        assert_eq!(words("usage:  bilbo x", 13), ["usage:", "    bilbo x"]);
        for width in [2, 3] {
            assert_eq!(words("one two three", width), ["one", "   two", "   three"]);
        }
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
    }
}
