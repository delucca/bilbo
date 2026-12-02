use std::ops::Range;

use crate::console::theme::{ESC, Glyph, Mark, Style, paint};
use crate::console::view::View;

pub const WIDTH: usize = 80;
pub const BOX_TEXT: usize = 74;
pub const ADD_ROW: usize = WIDTH - 6;
pub const MASK_FIELD: usize = 76;
pub const BODY: usize = WIDTH - 3;

fn glyph(view: &View, glyph: Glyph) -> &'static str {
    glyph.text(view.unicode)
}

fn tone(view: &View, style: Style, glyph_kind: Glyph) -> String {
    paint(view, style, glyph(view, glyph_kind))
}

fn dim(view: &View, text: &str) -> String {
    paint(view, Style::Note, text)
}

fn bar(view: &View) -> String {
    tone(view, Style::Note, Glyph::Bar)
}

pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(found) = chars.next() {
        if found == char::from(ESC) {
            for skipped in chars.by_ref() {
                if skipped == 'm' {
                    break;
                }
            }
        } else {
            out.push(found);
        }
    }
    out
}

pub fn cut(view: &View, text: &str, room: usize) -> String {
    if text.chars().count() <= room {
        return text.to_owned();
    }
    let ellipsis = glyph(view, Glyph::Ellipsis);
    let keep = room.saturating_sub(ellipsis.chars().count());
    let mark: String = ellipsis.chars().take(room).collect();
    format!("{}{mark}", text.chars().take(keep).collect::<String>())
}

pub fn tail(view: &View, text: &str, room: usize) -> String {
    let count = text.chars().count();
    if count <= room {
        return text.to_owned();
    }
    let ellipsis = glyph(view, Glyph::Ellipsis);
    let keep = room.saturating_sub(ellipsis.chars().count());
    format!(
        "{ellipsis}{}",
        text.chars().skip(count - keep).collect::<String>()
    )
}

pub fn marked(view: &View, text: String) -> String {
    if view.paint {
        text
    } else {
        format!("{text}  {}", glyph(view, Glyph::Marked))
    }
}

