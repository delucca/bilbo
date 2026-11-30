use std::fmt;
use std::path::{Path, PathBuf};

use crate::plugin::ended_without_code;
use crate::program::End;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(Vec<u8>);

impl Secret {
    pub fn new(bytes: Vec<u8>) -> Secret {
        Secret(bytes)
    }

    pub fn expose(&self) -> &[u8] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn push_char(&mut self, typed: char) {
        let at = self.0.len();
        self.0.resize(at + typed.len_utf8(), 0);
        typed.encode_utf8(&mut self.0[at..]);
    }

    pub fn pop_char(&mut self) {
        let Ok(text) = std::str::from_utf8(&self.0) else {
            self.0.pop();
            return;
        };
        let keep = text.char_indices().next_back().map_or(0, |(at, _)| at);
        self.0.truncate(keep);
    }

    pub fn char_count(&self) -> usize {
        std::str::from_utf8(&self.0).map_or(self.0.len(), |text| text.chars().count())
    }

    pub fn has_white(&self) -> bool {
        std::str::from_utf8(&self.0).is_ok_and(|text| text.chars().any(char::is_whitespace))
    }

    pub fn read_line_from(&mut self, mut stream: impl std::io::Read) -> std::io::Result<bool> {
        loop {
            self.0.push(0);
            let at = self.0.len() - 1;
            let count = match stream.read(&mut self.0[at..]) {
                Ok(count) => count,
                Err(error) => {
                    self.0.pop();
                    return Err(error);
                }
            };
            if count == 0 {
                self.0.pop();
                return Ok(false);
            }
            if self.0[at] == b'\n' {
                self.0.pop();
                return Ok(true);
            }
        }
    }

    pub fn read_from(&mut self, mut stream: impl std::io::Read) -> std::io::Result<()> {
        stream.read_to_end(&mut self.0).map(drop)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub service: String,
    pub account: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    NotUtf8(PathBuf),
    Config(PathBuf),
    NoKey(PathBuf),
    Words(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Held {
    Key(Secret),
    Nothing,
    Unasked(Trouble),
}

pub trait Holder {
    fn give_back(&self, slot: &Slot) -> Held;
    fn keep(&self, slot: &Slot, key: &Secret) -> Result<(), Trouble>;
    fn take_out(&self, slot: &Slot) -> Result<(), Trouble>;
    fn leftovers(&self, _slot: &Slot) -> Result<bool, Trouble> {
        Ok(false)
    }
    fn command(&self, slot: &Slot) -> Option<Vec<String>>;
    fn take_words(&self) -> &'static str;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Unconfirmed {
    Read(Trouble),
    Another,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Saved {
    Kept,
    Failed(Trouble),
    Unconfirmed(Unconfirmed),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Removal {
    Absent,
    Removed,
    Failed(Trouble),
}

pub fn save(holder: &dyn Holder, slot: &Slot, key: &Secret) -> Saved {
    if let Err(trouble) = holder.keep(slot, key) {
        return Saved::Failed(trouble);
    }
    match holder.give_back(slot) {
        Held::Key(back) if back == *key => Saved::Kept,
        Held::Unasked(trouble) => Saved::Unconfirmed(Unconfirmed::Read(trouble)),
        Held::Key(_) | Held::Nothing => Saved::Unconfirmed(Unconfirmed::Another),
    }
}

pub fn removal(holder: &dyn Holder, slot: &Slot) -> Removal {
    match holder.give_back(slot) {
        Held::Nothing => {
            return match holder.leftovers(slot) {
                Ok(true) => Removal::Removed,
                Ok(false) => Removal::Absent,
                Err(trouble) => Removal::Failed(trouble),
            };
        }
        Held::Unasked(trouble) => return Removal::Failed(trouble),
        Held::Key(_) => {}
    }
    if let Err(trouble) = holder.take_out(slot) {
        return Removal::Failed(trouble);
    }
    match holder.give_back(slot) {
        Held::Nothing => Removal::Removed,
        Held::Key(_) => Removal::Failed(Trouble::Words(format!(
            "{}'s key is still there after {}",
            slot.account,
            holder.take_words()
        ))),
        Held::Unasked(trouble) => Removal::Failed(trouble),
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Trouble::NotUtf8(path) => write!(
                f,
                "{} is not UTF-8, so the config can't name it: bilbo keeps no key there",
                safe(&path.to_string_lossy())
            ),
            Trouble::Config(file) => write!(
                f,
                "{} is the config file: bilbo keeps no key there",
                file.display()
            ),
            Trouble::NoKey(file) => write!(
                f,
                "{} holds no key bilbo can read: its first line is empty or has no line end",
                file.display()
            ),
            Trouble::Words(words) => f.write_str(words),
        }
    }
}

fn safe(text: &str) -> String {
    text.chars()
        .flat_map(|found| {
            let reorders = matches!(
                found,
                '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
            );
            if found.is_control() || reorders {
                found.escape_default().collect::<Vec<_>>()
            } else {
                vec![found]
            }
        })
        .collect()
}

pub fn reading(printed: &Secret) -> Option<Secret> {
    let text = String::from_utf8_lossy(printed.expose());
    let key = text.lines().next()?.trim_ascii();
    (!key.is_empty() && !key.chars().any(char::is_control))
        .then(|| Secret::new(key.as_bytes().to_vec()))
}

pub fn utf8(path: &Path) -> Result<&str, Trouble> {
    path.to_str()
        .ok_or_else(|| Trouble::NotUtf8(path.to_path_buf()))
}

pub fn failed(words: &str, end: &End, program: &Path, waited: &str) -> Trouble {
    let why = match end {
        End::Exited(code) => format!("it exited with {code}"),
        other => ended_without_code(other, program, waited).unwrap_or_default(),
    };
    Trouble::Words(format!("{words} failed: {why}"))
}

#[cfg(test)]
mod tests {
    use super::Secret;

    #[test]
    fn a_secret_prints_as_stars_in_every_form() {
        let key = Secret::new(b"PLUM".to_vec());
        assert_eq!(format!("{key:?}"), "***");
        assert_eq!(format!("{key}"), "***");
        assert_eq!(format!("{key:#?}"), "***");
        assert_eq!(format!("{:?}", Some(&key)), "Some(***)");
        assert_eq!(key, Secret::new(b"PLUM".to_vec()));
        assert_ne!(key, Secret::new(b"PEAR".to_vec()));
    }
}
