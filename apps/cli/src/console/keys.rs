use std::fmt;

use crate::console::theme::ESC;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Backspace,
    Tab,
    Esc,
    CtrlC,
    CtrlD,
    Char(char),
    Other,
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Key::Up => f.write_str("Up"),
            Key::Down => f.write_str("Down"),
            Key::Left => f.write_str("Left"),
            Key::Right => f.write_str("Right"),
            Key::Enter => f.write_str("Enter"),
            Key::Backspace => f.write_str("Backspace"),
            Key::Tab => f.write_str("Tab"),
            Key::Esc => f.write_str("Esc"),
            Key::CtrlC => f.write_str("CtrlC"),
            Key::CtrlD => f.write_str("CtrlD"),
            Key::Char(_) => f.write_str("Char(..)"),
            Key::Other => f.write_str("Other"),
        }
    }
}

#[derive(Default)]
pub struct Decoder {
    held: Vec<u8>,
}

impl fmt::Debug for Decoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decoder")
            .field("held", &self.held.len())
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    Nothing,
    Esc,
    Bytes,
}

enum Taken {
    Keys(usize, Key),
    Bad(usize),
    More,
}

impl Decoder {
    pub fn wait(&self) -> Wait {
        match self.held.as_slice() {
            [] => Wait::Nothing,
            [byte] if *byte == ESC => Wait::Esc,
            _ => Wait::Bytes,
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Key> {
        self.held.extend_from_slice(bytes);
        let mut keys = Vec::new();
        let mut at = 0;
        while at < self.held.len() {
            match take(&self.held[at..]) {
                Taken::Keys(used, key) => {
                    keys.push(key);
                    at += used;
                }
                Taken::Bad(used) => {
                    keys.extend(std::iter::repeat_n(Key::Other, used));
                    at += used;
                }
                Taken::More => break,
            }
        }
        self.held.drain(..at);
        keys
    }

    pub fn flush(&mut self) -> Vec<Key> {
        let held = std::mem::take(&mut self.held);
        match held.first() {
            None => Vec::new(),
            Some(&ESC) if held.len() == 1 => vec![Key::Esc],
            Some(&ESC) => vec![Key::Other],
            Some(_) => vec![Key::Other; held.len()],
        }
    }
}

fn take(bytes: &[u8]) -> Taken {
    let first = bytes[0];
    if first == ESC {
        return escape(bytes);
    }
    if first < 0x80 {
        return Taken::Keys(1, plain(char::from(first)));
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => character(text),
        Err(error) if error.valid_up_to() > 0 => {
            let valid = &bytes[..error.valid_up_to()];
            character(std::str::from_utf8(valid).expect("the valid prefix"))
        }
        Err(error) => match error.error_len() {
            None => Taken::More,
            Some(length) => Taken::Bad(length),
        },
    }
}

fn character(text: &str) -> Taken {
    let found = text.chars().next().expect("a character");
    Taken::Keys(found.len_utf8(), plain(found))
}

fn plain(found: char) -> Key {
    match found {
        '\r' | '\n' => Key::Enter,
        '\u{7f}' | '\u{8}' => Key::Backspace,
        '\t' => Key::Tab,
        '\u{3}' => Key::CtrlC,
        '\u{4}' => Key::CtrlD,
        other if other.is_control() => Key::Other,
        other => Key::Char(other),
    }
}

fn escape(bytes: &[u8]) -> Taken {
    let Some(&second) = bytes.get(1) else {
        return Taken::More;
    };
    if second != b'[' && second != b'O' {
        return Taken::Keys(1, Key::Esc);
    }
    let mut used = 2;
    while let Some(&byte) = bytes.get(used) {
        if byte.is_ascii_digit() || byte == b';' {
            used += 1;
            continue;
        }
        if byte.is_ascii_alphabetic() || byte == b'~' {
            let key = match byte {
                b'A' => Key::Up,
                b'B' => Key::Down,
                b'C' => Key::Right,
                b'D' => Key::Left,
                _ => Key::Other,
            };
            return Taken::Keys(used + 1, key);
        }
        return Taken::Keys(1, Key::Esc);
    }
    Taken::More
}

#[cfg(test)]
mod tests {
    use super::{Decoder, Key, Wait};

    fn keys(bytes: &[u8]) -> Vec<Key> {
        let mut decoder = Decoder::default();
        let mut found = decoder.feed(bytes);
        found.extend(decoder.flush());
        found
    }

    fn one_by_one(bytes: &[u8]) -> Vec<Key> {
        let mut decoder = Decoder::default();
        let mut found = Vec::new();
        for byte in bytes {
            found.extend(decoder.feed(&[*byte]));
        }
        found.extend(decoder.flush());
        found
    }

    #[test]
    fn keys_from_the_terminal() {
        assert_eq!(
            keys(b"\x1b[A\x1b[B\x1b[C\x1b[D"),
            [Key::Up, Key::Down, Key::Right, Key::Left]
        );
        assert_eq!(keys(b"\x1bOA"), [Key::Up]);
        assert_eq!(keys(b"\x1b[1;5C\x1b[3~"), [Key::Right, Key::Other]);
        assert_eq!(keys(b"\x1b"), [Key::Esc]);
        assert_eq!(
            keys(b"a\tb\r\n\x7f\x08\x04\x03"),
            [
                Key::Char('a'),
                Key::Tab,
                Key::Char('b'),
                Key::Enter,
                Key::Enter,
                Key::Backspace,
                Key::Backspace,
                Key::CtrlD,
                Key::CtrlC
            ]
        );
        assert_eq!(keys("é\0".as_bytes()), [Key::Char('é'), Key::Other]);
    }

    #[test]
    fn an_escape_alone_is_esc_only_when_nothing_follows() {
        let mut decoder = Decoder::default();
        assert_eq!(decoder.wait(), Wait::Nothing);
        assert_eq!(decoder.feed(b"\x1b"), []);
        assert_eq!(decoder.wait(), Wait::Esc);
        assert_eq!(decoder.flush(), [Key::Esc]);
        assert_eq!(decoder.wait(), Wait::Nothing);
        assert_eq!(decoder.feed(b"\x1b"), []);
        assert_eq!(decoder.feed(b"[A"), [Key::Up]);
        assert_eq!(decoder.wait(), Wait::Nothing);
        assert_eq!(decoder.feed(b"\x1b["), []);
        assert_eq!(decoder.wait(), Wait::Bytes);
        assert_eq!(decoder.feed(b"1;"), []);
        assert_eq!(decoder.wait(), Wait::Bytes);
        assert_eq!(decoder.feed(b"5D"), [Key::Left]);
        assert_eq!(decoder.feed(b"\x1bx"), [Key::Esc, Key::Char('x')]);
        assert_eq!(decoder.feed(&[0xc3]), []);
        assert_eq!(decoder.wait(), Wait::Bytes);
        assert_eq!(decoder.feed(&[0xa9]), [Key::Char('é')]);
        assert_eq!(decoder.wait(), Wait::Nothing);
    }

    #[test]
    fn a_split_character_is_one_key_and_a_bad_byte_is_none() {
        let bytes = "é".as_bytes();
        let mut decoder = Decoder::default();
        assert_eq!(decoder.feed(&bytes[..1]), []);
        assert_eq!(decoder.wait(), Wait::Bytes);
        assert_eq!(decoder.feed(&bytes[1..]), [Key::Char('é')]);
        let wide = "漢".as_bytes();
        assert_eq!(decoder.feed(&wide[..2]), []);
        assert_eq!(decoder.feed(&wide[2..]), [Key::Char('漢')]);
        assert_eq!(keys(&[0xff, b'a']), [Key::Other, Key::Char('a')]);
        assert_eq!(keys(&[0xc3, b'a']), [Key::Other, Key::Char('a')]);
        assert_eq!(keys("\u{85}x".as_bytes()), [Key::Other, Key::Char('x')]);
        assert_eq!(keys(&[0xc3]), [Key::Other]);
        assert_eq!(keys(b"\x16\x13\x1a"), [Key::Other, Key::Other, Key::Other]);
        for read in [keys, one_by_one] {
            assert_eq!(read(b"\x1b[!"), [Key::Esc, Key::Char('['), Key::Char('!')]);
            assert_eq!(
                read(&[0xe2, 0x82, b'A']),
                [Key::Other, Key::Other, Key::Char('A')]
            );
            assert_eq!(read(&[0xe2, 0x82]), [Key::Other, Key::Other]);
        }
    }

    #[test]
    fn no_debug_form_holds_a_typed_character() {
        let mut decoder = Decoder::default();
        let typed = decoder.feed(b"PLUM");
        let half = "é".as_bytes();
        decoder.feed(&half[..1]);
        assert_eq!(
            format!("{typed:?}"),
            "[Char(..), Char(..), Char(..), Char(..)]"
        );
        assert_eq!(
            format!("{typed:#?}"),
            "[\n    Char(..),\n    Char(..),\n    Char(..),\n    Char(..),\n]"
        );
        assert_eq!(format!("{decoder:?}"), "Decoder { held: 1 }");
        assert_eq!(format!("{decoder:#?}"), "Decoder {\n    held: 1,\n}");
        assert_eq!(format!("{:?}", typed[0]), "Char(..)");
        assert_eq!(format!("{:#?}", typed[0]), "Char(..)");
    }
}
