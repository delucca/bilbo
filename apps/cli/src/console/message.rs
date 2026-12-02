use bilbo_search::recall::Stand;
use bilbo_search::recall::scope::Unnamed;
use bilbo_store::labels::Tag;
use bilbo_store::segments::{Cache, Notice};

use crate::console::text::{Part, Piece as Laid, count, home, wrap};
use crate::console::theme::{Mark, Style, paint};
use crate::console::view::View;

pub const PREFIX: &str = "bilbo: ";

/// Ends a sentence that found nothing, when the store holds no entry.
pub const NOTHING_KEPT: &str = "nothing is kept yet";

const INDENT: &str = "   ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Detail {
    Text(String),
    Command { lead: &'static str, command: String },
    Literal(String),
    Marked { text: String, runs: Vec<Run> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'a> {
    Words(&'a str),
    Command(&'a str),
    Data(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Command,
    Data,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub mark: Mark,
    pub text: String,
    pub details: Vec<Detail>,
    pub runs: Vec<Run>,
    pub person_only: bool,
}

impl Message {
    #[must_use]
    pub fn for_person(mut self) -> Self {
        self.person_only = true;
        self
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            person_only: false,
            mark: Mark::Error,
            text: text.into(),
            details: Vec::new(),
            runs: Vec::new(),
        }
    }

    pub fn warning(text: &str) -> Self {
        Self::marked(Mark::Warning, text)
    }

    pub fn info(text: &str) -> Self {
        Self::marked(Mark::Info, text)
    }

    pub fn done(text: &str) -> Self {
        Self::marked(Mark::Done, text)
    }

    pub fn same(text: &str) -> Self {
        Self::marked(Mark::Same, text)
    }

    pub fn nothing(text: &str) -> Self {
        Self::marked(Mark::Nothing, text)
    }

    fn marked(mark: Mark, text: &str) -> Self {
        Self {
            person_only: false,
            mark,
            text: sanitize(text),
            details: Vec::new(),
            runs: Vec::new(),
        }
    }

    #[must_use]
    pub fn after(mut self, prefix: &str) -> Self {
        let prefix = sanitize(prefix);
        for run in &mut self.runs {
            run.start += prefix.len();
            run.end += prefix.len();
        }
        self.text.insert_str(0, &prefix);
        self
    }

    pub fn made_of(mark: Mark, pieces: &[Piece]) -> Self {
        Self::built(mark, pieces, false)
    }

    pub fn escaped_of(mark: Mark, pieces: &[Piece]) -> Self {
        Self::built(mark, pieces, true)
    }

    fn built(mark: Mark, pieces: &[Piece], escape: bool) -> Self {
        let mut text = String::new();
        let mut runs = Vec::new();
        for piece in pieces {
            let (words, kind) = match *piece {
                Piece::Words(words) => (words, None),
                Piece::Command(words) => (words, Some(Kind::Command)),
                Piece::Data(words) => (words, Some(Kind::Data)),
            };
            let start = text.len();
            if escape {
                text.push_str(&sanitize(words));
            } else {
                text.push_str(words);
            }
            if let Some(kind) = kind {
                runs.push(Run {
                    start,
                    end: text.len(),
                    kind,
                });
            }
        }
        Self {
            person_only: false,
            mark,
            text,
            details: Vec::new(),
            runs,
        }
    }

    pub fn lines(&self, view: &View) -> Vec<String> {
        if view.human {
            self.human_lines(view)
        } else {
            self.plain_lines()
        }
    }

    pub fn human_lines(&self, view: &View) -> Vec<String> {
        let mark = paint(view, Style::Mark(self.mark), self.mark.glyph(view.unicode));
        let mut lines = Vec::new();
        let mut at = 0;
        for (index, piece) in parts(&self.text).enumerate() {
            let own = self.pieces_of(at, piece.len());
            at += piece.len() + usize::from(self.text[at + piece.len()..].starts_with('\n'));
            if index > 0 && piece.is_empty() {
                lines.push(String::new());
                continue;
            }
            let wrapped = lay_out(view, &own, view.columns, INDENT.len(), true, false);
            for (n, row) in wrapped.into_iter().enumerate() {
                lines.push(match (index, n) {
                    (0, 0) => format!("{mark}  {row}"),
                    (_, 0) => format!("{INDENT}{row}"),
                    _ => row,
                });
            }
        }
        for detail in &self.details {
            match detail {
                Detail::Text(text) => {
                    for piece in parts(text) {
                        if piece.is_empty() {
                            lines.push(String::new());
                            continue;
                        }
                        let bare = piece.trim_start_matches(' ');
                        let margin = piece.len() - bare.len();
                        let rows = lay_out(
                            view,
                            &[(bare.to_owned(), None)],
                            view.columns.saturating_sub(INDENT.len()),
                            margin,
                            true,
                            false,
                        );
                        for (n, row) in rows.iter().enumerate() {
                            let row = if n == 0 {
                                format!("{}{row}", " ".repeat(margin))
                            } else {
                                row.clone()
                            };
                            lines.push(format!("{INDENT}{}", paint(view, Style::Note, &row)));
                        }
                    }
                }
                Detail::Marked { text, runs } => {
                    let said = Message {
                        person_only: false,
                        mark: self.mark,
                        text: text.clone(),
                        details: Vec::new(),
                        runs: runs.clone(),
                    };
                    let own = said.pieces_of(0, text.len());
                    for row in lay_out(
                        view,
                        &own,
                        view.columns.saturating_sub(INDENT.len()),
                        0,
                        false,
                        true,
                    ) {
                        lines.push(format!("{INDENT}{row}"));
                    }
                }
                Detail::Literal(text) => {
                    for piece in parts(text) {
                        let shown: String = sanitize(piece)
                            .chars()
                            .map(|c| {
                                if reorders(c) {
                                    format!("\\u{:04X}", u32::from(c))
                                } else {
                                    c.to_string()
                                }
                            })
                            .collect();
                        lines.push(indented(&paint(view, Style::Note, &shown)));
                    }
                }
                Detail::Command { lead, command } => {
                    let command = line(view, command);
                    let room = view.columns.saturating_sub(INDENT.len());
                    if lead.chars().count() + 1 + command.chars().count() <= room {
                        lines.push(format!(
                            "{INDENT}{} {}",
                            paint(view, Style::Note, lead),
                            paint(view, Style::Command, &command)
                        ));
                    } else {
                        lines.push(format!("{INDENT}{}", paint(view, Style::Note, lead)));
                        lines.push(format!("{INDENT}{}", paint(view, Style::Command, &command)));
                    }
                }
            }
        }
        lines
    }

    fn pieces_of(&self, start: usize, length: usize) -> Vec<(String, Option<Kind>)> {
        let end = start + length;
        let mut found = Vec::new();
        let mut at = start;
        for run in self
            .runs
            .iter()
            .filter(|run| run.end > start && run.start < end)
        {
            let (from, to) = (run.start.max(start), run.end.min(end));
            if from > at {
                found.push((self.text[at..from].to_owned(), None));
            }
            found.push((self.text[from..to].to_owned(), Some(run.kind)));
            at = to;
        }
        if at < end {
            found.push((self.text[at..end].to_owned(), None));
        }
        found
    }

    pub fn plain_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = parts(&self.text)
            .map(|line| format!("{PREFIX}{}", sanitize(line)))
            .collect();
        for detail in &self.details {
            match detail {
                Detail::Text(text) | Detail::Literal(text) | Detail::Marked { text, .. } => {
                    lines.extend(parts(text).map(|line| format!("{PREFIX}{}", sanitize(line))));
                }
                Detail::Command { lead, command } => {
                    lines.push(format!("{PREFIX}{lead} '{}'", sanitize(command)));
                }
            }
        }
        lines
    }
}

fn lay_out(
    view: &View,
    own: &[(String, Option<Kind>)],
    width: usize,
    indent: usize,
    shorten: bool,
    dim: bool,
) -> Vec<String> {
    let mut shown: Vec<(String, Option<Kind>)> = Vec::new();
    let mut before = None;
    for (text, kind) in own {
        let escaped = line(view, text);
        let escaped = match (kind, view.home, shorten) {
            (None, Some(folder), true) => match before {
                None => home(&escaped, Some(folder)),
                Some(c) => {
                    let marked = home(&format!("{c}{escaped}"), Some(folder));
                    marked.chars().skip(1).collect()
                }
            },
            _ => escaped,
        };
        before = escaped.chars().next_back();
        shown.push((escaped, *kind));
    }
    let parts: Vec<Part> = shown
        .iter()
        .map(|(text, kind)| match kind {
            None => Part::Words(text),
            Some(_) => Part::Whole(text),
        })
        .collect();
    let mut wholes = shown.iter().filter_map(|(_, kind)| *kind);
    wrap(&parts, width, indent)
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|piece| match piece {
                    Laid::Words(text) if dim => paint(view, Style::Note, &text),
                    Laid::Words(text) => text,
                    Laid::Whole(text) => match wholes.next() {
                        Some(Kind::Command) => paint(view, Style::Command, &text),
                        _ => text,
                    },
                })
                .collect()
        })
        .collect()
}