pub fn spaced(text: &str, room: usize) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split(' ') {
        if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > room {
            rows.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    rows.push(current);
    rows
}

pub fn wrap(view: &View, text: &str, first: usize, rest: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut room = first;
    let mut hard = first;
    for word in text.split(' ') {
        let joined = current.chars().count() + 1 + word.chars().count();
        if !current.is_empty() && joined > room {
            lines.push(cut(view, &current, hard));
            current = format!("  {word}");
            room = rest;
            hard = rest + 2;
        } else if current.is_empty() {
            current = word.to_owned();
        } else {
            current = format!("{current} {word}");
        }
    }
    lines.push(cut(view, &current, hard));
    lines
}

pub fn fold_lines(answer: &str) -> Vec<String> {
    let tokens: Vec<&str> = answer.split(", ").collect();
    let mut lines = Vec::new();
    let mut current = String::new();
    for (at, token) in tokens.iter().enumerate() {
        let piece = if at + 1 < tokens.len() {
            format!("{token},")
        } else {
            (*token).to_owned()
        };
        if !current.is_empty() && 3 + current.chars().count() + 1 + piece.chars().count() > WIDTH {
            lines.push(std::mem::take(&mut current));
            current = piece;
        } else if current.is_empty() {
            current = piece;
        } else {
            current = format!("{current} {piece}");
        }
    }
    lines.push(current);
    lines.retain(|line| !line.is_empty());
    lines
}

pub fn keys_line(view: &View, pairs: &[(&str, &str)]) -> String {
    let separator = dim(view, &format!(" {} ", glyph(view, Glyph::Dot)));
    pairs
        .iter()
        .map(|(key, label)| {
            let lead = if key.is_empty() {
                String::new()
            } else {
                format!("{} ", paint(view, Style::Command, key))
            };
            format!("{lead}{}", dim(view, label))
        })
        .collect::<Vec<_>>()
        .join(&separator)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Title(String),
    Text(Vec<String>),
    Warning { head: String, why: String },
    Failure { head: String, details: Vec<String> },
    Fold { question: String, answer: String },
    Plan { title: String, lines: Vec<String> },
    Saved(String),
    End(String),
    Stop { head: String, last: String },
    Shut(String),
}

impl Block {
    pub fn kept(&self) -> bool {
        matches!(
            self,
            Block::Title(_)
                | Block::Saved(_)
                | Block::End(_)
                | Block::Failure { .. }
                | Block::Stop { .. }
                | Block::Shut(_)
        )
    }

    pub fn lines(&self, view: &View) -> Vec<String> {
        let bar = bar(view);
        match self {
            Block::Title(text) => vec![
                format!("{}  {text}", tone(view, Style::Note, Glyph::Top)),
                bar,
            ],
            Block::Text(lines) => {
                let mut out = vec![format!(
                    "{}  {}",
                    tone(view, Style::Mark(Mark::Info), Glyph::Info),
                    cut(view, lines.first().map_or("", String::as_str), BODY)
                )];
                out.extend(
                    lines
                        .iter()
                        .skip(1)
                        .map(|line| format!("{bar}  {}", cut(view, line, BODY))),
                );
                out.push(bar);
                out
            }
            Block::Warning { head, why } => vec![
                format!(
                    "{}  {}",
                    tone(view, Style::Mark(Mark::Warning), Glyph::Warn),
                    paint(view, Style::Mark(Mark::Warning), &cut(view, head, BODY))
                ),
                format!("{bar}  {}", dim(view, &cut(view, why, BODY))),
                bar,
            ],
            Block::Failure { head, details } => {
                let mut out = vec![format!(
                    "{}  {}",
                    tone(view, Style::Mark(Mark::Warning), Glyph::Warn),
                    paint(view, Style::Mark(Mark::Warning), &cut(view, head, BODY))
                )];
                for detail in details {
                    for row in spaced(detail, BODY) {
                        out.push(format!("{bar}  {}", dim(view, &cut(view, &row, BODY))));
                    }
                }
                out.push(bar);
                out
            }
            Block::Fold { question, answer } => {
                let mut out = vec![format!(
                    "{}  {}",
                    tone(view, Style::Mark(Mark::Done), Glyph::Done),
                    cut(view, question, BODY)
                )];
                let rows: Vec<String> = fold_lines(answer)
                    .iter()
                    .map(|line| format!("{bar}  {}", dim(view, &cut(view, line, BODY))))
                    .collect();
                if rows.is_empty() {
                    out.push(bar.clone());
                } else {
                    out.extend(rows);
                }
                out.push(bar);
                out
            }
            Block::Plan { title, lines } => plan(view, title, lines),
            Block::Saved(text) => vec![
                format!(
                    "{}  {}",
                    tone(view, Style::Mark(Mark::Done), Glyph::Saved),
                    cut(view, text, BODY)
                ),
                bar,
            ],
            Block::End(text) => vec![format!(
                "{}  {text}",
                tone(view, Style::Note, Glyph::Bottom)
            )],
            Block::Shut(text) => vec![red(
                view,
                &format!("{}  {text}", glyph(view, Glyph::Bottom)),
            )],
            Block::Stop { head, last } => vec![
                red(view, &format!("{}  {head}", glyph(view, Glyph::Error))),
                red(view, glyph(view, Glyph::Bar)),
                red(view, &format!("{}  {last}", glyph(view, Glyph::Bottom))),
            ],
        }
    }

    pub fn drawn(&self, view: &View, dimmed: bool) -> Vec<String> {
        let lines = self.lines(view);
        if dimmed && !self.kept() {
            lines.iter().map(|line| dim(view, &plain(line))).collect()
        } else {
            lines
        }
    }
}

fn red(view: &View, text: &str) -> String {
    paint(view, Style::Mark(Mark::Error), text)
}

fn plan(view: &View, title: &str, data: &[String]) -> Vec<String> {
    let wrapped: Vec<String> = data
        .iter()
        .flat_map(|line| wrap(view, line, BOX_TEXT, BOX_TEXT - 2))
        .collect();
    let widest = wrapped
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    let inner = widest + 4;
    let title_text = format!("{title} ");
    let rule = glyph(view, Glyph::Rule);
    let side = bar(view);
    let blank = dim(
        view,
        &format!(
            "{}{}{}",
            glyph(view, Glyph::Bar),
            " ".repeat(inner),
            glyph(view, Glyph::Bar)
        ),
    );
    let mut out = vec![format!(
        "{}  {title_text}{}",
        tone(view, Style::Note, Glyph::Done),
        dim(
            view,
            &format!(
                "{}{}",
                rule.repeat(inner.saturating_sub(title_text.chars().count() + 2)),
                glyph(view, Glyph::RightTop)
            )
        )
    )];
    out.push(blank.clone());
    for line in &wrapped {
        let pad = " ".repeat((inner - 2).saturating_sub(line.chars().count()));
        out.push(format!("{side}  {line}{pad}{side}"));
    }
    out.push(blank);
    out.push(dim(
        view,
        &format!(
            "{}{}{}",
            glyph(view, Glyph::Join),
            rule.repeat(inner),
            glyph(view, Glyph::RightBottom)
        ),
    ));
    out.push(side);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asking {
    Open,
    Refused,
}

impl Asking {
    pub fn style(self) -> Style {
        match self {
            Asking::Open => Style::Turn,
            Asking::Refused => Style::Mark(Mark::Warning),
        }
    }

    pub fn bar(self, view: &View) -> String {
        tone(view, self.style(), Glyph::Bar)
    }

    pub fn lead(self, view: &View) -> String {
        let lead = match self {
            Asking::Open => Glyph::Active,
            Asking::Refused => Glyph::Warn,
        };
        tone(view, self.style(), lead)
    }

    pub fn corner(self, view: &View) -> String {
        tone(view, self.style(), Glyph::Bottom)
    }
}

pub fn list_row(view: &View, asking: Asking, checked: bool, label: &str, here: bool) -> String {
    let boxed = if checked {
        tone(view, Style::On, Glyph::Checked)
    } else {
        tone(view, Style::Note, Glyph::Unchecked)
    };
    let marked = if here && !view.paint {
        2 + glyph(view, Glyph::Marked).chars().count()
    } else {
        0
    };
    let taken = 3
        + glyph(
            view,
            if checked {
                Glyph::Checked
            } else {
                Glyph::Unchecked
            },
        )
        .chars()
        .count()
        + 1
        + marked;
    let label = cut(view, label, WIDTH - taken);
    let label = if here { label } else { dim(view, &label) };
    format!("{}  {boxed} {label}", asking.bar(view))
}

pub fn choice_row(view: &View, asking: Asking, chosen: bool, name: &str) -> String {
    let body = if chosen {
        format!("{} {name}", tone(view, Style::On, Glyph::Chosen))
    } else {
        dim(view, &format!("{} {name}", glyph(view, Glyph::NotChosen)))
    };
    format!("{}  {body}", asking.bar(view))
}

pub fn yes_no_row(view: &View, asking: Asking, yes: bool, words: (&str, &str)) -> String {
    let mark = |on: bool| {
        if on {
            tone(view, Style::On, Glyph::Chosen)
        } else {
            tone(view, Style::Note, Glyph::NotChosen)
        }
    };
    format!(
        "{}  {} {} / {} {}",
        asking.bar(view),
        mark(yes),
        words.0,
        mark(!yes),
        words.1
    )
}

pub fn mask(view: &View, typed: usize) -> String {
    if typed <= MASK_FIELD {
        return "*".repeat(typed);
    }
    let ellipsis = glyph(view, Glyph::Ellipsis);
    format!(
        "{ellipsis}{}",
        "*".repeat(MASK_FIELD - ellipsis.chars().count())
    )
}

fn lines_word(count: usize) -> String {
    if count == 1 {
        "1 line".to_owned()
    } else {
        format!("{count} lines")
    }
}

pub fn above(view: &View, count: usize) -> String {
    hidden(view, count, "above")
}

pub fn below(view: &View, count: usize) -> String {
    hidden(view, count, "below")
}

fn hidden(view: &View, count: usize, side: &str) -> String {
    dim(
        view,
        &format!(
            "{}  {} {side} {} make the window taller to see them",
            glyph(view, Glyph::Bar),
            lines_word(count),
            glyph(view, Glyph::Dot)
        ),
    )
}

pub fn window_start(total: usize, focus: &Range<usize>, rows: usize) -> usize {
    if total <= rows || rows == 0 {
        0
    } else if focus.start + rows > total {
        total - rows
    } else {
        focus.start.saturating_sub(1)
    }
}

pub fn window(view: &View, lines: &[String], focus: Range<usize>, rows: usize) -> Vec<String> {
    let total = lines.len();
    if total <= rows || rows == 0 {
        return lines.to_vec();
    }
    let start = window_start(total, &focus, rows);
    let end = start + rows;
    let mut shown: Vec<String> = lines[start..end].to_vec();
    if start > 0 {
        shown[0] = above(view, start + 1);
    }
    if end < total {
        let last = shown.len() - 1;
        shown[last] = below(view, total - end + 1);
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::{Asking, Block, above, below, list_row, mask, plain, window};
    use crate::console::view::View;

    const ASCII: View = View {
        unicode: false,
        ..View::HUMAN
    };
    const UNPAINTED: View = View {
        paint: false,
        ..View::HUMAN
    };

    fn text(count: usize) -> Vec<String> {
        (0..count).map(|at| format!("line {at}")).collect()
    }

    fn dimmed(rows: &[&str]) -> Vec<String> {
        rows.iter()
            .map(|row| format!("\x1b[2m{row}\x1b[22m"))
            .collect()
    }

    #[test]
    fn a_failure_block_is_a_yellow_head_over_dim_lines_and_keeps_its_tones() {
        let block = Block::Failure {
            head: "Could not".to_owned(),
            details: vec!["Why".to_owned(), "Then run".to_owned()],
        };
        assert!(block.kept());
        assert_eq!(
            block.lines(&View::HUMAN),
            [
                "\u{1b}[33m▲\u{1b}[39m  \u{1b}[33mCould not\u{1b}[39m",
                "\u{1b}[2m│\u{1b}[22m  \u{1b}[2mWhy\u{1b}[22m",
                "\u{1b}[2m│\u{1b}[22m  \u{1b}[2mThen run\u{1b}[22m",
                "\u{1b}[2m│\u{1b}[22m",
            ]
        );
        assert_eq!(block.drawn(&View::HUMAN, true), block.lines(&View::HUMAN));
        let long = Block::Failure {
            head: "x".repeat(100),
            details: vec!["y".repeat(100)],
        };
        let plain_rows: Vec<String> = long.lines(&View::PLAIN).iter().map(|l| plain(l)).collect();
        assert!(plain_rows.iter().all(|row| row.chars().count() <= 80));
        assert_eq!(plain_rows[0], format!("!  {}...", "x".repeat(74)));

        let said = Block::Failure {
            head: "Could not".to_owned(),
            details: vec![format!(
                "cannot write /{}/key: Permission denied by the system",
                "a".repeat(60)
            )],
        }
        .lines(&View::PLAIN);
        let joined = said.join(" ");
        assert!(
            joined.contains("Permission") && joined.contains("denied by the system"),
            "{said:?}"
        );
        assert!(said.iter().all(|row| row.chars().count() <= 80));
    }

    #[test]
    fn a_dim_block_has_one_tone_and_its_kept_kinds_none() {
        let view = View::HUMAN;
        let text_block = Block::Text(vec!["Heads up".to_owned(), "More".to_owned()]);
        let warning = Block::Warning {
            head: "Refused".to_owned(),
            why: "Because".to_owned(),
        };
        let fold = Block::Fold {
            question: "Which?".to_owned(),
            answer: "a, b".to_owned(),
        };
        let plan = Block::Plan {
            title: "Setup will".to_owned(),
            lines: vec!["Do a thing".to_owned()],
        };
        let wide = "─".repeat(14);
        let blank = format!("│{}│", " ".repeat(14));
        let join = format!("├{wide}╯");
        let expected = [
            (&text_block, vec!["●  Heads up", "│  More", "│"]),
            (&warning, vec!["▲  Refused", "│  Because", "│"]),
            (&fold, vec!["◇  Which?", "│  a, b", "│"]),
            (
                &plan,
                vec![
                    "◇  Setup will ─╮",
                    blank.as_str(),
                    "│  Do a thing  │",
                    blank.as_str(),
                    join.as_str(),
                    "│",
                ],
            ),
        ];
        for (block, rows) in expected {
            assert!(!block.kept());
            assert!(block.lines(&view).iter().any(|line| line.contains("\x1b[")));
            assert_eq!(block.drawn(&view, true), dimmed(&rows));
            assert_eq!(block.drawn(&view, false), block.lines(&view));
            assert_eq!(
                block
                    .lines(&view)
                    .iter()
                    .map(|line| plain(line))
                    .collect::<Vec<_>>(),
                rows
            );
        }
        let kept = [
            Block::Title("bilbo setup".to_owned()),
            Block::Saved("Saved".to_owned()),
            Block::End("Done.".to_owned()),
            Block::Stop {
                head: "Stopped".to_owned(),
                last: "Cancelled.".to_owned(),
            },
            Block::Shut("Cancelled.".to_owned()),
        ];
        for block in &kept {
            assert!(block.kept());
            assert_eq!(block.drawn(&view, true), block.lines(&view));
        }
        assert_eq!(
            Block::Title("bilbo setup".to_owned()).lines(&View::PLAIN),
            ["+  bilbo setup", "|"]
        );
        assert_eq!(
            list_row(&View::PLAIN, Asking::Open, true, "Claude Code", true),
            "|  [x] Claude Code"
        );
    }

    #[test]
    fn the_mask_fills_its_field_with_either_glyph() {
        let stars = |count: usize| "*".repeat(count);
        assert_eq!(mask(&View::HUMAN, 0), "");
        assert_eq!(mask(&View::HUMAN, 76), stars(76));
        assert_eq!(mask(&ASCII, 76), stars(76));
        let long = mask(&View::HUMAN, 100);
        assert_eq!(long, format!("…{}", stars(75)));
        assert_eq!(long.chars().count(), 76);
        let long = mask(&ASCII, 100);
        assert_eq!(long, format!("...{}", stars(73)));
        assert_eq!(long.chars().count(), 76);
    }

    #[test]
    fn a_box_keeps_its_border_whatever_a_line_holds() {
        let word = "x".repeat(120);
        let block = Block::Plan {
            title: "Setup will".to_owned(),
            lines: vec!["Short line".to_owned(), format!("Send {word} now")],
        };
        let row = |left: &str, text: &str, right: &str| {
            format!(
                "{left}  {text}{}{right}",
                " ".repeat(76 - text.chars().count())
            )
        };
        let cutting = format!("  {}", "x".repeat(71));
        let cutting_ascii = format!("  {}", "x".repeat(69));
        let blank = |edge: &str| format!("{edge}{}{edge}", " ".repeat(78));
        let unicode = [
            format!("◇  Setup will {}╮", "─".repeat(65)),
            blank("│"),
            row("│", "Short line", "│"),
            row("│", "Send", "│"),
            row("│", &format!("{cutting}…"), "│"),
            row("│", "  now", "│"),
            blank("│"),
            format!("├{}╯", "─".repeat(78)),
            "│".to_owned(),
        ];
        assert_eq!(block.lines(&UNPAINTED), unicode);
        let ascii = [
            format!("o  Setup will {}+", "-".repeat(65)),
            blank("|"),
            row("|", "Short line", "|"),
            row("|", "Send", "|"),
            row("|", &format!("{cutting_ascii}..."), "|"),
            row("|", "  now", "|"),
            blank("|"),
            format!("+{}+", "-".repeat(78)),
            "|".to_owned(),
        ];
        assert_eq!(block.lines(&View::PLAIN), ascii);
        for line in block.lines(&View::PLAIN).iter().take(8) {
            assert_eq!(line.chars().count(), 80, "{line}");
        }
    }

    #[test]
    fn a_box_line_that_fits_is_never_cut() {
        let id = "m".repeat(72);
        let block = Block::Plan {
            title: "Setup will".to_owned(),
            lines: vec![format!("Use {id}")],
        };
        let lines = block.lines(&View::PLAIN);
        assert_eq!(lines[2], format!("|  Use{}|", " ".repeat(73)));
        assert_eq!(lines[3], format!("|    {id}  |"));
        assert!(!lines.iter().any(|line| line.contains("...")));
    }

    #[test]
    fn a_fold_that_fits_80_is_one_row() {
        let (first, second) = ("a".repeat(38), "b".repeat(37));
        let block = Block::Fold {
            question: "Which?".to_owned(),
            answer: format!("{first}, {second}"),
        };
        let lines = block.lines(&View::PLAIN);
        assert_eq!(
            lines,
            [
                "o  Which?".to_owned(),
                format!("|  {first}, {second}"),
                "|".to_owned()
            ]
        );
        assert_eq!(lines[1].chars().count(), 80);
    }

    #[test]
    fn no_row_of_a_fold_or_a_list_passes_80_columns() {
        let path = format!("/home/me/{}", "p".repeat(91));
        assert_eq!(path.chars().count(), 100);
        for (view, ellipsis, mark) in [(UNPAINTED, "…", "‹"), (View::PLAIN, "...", "<")] {
            let fold = Block::Fold {
                question: "Which?".to_owned(),
                answer: path.clone(),
            }
            .lines(&view);
            let marked = list_row(&view, Asking::Open, true, &path, true);
            let unchecked = list_row(&view, Asking::Open, false, &path, false);
            let lone = Block::Text(vec![path.clone(), path.clone()]).lines(&view);
            let warning = Block::Warning {
                head: path.clone(),
                why: path.clone(),
            }
            .lines(&view);
            let saved = Block::Saved(path.clone()).lines(&view);
            let after_mark = format!("{marked}  {mark}");
            for row in [
                &fold[1],
                &unchecked,
                &lone[0],
                &lone[1],
                &warning[0],
                &warning[1],
                &saved[0],
            ] {
                assert!(row.chars().count() <= 80, "{row}");
                assert!(row.ends_with(ellipsis), "{row}");
            }
            assert!(marked.ends_with(ellipsis), "{marked}");
            assert!(after_mark.chars().count() <= 80, "{after_mark}");
        }
    }

    #[test]
    fn the_window_of_a_tall_block() {
        let view = View::PLAIN;
        let lines = text(20);
        let rows = |from: usize, to: usize| lines[from..to].to_vec();
        let below_11 = "|  11 lines below | make the window taller to see them".to_owned();
        let above_5 = "|  5 lines above | make the window taller to see them".to_owned();
        let below_7 = "|  7 lines below | make the window taller to see them".to_owned();
        let above_11 = "|  11 lines above | make the window taller to see them".to_owned();
        let top = [rows(0, 9), vec![below_11]].concat();
        let middle = [vec![above_5], rows(5, 13), vec![below_7]].concat();
        let end = [vec![above_11], rows(11, 20)].concat();
        for (start, expected) in [(0, top), (5, middle), (13, end)] {
            let shown = window(&view, &lines, start..start + 7, 10);
            assert_eq!(shown, expected, "{start}");
            for line in &lines[start..start + 7] {
                assert!(shown.contains(line), "{start}: {line}");
            }
        }
        let above_of = |count: usize| above(&view, count);
        let below_of = |count: usize| below(&view, count);
        assert_eq!(
            above_of(5),
            "|  5 lines above | make the window taller to see them"
        );
        assert_eq!(
            below_of(1),
            "|  1 line below | make the window taller to see them"
        );
        assert_eq!(window(&view, &text(10), 3..6, 10), text(10));
        assert_eq!(window(&view, &lines, 3..10, 4).len(), 4);
    }
}
