pub const BYTE_ORDER_MARK: &[u8] = &[0xEF, 0xBB, 0xBF];

pub fn utf8(bytes: &[u8]) -> Result<&str, usize> {
    let (dropped, body) = match bytes.strip_prefix(BYTE_ORDER_MARK) {
        Some(rest) => (BYTE_ORDER_MARK.len(), rest),
        None => (0, bytes),
    };
    std::str::from_utf8(body).map_err(|error| dropped + error.valid_up_to())
}

pub fn line_feeds(text: &str) -> String {
    let mut unix = String::with_capacity(text.len() + 1);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            chars.next_if_eq(&'\n');
            unix.push('\n');
        } else {
            unix.push(c);
        }
    }
    if !unix.is_empty() && !unix.ends_with('\n') {
        unix.push('\n');
    }
    unix
}

pub fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

pub fn one_line(text: &str) -> bool {
    !text.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::{is_blank, line_feeds, one_line, utf8};

    #[test]
    fn text_is_utf8_after_one_byte_order_mark_with_line_feeds_and_a_final_one() {
        assert_eq!(utf8(b"\xEF\xBB\xBFabc"), Ok("abc"));
        assert_eq!(utf8(b"abc"), Ok("abc"));
        assert_eq!(
            utf8(b"\xEF\xBB\xBF\xEF\xBB\xBFabc"),
            Ok("\u{feff}abc"),
            "the second mark is the text's first character"
        );
        assert_eq!(utf8(b"ab\xFFc"), Err(2));
        assert_eq!(utf8(b"\xEF\xBB\xBFab\xFFc"), Err(5));
        assert_eq!(line_feeds("a\r\nb\rc\nd"), "a\nb\nc\nd\n");
        assert_eq!(line_feeds("a\n"), "a\n");
        assert_eq!(line_feeds("a\r\n"), "a\n");
        assert_eq!(line_feeds("a\n\r\nb"), "a\n\nb\n");
        assert_eq!(line_feeds(""), "");
        assert_eq!(line_feeds("a\r\r\nb"), "a\n\nb\n");
        assert_eq!(line_feeds("a\r"), "a\n");
        assert_eq!(line_feeds("ab"), "ab\n");
        assert!(is_blank(" \t\r\n\u{a0}"));
        assert!(is_blank(""));
        assert!(!is_blank(" a "));
        assert!(one_line("a b"));
        assert!(!one_line("a\nb"));
        assert!(!one_line("a\tb"));
    }
}
