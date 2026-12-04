use crate::keys::ConvertBounds;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub headings: Vec<Heading>,
    pub content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    pub markdown: String,
    pub page: Page,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverBound {
    Size,
    Depth,
}

pub trait Convert {
    fn convert(&self, html: &str, bounds: &ConvertBounds) -> Result<Converted, OverBound>;
}