fn parts(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive('\n')
        .map(|line| line.strip_suffix('\n').unwrap_or(line))
}

fn indented(line: &str) -> String {
    if line.is_empty() {
        String::new()
    } else {
        format!("{INDENT}{line}")
    }
}

fn reorders(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

pub fn unnamed_value(name: &str, value: &str, why: &Unnamed, then: &str) -> Message {
    let quoted = format!("'{value}'");
    let tail = match why {
        Unnamed::Nothing => " names no entry".to_owned(),
        Unnamed::Several(ids) => {
            let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
            format!(
                " ends the id of {} entries: {}; {then}",
                ids.len(),
                ids.join(", ")
            )
        }
    };
    Message::escaped_of(
        Mark::Warning,
        &[
            Piece::Words(&format!("{name} ")),
            Piece::Data(&quoted),
            Piece::Words(&tail),
        ],
    )
}

pub fn not_a_tag(subject: &str) -> String {
    format!("{subject} is not a tag: {}", Tag::grammar())
}

pub fn new_tags(tags: &[Tag]) -> Vec<Message> {
    tags.iter()
        .map(|tag| Message::info(&format!("{tag} is new")))
        .collect()
}

#[must_use]
pub fn shell_word(text: &str) -> String {
    let plain = !text.is_empty()
        && !text.starts_with('=')
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/._-+:@%,=".contains(&byte));
    if plain {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

#[must_use]
pub fn renders_as_written(text: &str) -> bool {
    text.chars().all(|c| !c.is_control() && !reorders(c))
}

pub fn sanitize(line: &str) -> String {
    line.chars()
        .flat_map(|c| {
            if c.is_control() {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

pub fn entry_ref(entry: bilbo_store::id::Id, shared_short: bool) -> String {
    if shared_short {
        entry.to_string()
    } else {
        entry.short().to_string()
    }
}

pub fn line(view: &View, text: &str) -> String {
    let escaped = sanitize(text);
    if !view.terminal {
        return escaped;
    }
    escaped
        .chars()
        .flat_map(|c| {
            if reorders(c) {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

pub fn notice_message(notice: &Notice) -> Message {
    match notice {
        Notice::Waiting => plain(
            Mark::Info,
            "waiting for another bilbo to finish writing the store",
        ),
        Notice::CutTornTail {
            path,
            offset,
            bytes,
        } => plain(
            Mark::Warning,
            &format!(
                "cut {} of a torn frame at byte {offset} of {}",
                count(*bytes, "byte", "bytes"),
                path.display()
            ),
        ),
        Notice::RebuiltCatalog { entries, segments } => plain(
            Mark::Info,
            &format!(
                "rebuilt the catalog from the store: {} in {}",
                count(*entries, "entry", "entries"),
                count(*segments, "segment", "segments")
            ),
        ),
    }
}

pub fn ambiguous(error: &bilbo_entries::read::Error, mark: Mark) -> Option<Message> {
    let bilbo_entries::read::Error::Ambiguous {
        given,
        entries,
        listed,
    } = error
    else {
        return None;
    };
    let head = format!("{given} names {} entries: ", entries.len());
    let shown: Vec<(String, Option<String>)> = entries
        .iter()
        .take(*listed)
        .enumerate()
        .map(|(at, (id, label))| {
            let comma = if at == 0 { "" } else { ", " };
            let text = if label.is_some() {
                format!("{comma}{id} (")
            } else {
                format!("{comma}{id}")
            };
            (text, label.as_ref().map(ToString::to_string))
        })
        .collect();
    let closing = if entries.len() > *listed {
        format!(" and {} more; give the id of one", entries.len() - listed)
    } else {
        "; give the id of one".to_owned()
    };
    let mut pieces = vec![Piece::Words(&head)];
    for (text, label) in &shown {
        pieces.push(Piece::Words(text));
        if let Some(label) = label {
            pieces.push(Piece::Data(label));
            pieces.push(Piece::Words(")"));
        }
    }
    pieces.push(Piece::Words(&closing));
    Some(Message::escaped_of(mark, &pieces))
}

pub fn then_command_escaped(mark: Mark, before: &str, command: &str, after: &str) -> Message {
    Message::escaped_of(
        mark,
        &[
            Piece::Words(before),
            Piece::Command(command),
            Piece::Words(after),
        ],
    )
}

pub fn then_command(mark: Mark, before: &str, command: &str, after: &str) -> Message {
    Message::made_of(
        mark,
        &[
            Piece::Words(before),
            Piece::Command(command),
            Piece::Words(after),
        ],
    )
}

pub fn unsearched(stand: Stand, cache: &Cache) -> Option<Message> {
    let error = |before: &str, command: &str, after: &str| {
        Some(then_command(Mark::Error, before, command, after))
    };
    match stand {
        Stand::NoIndex => error(
            "the store has no search index bilbo can use; ",
            "bilbo reindex",
            " makes it",
        ),
        Stand::OtherManifest => error(
            "the search index was made with other settings or by another bilbo; ",
            "bilbo reindex",
            " makes it again",
        ),
        Stand::Withheld => match cache {
            Cache::Own(_) | Cache::Absent => None,
            Cache::Unlocked => error(
                "no bilbo has written this store from this state folder, so nothing protects its search index while it is read; ",
                "bilbo refresh",
                " sets it up",
            ),
            Cache::NoCatalog(path) => error(
                &format!(
                    "the cache folder {} holds no catalog of this store, so its search index cannot be trusted; ",
                    path.display()
                ),
                "bilbo refresh",
                " makes both again",
            ),
            Cache::OtherStore(path) => Some(Message::error(format!(
                "the cache folder {} holds another store's catalog; set paths.cache to a folder of this store's own",
                path.display()
            ))),
            Cache::Unsafe(path) => Some(Message::error(format!(
                "{} is not this user's alone, or could not be checked; bilbo reads no search index under it",
                path.display()
            ))),
        },
        Stand::Current | Stand::Behind(_) | Stand::Unknown => None,
    }
}

fn plain(mark: Mark, text: &str) -> Message {
    Message {
        person_only: false,
        runs: Vec::new(),
        mark,
        text: sanitize(text),
        details: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use crate::console::view::View;

    use crate::console::theme::Mark;

    use std::path::PathBuf;

    use bilbo_search::recall::Stand;
    use bilbo_store::segments::{Cache, Notice};

    use super::{
        Detail, Message, Piece, ambiguous, line, notice_message, sanitize, then_command, unsearched,
    };

    #[test]
    fn a_bidirectional_control_is_shown_escaped_and_a_joiner_is_kept() {
        let controls = [
            '\u{61c}', '\u{200e}', '\u{200f}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}',
            '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
        ];
        let kept = ['\u{200d}', '\u{200c}', '\u{ad}', '\u{feff}'];
        for control in controls {
            assert_eq!(
                line(&View::HUMAN, &format!("a{control}b")),
                format!("a{}b", control.escape_default()),
                "{control:?}"
            );
        }
        for character in kept {
            assert_eq!(
                line(&View::HUMAN, &format!("a{character}b")),
                format!("a{character}b"),
                "{character:?}"
            );
        }
        for character in controls.into_iter().chain(kept) {
            let text = format!("a{character}b");
            assert_eq!(line(&View::PLAIN, &text), text, "{character:?}");
            assert_eq!(sanitize(&text), text, "{character:?}");
        }
    }

    fn message(mark: Mark) -> Message {
        Message {
            person_only: false,
            runs: Vec::new(),
            mark,
            text: "it failed".to_owned(),
            details: vec![
                Detail::Text("why".to_owned()),
                Detail::Command {
                    lead: "see",
                    command: "bilbo --help".to_owned(),
                },
            ],
        }
    }

    #[test]
    fn a_human_message_is_a_mark_its_text_and_indented_details() {
        let unpainted = View {
            paint: false,
            ..View::HUMAN
        };
        assert_eq!(
            message(Mark::Error).human_lines(&unpainted),
            ["■  it failed", "   why", "   see bilbo --help"]
        );
    }

    #[test]
    fn each_mark_has_its_colour_details_are_dim_and_commands_cyan() {
        for (mark, painted) in [
            (Mark::Error, "\x1b[31m■\x1b[39m"),
            (Mark::Warning, "\x1b[33m▲\x1b[39m"),
            (Mark::Done, "\x1b[32m◆\x1b[39m"),
            (Mark::Same, "\x1b[2m◇\x1b[22m"),
            (Mark::Nothing, "\x1b[2m○\x1b[22m"),
            (Mark::Info, "\x1b[34m●\x1b[39m"),
        ] {
            assert_eq!(
                message(mark).human_lines(&View::HUMAN),
                [
                    format!("{painted}  it failed"),
                    "   \x1b[2mwhy\x1b[22m".to_owned(),
                    "   \x1b[2msee\x1b[22m \x1b[36mbilbo --help\x1b[39m".to_owned(),
                ]
            );
        }
    }

    #[test]
    fn lines_follow_the_view() {
        assert_eq!(
            message(Mark::Error).lines(&View::PLAIN),
            message(Mark::Error).plain_lines()
        );
        assert_eq!(
            message(Mark::Error).lines(&View::HUMAN),
            message(Mark::Error).human_lines(&View::HUMAN)
        );
    }

    #[test]
    fn each_mark_has_an_ascii_form() {
        let ascii = View {
            paint: false,
            unicode: false,
            ..View::HUMAN
        };
        for (mark, glyph) in [
            (Mark::Error, "x"),
            (Mark::Warning, "!"),
            (Mark::Done, "*"),
            (Mark::Same, "o"),
            (Mark::Nothing, "-"),
            (Mark::Info, "i"),
        ] {
            let message = Message {
                runs: Vec::new(),
                mark,
                ..Message::error("text")
            };
            assert_eq!(message.human_lines(&ascii)[0], format!("{glyph}  text"));
        }
    }

    #[test]
    fn the_plain_view_prefixes_every_line_and_quotes_the_command() {
        assert_eq!(
            message(Mark::Error).plain_lines(),
            [
                "bilbo: it failed",
                "bilbo: why",
                "bilbo: see 'bilbo --help'"
            ]
        );
    }

    #[test]
    fn every_line_of_a_long_text_is_prefixed_or_indented() {
        let message = Message {
            person_only: false,
            runs: Vec::new(),
            mark: Mark::Error,
            text: "it failed\n\nbecause".to_owned(),
            details: vec![Detail::Text("bad\nvalue".to_owned())],
        };
        assert_eq!(
            message.plain_lines(),
            [
                "bilbo: it failed",
                "bilbo: ",
                "bilbo: because",
                "bilbo: bad",
                "bilbo: value"
            ]
        );
        let unpainted = View {
            paint: false,
            ..View::HUMAN
        };
        assert_eq!(
            message.human_lines(&unpainted),
            ["■  it failed", "", "   because", "   bad", "   value"]
        );
    }

    #[test]
    fn a_carriage_return_before_a_newline_is_escaped_not_dropped() {
        let message = Message {
            person_only: false,
            runs: Vec::new(),
            mark: Mark::Error,
            text: "a\r\nb".to_owned(),
            details: vec![Detail::Text("c\r\nd".to_owned())],
        };
        assert_eq!(
            message.plain_lines(),
            ["bilbo: a\\r", "bilbo: b", "bilbo: c\\r", "bilbo: d"]
        );
        let unpainted = View {
            paint: false,
            ..View::HUMAN
        };
        assert_eq!(
            message.human_lines(&unpainted),
            ["■  a\\r", "   b", "   c\\r", "   d"]
        );
    }

    #[test]
    fn control_characters_in_outside_text_are_escaped() {
        let message = Message {
            person_only: false,
            runs: Vec::new(),
            mark: Mark::Error,
            text: "cannot read \u{1b}[2J".to_owned(),
            details: vec![
                Detail::Text("a\rb.md".to_owned()),
                Detail::Text("go\u{7f}d".to_owned()),
                Detail::Text("go\u{9b}d".to_owned()),
                Detail::Command {
                    lead: "see",
                    command: "bilbo \u{1b}[2J".to_owned(),
                },
            ],
        };
        for shown in [
            message.plain_lines().join("\n"),
            message.human_lines(&View::HUMAN).join("\n"),
        ] {
            assert!(!shown.contains("\u{1b}[2J"), "{shown:?}");
            for raw in ['\r', '\u{7f}', '\u{9b}'] {
                assert!(!shown.contains(raw), "{shown:?}");
            }
            assert!(shown.contains("cannot read \\u{1b}[2J"), "{shown:?}");
            assert!(shown.contains("a\\rb.md"), "{shown:?}");
            assert!(shown.contains("go\\u{7f}d"), "{shown:?}");
            assert!(shown.contains("go\\u{9b}d"), "{shown:?}");
            assert!(shown.contains("bilbo \\u{1b}[2J"), "{shown:?}");
        }
    }

    #[test]
    fn every_store_notice_is_a_message() {
        let cases = [
            (
                Notice::Waiting,
                Mark::Info,
                "waiting for another bilbo to finish writing the store",
            ),
            (
                Notice::CutTornTail {
                    path: PathBuf::from("/s/open.seg"),
                    offset: 12,
                    bytes: 20,
                },
                Mark::Warning,
                "cut 20 bytes of a torn frame at byte 12 of /s/open.seg",
            ),
            (
                Notice::RebuiltCatalog {
                    entries: 3,
                    segments: 1,
                },
                Mark::Info,
                "rebuilt the catalog from the store: 3 entries in 1 segment",
            ),
            (
                Notice::RebuiltCatalog {
                    entries: 1,
                    segments: 2,
                },
                Mark::Info,
                "rebuilt the catalog from the store: 1 entry in 2 segments",
            ),
        ];
        for (notice, mark, text) in cases {
            let message = notice_message(&notice);
            assert_eq!(message.mark, mark);
            assert_eq!(message.text, text);
        }
    }

    #[test]
    fn each_standing_with_no_search_has_its_sentence() {
        let path = || PathBuf::from("/c/cache");
        let cases = [
            (
                Stand::NoIndex,
                Cache::Absent,
                "the store has no search index bilbo can use; bilbo reindex makes it",
            ),
            (
                Stand::OtherManifest,
                Cache::Own(path()),
                "the search index was made with other settings or by another bilbo; bilbo reindex makes it again",
            ),
            (
                Stand::Withheld,
                Cache::Unlocked,
                "no bilbo has written this store from this state folder, so nothing protects its search index while it is read; bilbo refresh sets it up",
            ),
            (
                Stand::Withheld,
                Cache::NoCatalog(path()),
                "the cache folder /c/cache holds no catalog of this store, so its search index cannot be trusted; bilbo refresh makes both again",
            ),
            (
                Stand::Withheld,
                Cache::OtherStore(path()),
                "the cache folder /c/cache holds another store's catalog; set paths.cache to a folder of this store's own",
            ),
            (
                Stand::Withheld,
                Cache::Unsafe(path()),
                "/c/cache is not this user's alone, or could not be checked; bilbo reads no search index under it",
            ),
        ];
        for (stand, cache, text) in cases {
            let message = unsearched(stand, &cache).expect("a sentence");
            assert_eq!(message.mark, Mark::Error);
            assert_eq!(message.text, text);
            assert!(message.details.is_empty());
        }
        for (stand, cache) in [
            (Stand::Withheld, Cache::Own(path())),
            (Stand::Withheld, Cache::Absent),
            (Stand::Current, Cache::Own(path())),
            (Stand::Behind(2), Cache::Own(path())),
            (Stand::Unknown, Cache::Own(path())),
        ] {
            assert_eq!(unsearched(stand, &cache), None);
        }
    }

    fn at(columns: usize) -> View {
        View {
            columns,
            home: Some("/home/me"),
            ..View::HUMAN
        }
    }

    const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DA";

    #[test]
    fn a_command_in_a_sentence_is_cyan_to_a_person_and_bare_to_a_pipe() {
        let said = then_command(
            Mark::Info,
            "the index is behind; ",
            "bilbo refresh",
            " brings it up",
        );
        assert_eq!(
            said.human_lines(&View::HUMAN),
            ["\x1b[34m●\x1b[39m  the index is behind; \x1b[36mbilbo refresh\x1b[39m brings it up"]
        );
        assert_eq!(
            said.plain_lines(),
            ["bilbo: the index is behind; bilbo refresh brings it up"]
        );
    }

    #[test]
    fn a_message_wraps_at_the_windows_width_and_stays_whole_in_a_pipe() {
        let said = Message::error("one two three four five six seven eight nine ten eleven twelve");
        let lines = said.human_lines(&View {
            paint: false,
            ..at(40)
        });
        assert_eq!(
            lines,
            [
                "■  one two three four five six seven",
                "   eight nine ten eleven twelve"
            ]
        );
        assert!(lines.iter().all(|line| line.chars().count() <= 40));
        assert_eq!(
            said.plain_lines(),
            ["bilbo: one two three four five six seven eight nine ten eleven twelve"]
        );
    }

    #[test]
    fn a_home_path_is_short_to_a_person_and_whole_to_a_pipe() {
        let said = Message::warning("cannot read /home/me/notes/x.md: no such file or folder");
        assert_eq!(
            said.human_lines(&View {
                paint: false,
                ..at(80)
            }),
            ["▲  cannot read ~/notes/x.md: no such file or folder"]
        );
        assert_eq!(
            said.plain_lines(),
            ["bilbo: cannot read /home/me/notes/x.md: no such file or folder"]
        );
    }

    #[test]
    fn a_command_is_never_broken_by_a_wrap() {
        let view = at(40);
        let said = then_command(
            Mark::Info,
            "the index is behind the store by 3 entries; ",
            "bilbo refresh",
            " brings it up to date",
        );
        assert_eq!(
            said.human_lines(&view),
            [
                "\x1b[34m●\x1b[39m  the index is behind the store by 3",
                "   entries; \x1b[36mbilbo refresh\x1b[39m brings it up",
                "   to date"
            ]
        );
        let long = then_command(
            Mark::Info,
            "run ",
            "bilbo read 01JC5Q3V7XKM4P8R2T6W9YB0DA#g2 --budget 4000",
            " now",
        );
        assert_eq!(
            long.human_lines(&view),
            [
                "\x1b[34m●\x1b[39m  run",
                "   \x1b[36mbilbo read 01JC5Q3V7XKM4P8R2T6W9YB0DA#g2 --budget 4000\x1b[39m",
                "   now"
            ]
        );
    }

    #[test]
    fn a_quoted_run_is_one_word_and_keeps_its_home() {
        let said = Message::info(
            "passed over '/home/me/my notes/a.md': its entry was forgotten; bilbo remember '/home/me/my notes/a.md' keeps it again",
        );
        let lines = said.human_lines(&View {
            paint: false,
            ..at(40)
        });
        assert_eq!(
            lines,
            [
                "●  passed over '/home/me/my notes/a.md':",
                "   its entry was forgotten; bilbo",
                "   remember '/home/me/my notes/a.md'",
                "   keeps it again"
            ]
        );
    }

    #[test]
    fn a_literal_detail_is_never_wrapped_or_shortened() {
        let long = format!("path = \"/home/me/{}\"", "a".repeat(100));
        let mut said = Message::error(
            "cannot save the follow in /c/config.toml: it is locked; add these lines to it:",
        );
        said.details = vec![Detail::Literal(format!("[[follow]]\n{long}\n"))];
        let lines = said.human_lines(&View {
            paint: false,
            ..at(40)
        });
        assert_eq!(lines[0], "■  cannot save the follow in");
        assert_eq!(lines[lines.len() - 2], "   [[follow]]");
        assert_eq!(lines[lines.len() - 1], format!("   {long}"));
        assert_eq!(
            said.human_lines(&at(40)).last().map(String::as_str),
            Some(format!("   \x1b[2m{long}\x1b[22m").as_str())
        );
        assert_eq!(
            said.plain_lines()[1..],
            ["bilbo: [[follow]]".to_owned(), format!("bilbo: {long}")]
        );
        let mut marked = Message::error("cannot save");
        marked.details = vec![Detail::Literal("path = \"a\u{202e}b\"".to_owned())];
        assert_eq!(
            marked.human_lines(&View {
                paint: false,
                ..at(80)
            })[1],
            "   path = \"a\\u202Eb\""
        );
        assert_eq!(marked.plain_lines()[1], "bilbo: path = \"a\u{202e}b\"");
    }

    #[test]
    fn a_label_is_data_and_is_neither_shortened_nor_broken() {
        let label = "/home/me/my notes/a.md";
        let head = format!("forgot {ID}: its label was ");
        let said = Message::made_of(Mark::Info, &[Piece::Words(&head), Piece::Data(label)]);
        let lines = said.human_lines(&View {
            paint: false,
            ..at(40)
        });
        assert_eq!(
            lines,
            [
                format!("●  forgot {ID}:"),
                format!("   its label was {label}")
            ]
        );
        let as_words = Message::info(&format!("{head}{label}"));
        assert!(
            as_words
                .human_lines(&View {
                    paint: false,
                    ..at(40)
                })
                .iter()
                .any(|line| line.contains("~/my notes/a.md"))
        );
        assert_eq!(said.plain_lines(), [format!("bilbo: {head}{label}")]);
    }

    #[test]
    fn each_label_of_a_ref_that_names_several_is_data() {
        use bilbo_entries::read::Error;
        use bilbo_store::id::Id;
        use bilbo_store::labels::CaptureLabel;

        let id = |text: &str| Id::parse(text).expect("an id");
        let label = |text: &str| Some(CaptureLabel::new(text.to_owned()).expect("a label"));
        let a = "01JC5Q3V7XKM4P8R2T6W9YB0DA";
        let b = "01JC5Q3V7XKM4P8R2T6W9YB0DB";
        let c = "01JC5Q3V7XKM4P8R2T6W9YB0DC";
        let two = Error::Ambiguous {
            given: "YB0D".to_owned(),
            entries: vec![
                (id(a), label("file:/tmp/old /home/me/a.md")),
                (id(b), label("file:/home/me/my notes/b.md")),
            ],
            listed: 2,
        };
        let said = ambiguous(&two, Mark::Error).expect("a message");
        let warned = ambiguous(&two, Mark::Warning).expect("a message");
        assert_eq!(warned.mark, Mark::Warning);
        assert_eq!(warned.plain_lines(), said.plain_lines());
        for message in [&said, &warned] {
            let data: Vec<&str> = message
                .runs
                .iter()
                .filter(|run| run.kind == super::Kind::Data)
                .map(|run| &message.text[run.start..run.end])
                .collect();
            assert_eq!(
                data,
                ["file:/tmp/old /home/me/a.md", "file:/home/me/my notes/b.md"]
            );
        }
        assert_eq!(said.plain_lines(), [format!("bilbo: {two}")]);
        assert_eq!(
            said.plain_lines(),
            [format!(
                "bilbo: YB0D names 2 entries: {a} (file:/tmp/old /home/me/a.md), {b} (file:/home/me/my notes/b.md); give the id of one"
            )]
        );
        let lines = said.human_lines(&View {
            paint: false,
            ..at(40)
        });
        assert!(lines.iter().all(|line| !line.contains('~')), "{lines:?}");
        assert!(
            lines
                .iter()
                .any(|line| line.contains("(file:/tmp/old /home/me/a.md),")),
            "{lines:?}"
        );
        let three = Error::Ambiguous {
            given: "YB0D".to_owned(),
            entries: vec![(id(a), label("file:/n/a.md")), (id(b), None), (id(c), None)],
            listed: 2,
        };
        assert_eq!(
            ambiguous(&three, Mark::Error)
                .expect("a message")
                .plain_lines(),
            [format!("bilbo: {three}")]
        );
        assert!(
            ambiguous(&three, Mark::Error)
                .expect("a message")
                .text
                .ends_with(" and 1 more; give the id of one")
        );
    }

    #[test]
    fn the_count_is_singular_at_one_and_grouped_at_a_thousand() {
        let torn = |bytes| Notice::CutTornTail {
            path: PathBuf::from("/s/open.seg"),
            offset: 4096,
            bytes,
        };
        let rebuilt = |entries, segments| Notice::RebuiltCatalog { entries, segments };
        for (notice, text) in [
            (
                torn(1),
                "cut 1 byte of a torn frame at byte 4096 of /s/open.seg",
            ),
            (
                torn(1240),
                "cut 1,240 bytes of a torn frame at byte 4096 of /s/open.seg",
            ),
            (
                rebuilt(1, 1),
                "rebuilt the catalog from the store: 1 entry in 1 segment",
            ),
            (
                rebuilt(1240, 3),
                "rebuilt the catalog from the store: 1,240 entries in 3 segments",
            ),
        ] {
            assert_eq!(notice_message(&notice).text, text);
        }
    }

    #[test]
    fn a_line_feed_in_a_piece_is_a_new_line_to_a_pipe() {
        let cache = Cache::NoCatalog(PathBuf::from("/tmp/a\nb"));
        let said = unsearched(Stand::Withheld, &cache).expect("a sentence");
        assert_eq!(
            said.plain_lines(),
            [
                "bilbo: the cache folder /tmp/a",
                "bilbo: b holds no catalog of this store, so its search index cannot be trusted; bilbo refresh makes both again"
            ]
        );
    }

    #[test]
    fn a_quoted_value_is_shown_exact() {
        use bilbo_search::recall::scope::Unnamed;
        let said = super::unnamed_value("--in", "it's /home/me/x", &Unnamed::Nothing, "then");
        assert_eq!(
            said.human_lines(&View {
                paint: false,
                ..at(80)
            }),
            ["▲  --in 'it's /home/me/x' names no entry"]
        );
        assert_eq!(
            said.plain_lines(),
            ["bilbo: --in 'it's /home/me/x' names no entry"]
        );
    }

    #[test]
    fn a_see_line_wraps_at_the_window() {
        let mut said = Message::error("x");
        said.details = vec![Detail::Command {
            lead: "see",
            command: "bilbo --help".to_owned(),
        }];
        let narrow = View {
            columns: 18,
            ..View::HUMAN
        };
        assert_eq!(
            said.human_lines(&narrow),
            [
                "\x1b[31m■\x1b[39m  x".to_owned(),
                "   \x1b[2msee\x1b[22m".to_owned(),
                "   \x1b[36mbilbo --help\x1b[39m".to_owned()
            ]
        );
        assert_eq!(
            said.human_lines(&View::HUMAN)[1],
            "   \x1b[2msee\x1b[22m \x1b[36mbilbo --help\x1b[39m"
        );
        assert_eq!(said.plain_lines()[1], "bilbo: see 'bilbo --help'");
    }

    #[test]
    fn a_word_is_written_for_a_shell() {
        use super::shell_word;
        for (text, word) in [
            ("/home/me/src/shed", "/home/me/src/shed"),
            ("a.b-c_d+e:f@g%h,i=j", "a.b-c_d+e:f@g%h,i=j"),
            ("", "''"),
            ("=ls", "'=ls'"),
            ("two words", "'two words'"),
            ("it's", "'it'\\''s'"),
            ("$HOME", "'$HOME'"),
        ] {
            assert_eq!(shell_word(text), word, "{text:?}");
        }
    }
}
