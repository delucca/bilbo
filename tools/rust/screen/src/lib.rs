#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Style {
    weight: u8,
    colour: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    ch: char,
    style: Style,
}

const BLANK: Cell = Cell {
    ch: ' ',
    style: Style {
        weight: 0,
        colour: 0,
    },
};

#[derive(Debug, PartialEq, Eq)]
pub struct Unknown(pub String);

#[derive(Debug)]
pub struct Screen {
    rows: Vec<Vec<Cell>>,
    scrolled: Vec<Vec<Cell>>,
    row: usize,
    col: usize,
    width: usize,
    style: Style,
    cursor_shown: bool,
    wrap: bool,
    pending: Vec<u8>,
    owed: bool,
}

impl Screen {
    pub fn new(rows: usize, width: usize) -> Screen {
        Screen {
            rows: vec![Vec::new(); rows.max(1)],
            scrolled: Vec::new(),
            row: 0,
            col: 0,
            width,
            style: Style::default(),
            cursor_shown: true,
            wrap: true,
            pending: Vec::new(),
            owed: false,
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), Unknown> {
        self.pending.extend_from_slice(bytes);
        let data = std::mem::take(&mut self.pending);
        let text = match std::str::from_utf8(&data) {
            Ok(text) => text,
            Err(error) if error.error_len().is_none() => {
                std::str::from_utf8(&data[..error.valid_up_to()]).map_err(|_| unknown_bytes())?
            }
            Err(_) => return Err(unknown_bytes()),
        };
        let held = data.len() - text.len();
        let chars: Vec<char> = text.chars().collect();
        let mut at = 0;
        while at < chars.len() {
            match chars[at] {
                '\x1b' => match self.sequence(&chars[at..])? {
                    Some(used) => at += used,
                    None => {
                        let rest: String = chars[at..].iter().collect();
                        self.pending.extend_from_slice(rest.as_bytes());
                        break;
                    }
                },
                '\r' => {
                    self.owed = false;
                    self.col = 0;
                    at += 1;
                }
                '\n' => {
                    self.owed = false;
                    self.line_feed();
                    at += 1;
                }
                found if found.is_control() => {
                    return Err(Unknown(format!("control character {found:?}")));
                }
                found => {
                    self.put(found);
                    at += 1;
                }
            }
        }
        self.pending.extend_from_slice(&data[data.len() - held..]);
        Ok(())
    }

    pub fn finish(&self) -> Result<(), Unknown> {
        if self.pending.is_empty() {
            Ok(())
        } else {
            Err(Unknown(
                "the input ended inside a character or a sequence".to_owned(),
            ))
        }
    }

    pub fn rows(&self) -> Vec<String> {
        self.rows.iter().map(|row| plain(row)).collect()
    }

    pub fn scrolled(&self) -> Vec<String> {
        self.scrolled.iter().map(|row| plain(row)).collect()
    }

    pub fn painted(&self, row: usize) -> String {
        let mut out = String::new();
        let mut now = Style::default();
        let cells = &self.rows[row];
        let end = cells
            .iter()
            .rposition(|cell| cell.ch != ' ' || cell.style != Style::default())
            .map_or(0, |at| at + 1);
        for cell in &cells[..end] {
            if cell.style != now {
                if now != Style::default() {
                    out.push_str("\x1b[0m");
                }
                if cell.style.weight != 0 {
                    out.push_str(&format!("\x1b[{}m", cell.style.weight));
                }
                if cell.style.colour != 0 {
                    out.push_str(&format!("\x1b[{}m", cell.style.colour));
                }
                now = cell.style;
            }
            out.push(cell.ch);
        }
        if now != Style::default() {
            out.push_str("\x1b[0m");
        }
        out
    }

    pub fn cursor(&self) -> (usize, usize) {
        (self.row, self.col)
    }

    pub fn cursor_shown(&self) -> bool {
        self.cursor_shown
    }

    pub fn wrapping(&self) -> bool {
        self.wrap
    }

    fn line_feed(&mut self) {
        if self.row + 1 == self.rows.len() {
            let top = self.rows.remove(0);
            self.scrolled.push(top);
            self.rows.push(Vec::new());
        } else {
            self.row += 1;
        }
    }

    fn put(&mut self, ch: char) {
        if self.owed {
            self.owed = false;
            if self.wrap {
                self.col = 0;
                self.line_feed();
            }
        }
        let cells = &mut self.rows[self.row];
        while cells.len() <= self.col {
            cells.push(BLANK);
        }
        cells[self.col] = Cell {
            ch,
            style: self.style,
        };
        if self.col + 1 >= self.width {
            self.col = self.width.saturating_sub(1);
            self.owed = self.wrap;
        } else {
            self.col += 1;
        }
    }

    fn sequence(&mut self, chars: &[char]) -> Result<Option<usize>, Unknown> {
        let unknown = |used: usize| {
            Unknown(format!(
                "escape sequence {:?}",
                chars[..used.min(chars.len())].iter().collect::<String>()
            ))
        };
        let Some(&second) = chars.get(1) else {
            return Ok(None);
        };
        if second != '[' {
            return Err(unknown(2));
        }
        let mut end = 2;
        while end < chars.len() && !chars[end].is_ascii_alphabetic() {
            end += 1;
        }
        let body: String = chars[2..end].iter().collect();
        let Some(&last) = chars.get(end) else {
            return if could_still_be_known(&body) {
                Ok(None)
            } else {
                Err(unknown(chars.len()))
            };
        };
        let used = end + 1;
        match (body.as_str(), last) {
            ("?25", 'h') => self.cursor_shown = true,
            ("?25", 'l') => self.cursor_shown = false,
            ("?7", 'h') => self.wrap = true,
            ("?7", 'l') => self.wrap = false,
            ("", 'J') => {
                self.rows[self.row].truncate(self.col);
                for below in self.row + 1..self.rows.len() {
                    self.rows[below].clear();
                }
            }
            ("2", 'K') => self.rows[self.row].clear(),
            (count, 'A')
                if !count.is_empty() && count.chars().all(|digit| digit.is_ascii_digit()) =>
            {
                if count.starts_with('0') {
                    return Err(unknown(used));
                }
                let count: usize = count.parse().map_err(|_| unknown(used))?;
                self.owed = false;
                self.row = self.row.saturating_sub(count);
            }
            ("1" | "2", 'm') => {
                self.style.weight = body.parse().map_err(|_| unknown(used))?;
            }
            ("22", 'm') => self.style.weight = 0,
            ("39", 'm') => self.style.colour = 0,
            ("31" | "32" | "33" | "34" | "35" | "36", 'm') => {
                self.style.colour = body.parse().map_err(|_| unknown(used))?;
            }
            _ => return Err(unknown(used)),
        }
        Ok(Some(used))
    }
}

fn could_still_be_known(body: &str) -> bool {
    const BODIES: [&str; 12] = [
        "?25", "?7", "2", "22", "1", "31", "32", "33", "34", "35", "36", "39",
    ];
    body.is_empty()
        || BODIES.iter().any(|known| known.starts_with(body))
        || (body.chars().all(|digit| digit.is_ascii_digit()) && !body.starts_with('0'))
}

fn unknown_bytes() -> Unknown {
    Unknown("bytes that are no UTF-8".to_owned())
}

fn plain(cells: &[Cell]) -> String {
    let text: String = cells.iter().map(|cell| cell.ch).collect();
    text.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::Screen;

    #[test]
    fn a_window_shows_what_a_terminal_would_after_a_redraw() {
        let mut screen = Screen::new(6, 20);
        screen.feed(b"history\r\nold one\r\nold two").expect("fed");
        assert_eq!(screen.rows()[..3], ["history", "old one", "old two"]);
        screen
            .feed(b"\x1b[1A\r\x1b[Jnew\r\nnew \x1b[1mtwo\x1b[22m\r\nthree")
            .expect("fed");
        assert_eq!(
            screen.rows(),
            ["history", "new", "new two", "three", "", ""]
        );
        assert_eq!(screen.painted(2), "new \x1b[1mtwo\x1b[0m");
        screen.feed(b"\x1b[?25l\x1b[?7l").expect("fed");
        assert!(!screen.cursor_shown() && !screen.wrapping());
        screen.feed(b"\r\x1b[2Kx").expect("fed");
        assert_eq!(screen.rows()[3], "x");
        let mut halves = Screen::new(2, 10);
        let bytes = "é".as_bytes();
        halves.feed(&bytes[..1]).expect("fed");
        assert!(halves.finish().is_err());
        halves.feed(&bytes[1..]).expect("fed");
        halves.feed(b"\x1b").expect("fed");
        halves.feed(b"[1").expect("fed");
        assert!(halves.finish().is_err());
        halves.feed(b"mx").expect("fed");
        assert!(halves.finish().is_ok());
        assert_eq!(halves.rows()[0], "éx");
        assert_eq!(halves.painted(0), "é\x1b[1mx\x1b[0m");
    }

    #[test]
    fn a_line_feed_on_the_last_row_scrolls_and_a_move_up_stops_at_the_top() {
        let mut screen = Screen::new(4, 10);
        screen.feed(b"1\r\n2\r\n3\r\n4\r\n5\r\n6").expect("fed");
        assert_eq!(screen.scrolled(), ["1", "2"]);
        assert_eq!(screen.rows(), ["3", "4", "5", "6"]);
        screen.feed(b"\x1b[9A\r").expect("fed");
        assert_eq!(screen.cursor(), (0, 0));
        let mut narrow = Screen::new(2, 3);
        narrow.feed(b"\x1b[?7labcdef").expect("fed");
        assert_eq!(narrow.rows(), ["abf", ""]);
        narrow.feed(b"\x1b[?7h\r\ngh").expect("fed");
        assert_eq!(narrow.rows(), ["abf", "gh"]);
        let mut margin = Screen::new(2, 3);
        margin.feed(b"abc").expect("fed");
        assert_eq!(
            (margin.cursor(), margin.rows()),
            ((0, 2), vec!["abc".to_owned(), String::new()])
        );
        margin.feed(b"d").expect("fed");
        assert_eq!(margin.cursor(), (1, 1));
        assert_eq!(margin.rows(), ["abc", "d"]);
    }

    #[test]
    fn a_sequence_it_does_not_know_fails_the_test() {
        let mut screen = Screen::new(4, 10);
        assert!(screen.feed(b"\x1b[6n").is_err());
        assert!(screen.feed(b"\x1b[5;5H").is_err());
        assert!(screen.feed(b"\x07").is_err());
        assert!(screen.feed(b"\x1b[38;5;1m").is_err());
        assert!(screen.feed(b"\x1b[0A").is_err());
        assert!(screen.feed(b"\x1b[A").is_err());
        assert!(screen.feed(b"\x1b[0m").is_err());
        assert!(screen.feed(b"\x1b[0J").is_err());
        assert!(screen.feed(b"\x1b[01A").is_err());
        for early in [&b"\x1b[;"[..], b"\x1b[?9", b"\x1b[0", b"\x1b[?x"] {
            assert!(screen.feed(early).is_err(), "{early:?}");
        }
        let mut waiting = Screen::new(2, 10);
        for prefix in [&b"\x1b[?2"[..], b"\x1b[3", b"\x1b["] {
            waiting
                .feed(prefix)
                .expect("a prefix that can still be known");
            assert!(waiting.finish().is_err());
            waiting = Screen::new(2, 10);
        }
    }
}
