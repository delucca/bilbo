use std::time::Duration;

use bilbo_llm::model::{Limits, Outcome, Prompt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Writer,
    Tagger,
}

impl Which {
    pub(crate) fn at(self) -> usize {
        match self {
            Which::Writer => 0,
            Which::Tagger => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landed {
    pub ticket: u64,
    pub outcome: Outcome,
    pub millis: u64,
    pub why: Option<String>,
}

pub trait Lanes {
    fn prepare(&mut self, which: Which) -> Result<(), String>;
    fn bound(&self, which: Which) -> Result<(), String>;
    fn id(&self, which: Which) -> &str;
    fn tagger(&self) -> bool;
    fn room(&self) -> usize;
    fn start(&mut self, which: Which, ticket: u64, prompt: Prompt, limits: Limits);
    fn next(&mut self, wait: Option<Duration>) -> Option<Landed>;
}
