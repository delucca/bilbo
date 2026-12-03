use crate::console::message::line;
use crate::console::text::{group, noun};
use crate::console::theme::{Style, paint};
use crate::console::view::View;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Name,
    Number,
    Count,
    Meta,
    Plain,
    Ordinal,
    Attention,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub role: Role,
    pub text: String,
    pub noun: String,
}

impl Cell {
    pub fn new(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            text: text.into(),
            noun: String::new(),
        }
    }

    pub fn count(number: u64, one: &str, many: &str) -> Self {
        Self {
            role: Role::Count,
            text: group(number),
            noun: noun(number, one, many).to_owned(),
        }
    }
}

struct Shown {
    role: Role,
    text: String,
    noun: String,
}

fn width(text: &str) -> usize {
    text.chars().count()
}

pub fn rows(view: &View, table: &[Vec<Cell>]) -> Vec<String> {
    let shown: Vec<Vec<Shown>> = table
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| Shown {
                    role: cell.role,
                    text: line(view, &cell.text),
                    noun: line(view, &cell.noun),
                })
                .collect()
        })
        .collect();
    let columns = shown.iter().map(Vec::len).max().unwrap_or(0);
    let column = |at: usize| shown.iter().filter_map(move |row| row.get(at));
    let numbers: Vec<usize> = (0..columns)
        .map(|at| {
            column(at)
                .filter(|cell| cell.role == Role::Count)
                .map(|cell| width(&cell.text))
                .max()
                .unwrap_or(0)
        })
        .collect();
    let nouns: Vec<usize> = (0..columns)
        .map(|at| column(at).map(|cell| width(&cell.noun)).max().unwrap_or(0))
        .collect();
    let widths: Vec<usize> = (0..columns)
        .map(|at| {
            column(at)
                .map(|cell| {
                    if cell.role == Role::Count {
                        0
                    } else {
                        width(&cell.text)
                    }
                })
                .max()
                .unwrap_or(0)
                .max(if numbers[at] > 0 {
                    numbers[at] + 1 + nouns[at]
                } else {
                    0
                })
        })
        .collect();
    shown
        .iter()
        .map(|row| {
            let mut out = String::new();
            for (at, cell) in row.iter().enumerate() {
                if at > 0 {
                    out.push_str("  ");
                }
                let last = at + 1 == row.len();
                let style = match cell.role {
                    Role::Name | Role::Ordinal => Some(Style::Name),
                    Role::Attention => Some(Style::Attention),
                    Role::Meta => Some(Style::Note),
                    Role::Number | Role::Count | Role::Plain => None,
                };
                let painted = |text: &str| {
                    style.map_or_else(|| text.to_owned(), |style| paint(view, style, text))
                };
                match cell.role {
                    Role::Count => {
                        let own = numbers[at] + 1 + nouns[at];
                        out.push_str(
                            &" ".repeat(widths[at] - own + numbers[at] - width(&cell.text)),
                        );
                        out.push_str(&cell.text);
                        out.push(' ');
                        out.push_str(&cell.noun);
                        if !last {
                            out.push_str(&" ".repeat(nouns[at] - width(&cell.noun)));
                        }
                    }
                    Role::Number | Role::Ordinal => {
                        out.push_str(&" ".repeat(widths[at] - width(&cell.text)));
                        out.push_str(&painted(&cell.text));
                    }
                    _ => {
                        out.push_str(&painted(&cell.text));
                        if !last {
                            out.push_str(&" ".repeat(widths[at] - width(&cell.text)));
                        }
                    }
                }
            }
            out
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Cell, Role, rows};
    use crate::console::view::View;

    fn table() -> Vec<Vec<Cell>> {
        [
            ("garden", "40", "markdown"),
            ("shed", "213", "session"),
            ("a-long-tag", "1", "-"),
        ]
        .into_iter()
        .map(|(name, number, kind)| {
            vec![
                Cell::new(Role::Name, name),
                Cell::new(Role::Number, number),
                Cell::new(Role::Meta, kind),
            ]
        })
        .collect()
    }

    #[test]
    fn columns_stand_two_apart_and_numbers_to_the_right() {
        assert_eq!(
            rows(&View::PLAIN, &table()),
            [
                "garden       40  markdown",
                "shed        213  session",
                "a-long-tag    1  -"
            ]
        );
        assert_eq!(
            rows(&View::HUMAN, &table())[1],
            "\x1b[1mshed\x1b[22m        213  \x1b[2msession\x1b[22m"
        );
        let tags: Vec<Vec<Cell>> = [
            ("tag:carpentry-docs", 40, "markdown 40"),
            ("tag:garden", 213, "markdown 4, session 209"),
            ("tag:shed", 1, "markdown 1"),
        ]
        .into_iter()
        .map(|(name, number, kinds)| {
            vec![
                Cell::new(Role::Name, name),
                Cell::count(number, "entry", "entries"),
                Cell::new(Role::Meta, kinds),
            ]
        })
        .collect();
        assert_eq!(
            rows(&View::PLAIN, &tags),
            [
                "tag:carpentry-docs   40 entries  markdown 40",
                "tag:garden          213 entries  markdown 4, session 209",
                "tag:shed              1 entry    markdown 1"
            ]
        );
    }

    #[test]
    fn a_row_wider_than_the_window_is_not_cut() {
        let long = "x".repeat(120);
        let table = vec![vec![
            Cell::new(Role::Name, long.clone()),
            Cell::new(Role::Number, "1"),
        ]];
        let lines = rows(&View::PLAIN, &table);
        assert_eq!(lines, [format!("{long}  1")]);
        assert!(lines[0].chars().count() > View::PLAIN.columns);
        let human = rows(&View::HUMAN, &table);
        assert_eq!(human, [format!("\x1b[1m{long}\x1b[22m  1")]);
    }

    #[test]
    fn an_ordinal_is_bold_to_the_right_and_a_word_can_ask_for_attention() {
        let row = |ordinal: &str, word: Cell, last: Cell| {
            vec![Cell::new(Role::Ordinal, ordinal), word, last]
        };
        let table = vec![
            row(
                "3",
                Cell::new(Role::Attention, "late"),
                Cell::new(Role::Plain, "x"),
            ),
            row(
                "11",
                Cell::new(Role::Plain, "on time"),
                Cell::new(Role::Meta, "y"),
            ),
        ];
        assert_eq!(
            rows(&View::PLAIN, &table),
            [" 3  late     x", "11  on time  y"]
        );
        assert_eq!(
            rows(&View::HUMAN, &table),
            [
                " \x1b[1m3\x1b[22m  \x1b[33mlate\x1b[39m     x",
                "\x1b[1m11\x1b[22m  on time  \x1b[2my\x1b[22m"
            ]
        );
    }
}
