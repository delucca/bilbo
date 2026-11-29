use std::io::{self, BufRead};

use crate::console::message::sanitize;
use crate::console::outcome::Failure;

#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    End,
    Text(String),
    NotText,
}

pub fn line(input: &mut dyn BufRead) -> Result<Line, Failure> {
    let mut bytes = Vec::new();
    let read = input
        .read_until(b'\n', &mut bytes)
        .map_err(|error: io::Error| {
            Failure::Refused(sanitize(&format!("cannot read the answer: {error}")))
        })?;
    if read == 0 {
        return Ok(Line::End);
    }
    Ok(String::from_utf8(bytes).map_or(Line::NotText, |text| Line::Text(text.trim().to_owned())))
}
