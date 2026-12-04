use crate::text::BYTE_ORDER_MARK;

const PDF: &[u8] = b"%PDF-";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadAs {
    Html,
    Pdf,
    Text,
}

impl ReadAs {
    pub fn word(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Pdf => "pdf",
            Self::Text => "text",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        [Self::Html, Self::Pdf, Self::Text]
            .into_iter()
            .find(|read_as| read_as.word() == word)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Declared {
    Is(ReadAs),
    Unsaid,
    Refused(String),
}

pub fn declared(content_type: Option<&str>) -> Declared {
    let essence = content_type
        .and_then(|value| value.split(';').next())
        .map(|essence| essence.trim().to_ascii_lowercase())
        .unwrap_or_default();
    match essence.as_str() {
        "" | "application/octet-stream" => Declared::Unsaid,
        "text/html" | "application/xhtml+xml" => Declared::Is(ReadAs::Html),
        "application/pdf" => Declared::Is(ReadAs::Pdf),
        other if other.starts_with("text/") => Declared::Is(ReadAs::Text),
        _ => Declared::Refused(essence),
    }
}

pub fn declared_of(fields: &[Vec<u8>]) -> Result<Declared, Unreadable> {
    let mut found: Option<String> = None;
    for field in fields {
        let before = field.split(|byte| *byte == b';').next().unwrap_or_default();
        let essence = std::str::from_utf8(before)
            .map_err(|_| Unreadable)?
            .trim()
            .to_ascii_lowercase();
        match &found {
            Some(earlier) if *earlier != essence => return Err(Unreadable),
            _ => found = Some(essence),
        }
    }
    Ok(declared(found.as_deref()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreadable;

pub fn sniffed(bytes: &[u8]) -> ReadAs {
    if bytes.starts_with(PDF) {
        ReadAs::Pdf
    } else if opens_html(bytes) {
        ReadAs::Html
    } else {
        ReadAs::Text
    }
}

pub fn of_file(name: &str, bytes: &[u8]) -> ReadAs {
    let name = name.to_ascii_lowercase();
    let named = |endings: &[&str]| endings.iter().any(|ending| name.ends_with(ending));
    if bytes.starts_with(PDF) {
        ReadAs::Pdf
    } else if named(&[".html", ".htm", ".xhtml"]) {
        ReadAs::Html
    } else if named(&[".md", ".markdown", ".txt"]) {
        ReadAs::Text
    } else if opens_html(bytes) {
        ReadAs::Html
    } else {
        ReadAs::Text
    }
}

fn opens_html(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(BYTE_ORDER_MARK).unwrap_or(bytes);
    let start = bytes
        .iter()
        .position(|byte| !matches!(byte, b'\t' | b'\n' | 0x0B | 0x0C | b'\r' | b' '))
        .unwrap_or(bytes.len());
    let bytes = &bytes[start..];
    [&b"<!doctype html"[..], b"<html"].iter().any(|opening| {
        bytes
            .get(..opening.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(opening))
    })
}

#[cfg(test)]
mod tests {
    use super::{Declared, ReadAs, declared, of_file, sniffed};

    fn told(content_type: Option<&str>, bytes: &[u8]) -> Result<ReadAs, String> {
        match declared(content_type) {
            Declared::Is(read_as) => Ok(read_as),
            Declared::Unsaid => Ok(sniffed(bytes)),
            Declared::Refused(essence) => Err(essence),
        }
    }

    #[test]
    fn an_answers_media_type_tells_its_bytes_and_the_first_bytes_only_where_it_says_nothing() {
        for (content_type, read_as) in [
            ("text/html", ReadAs::Html),
            ("application/xhtml+xml", ReadAs::Html),
            ("Text/HTML; charset=utf-8", ReadAs::Html),
            ("application/pdf", ReadAs::Pdf),
            ("text/markdown", ReadAs::Text),
            ("text/plain; charset=utf-8", ReadAs::Text),
        ] {
            assert_eq!(
                told(Some(content_type), b"%PDF-1.7"),
                Ok(read_as),
                "{content_type}"
            );
        }
        for content_type in [None, Some("application/octet-stream"), Some(" ")] {
            assert_eq!(told(content_type, b"%PDF-1.7"), Ok(ReadAs::Pdf));
            assert_eq!(
                told(content_type, b"\xEF\xBB\xBF \r\n\t<!DocType HTML><p>"),
                Ok(ReadAs::Html)
            );
            assert_eq!(told(content_type, b"\n<HTML lang=en>"), Ok(ReadAs::Html));
            assert_eq!(told(content_type, b"\x0B<html>"), Ok(ReadAs::Html));
            assert_eq!(told(content_type, b"# Beds\n"), Ok(ReadAs::Text));
            assert_eq!(told(content_type, b"<p>no root</p>"), Ok(ReadAs::Text));
            assert_eq!(told(content_type, b""), Ok(ReadAs::Text));
        }
        assert_eq!(
            told(Some("application/pdf"), b"just some text"),
            Ok(ReadAs::Pdf)
        );
        assert_eq!(
            told(Some("Image/PNG; x=y"), b"%PDF-"),
            Err("image/png".to_owned())
        );
        assert_eq!(
            told(Some("application/json"), b"{}"),
            Err("application/json".to_owned())
        );
    }

    #[test]
    fn a_saved_files_bytes_are_told_by_the_pdf_mark_then_its_name_then_its_first_bytes() {
        let html = b"<!doctype html><p>";
        for (name, bytes, read_as) in [
            ("x.pdf", &b"%PDF-1.4"[..], ReadAs::Pdf),
            ("x.html", b"%PDF-1.4", ReadAs::Pdf),
            ("x.md", b"%PDF-1.4", ReadAs::Pdf),
            ("x", b"%PDF-1.4", ReadAs::Pdf),
            ("beds.HTML", b"# Beds", ReadAs::Html),
            ("beds.htm", b"", ReadAs::Html),
            ("beds.xhtml", b"x", ReadAs::Html),
            ("x.md", html, ReadAs::Text),
            ("x.MARKDOWN", html, ReadAs::Text),
            ("x.txt", html, ReadAs::Text),
            ("x.TXT", b"x", ReadAs::Text),
            ("beds", html, ReadAs::Html),
            ("beds.page", b" <html>", ReadAs::Html),
            ("beds.page", b"# Beds", ReadAs::Text),
            ("/home/me/saved/beds", b"<p>", ReadAs::Text),
        ] {
            assert_eq!(of_file(name, bytes), read_as, "{name}");
        }
    }
}
