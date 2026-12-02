use std::path::PathBuf;

use super::texts;
use crate::console::message::Message;
use crate::console::outcome::Failure;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Keep {
    Kept,
    NotSaved(String),
    Unconfirmed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Save {
    BuildRefused,
    NoLock,
    Changed,
    Refused,
    WriteFailed,
    Written,
}

impl From<Stop> for Save {
    fn from(stop: Stop) -> Save {
        match stop {
            Stop::BuildRefused => Save::BuildRefused,
            Stop::NoLock => Save::NoLock,
            Stop::Changed => Save::Changed,
            Stop::Refused => Save::Refused,
            Stop::WriteFailed => Save::WriteFailed,
        }
    }
}

impl Save {
    pub fn stop(self) -> Option<Stop> {
        match self {
            Save::BuildRefused => Some(Stop::BuildRefused),
            Save::NoLock => Some(Stop::NoLock),
            Save::Changed => Some(Stop::Changed),
            Save::Refused => Some(Stop::Refused),
            Save::WriteFailed => Some(Stop::WriteFailed),
            Save::Written => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    BuildRefused,
    NoLock,
    Changed,
    Refused,
    WriteFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Made {
    Untyped,
    Typed(Keep),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Keyed {
    Untyped,
    Unkept,
    Kept(Keep),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub config: PathBuf,
    pub reason: String,
    pub details: Vec<String>,
    pub toml: Vec<bool>,
}

impl Refusal {
    pub fn message(&self) -> Message {
        texts::refused(&self.config, &self.reason, &self.details, &self.toml)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saved {
    Nothing,
    Written {
        config: PathBuf,
        bytes: Vec<u8>,
        unsynced: Option<String>,
        followed: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    Changed,
    Refused(Refusal),
    Failed(Failure),
}

#[derive(Debug, PartialEq)]
pub enum Landing {
    Stopped { row: Stop, key: Keyed, why: Stopped },
    Written { made: Made, saved: Saved },
}

impl Landing {
    pub fn row(&self) -> Save {
        match self {
            Landing::Stopped { row, .. } => Save::from(*row),
            Landing::Written { .. } => Save::Written,
        }
    }

    pub fn kept(&self) -> Option<Keep> {
        match self {
            Landing::Stopped {
                key: Keyed::Kept(keep),
                ..
            }
            | Landing::Written {
                made: Made::Typed(keep),
                ..
            } => Some(keep.clone()),
            _ => None,
        }
    }

    pub fn result(&self) -> Result<&Saved, &Stopped> {
        match self {
            Landing::Stopped { why, .. } => Err(why),
            Landing::Written { saved, .. } => Ok(saved),
        }
    }
}
