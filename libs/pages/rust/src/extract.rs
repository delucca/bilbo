#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extracted {
    pub output: Vec<u8>,
    pub name: String,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    NotStarted(String),
    System(String),
    OverLimit,
    TimedOut,
    Signal,
    Exited(i32),
}

pub trait Extract {
    fn extract(&self, pdf: &[u8], layout: bool) -> Result<Extracted, Failure>;
}

pub fn name_of(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}
