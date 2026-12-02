use crate::console::message::line;
use crate::console::theme::{Style, paint};
use crate::console::view::View;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Name,
    Number,
    Meta,
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub role: Role,
    pub text: String,
}

impl Cell {
    pub fn new(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            text: text.into(),
        }
    }
}

pub fn rows(view: &View, table: &[Vec<Cell>]) -> Vec<String> {
    let shown: Vec<Vec<(Role, String)>> = table
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| (cell.role, line(view, &cell.text)))
                .collect()
        })
        .collect();
    let columns = shown.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns)
        .map(|at| {
            shown
                .iter()
                .filter_map(|row| row.get(at))
                .map(|(_, text)| text.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    shown
        .iter()
        .map(|row| {
            let mut out = String::new();
            for (at, (role, text)) in row.iter().enumerate() {
                if at > 0 {
                    out.push_str("  ");
                }
                let pad = widths[at].saturating_sub(text.chars().count());
                let style = match role {
                    Role::Name => Some(Style::Name),
                    Role::Meta => Some(Style::Note),
                    Role::Number | Role::Plain => None,
                };
                let painted = style.map_or_else(|| text.clone(), |style| paint(view, style, text));
                if *role == Role::Number {
                    out.push_str(&" ".repeat(pad));
                    out.push_str(&painted);
                } else {
                    out.push_str(&painted);
                    if at + 1 < row.len() {
                        out.push_str(&" ".repeat(pad));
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
    }
}
