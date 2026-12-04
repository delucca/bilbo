use crate::text;

pub fn each(text: &str) -> impl Iterator<Item = &str> {
    let body = text.strip_suffix('\n').unwrap_or(text);
    (!text.is_empty())
        .then(|| body.split('\n'))
        .into_iter()
        .flatten()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
}

pub fn fence_run(line: &str) -> Option<(char, usize, &str)> {
    let stripped = line.trim_start_matches(' ');
    if line.len() - stripped.len() > 3 {
        return None;
    }
    let mark = stripped.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = stripped.chars().take_while(|c| *c == mark).count();
    let rest = &stripped[run..];
    let is_fence = run >= 3 && !(mark == '`' && rest.contains('`'));
    is_fence.then_some((mark, run, rest))
}

pub fn heading(line: &str) -> Option<(usize, String)> {
    let level = line.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let mut text = line[level..].strip_prefix(' ')?.trim_end();
    if text.ends_with('#') {
        let stripped = text.trim_end_matches('#');
        if stripped.is_empty() || stripped.ends_with(char::is_whitespace) {
            text = stripped;
        }
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some((level, text))
}

pub fn title(line: &str) -> Option<String> {
    match heading(line) {
        Some((1, text)) if text::one_line(line) => Some(text),
        _ => None,
    }
}

#[derive(Debug, Default)]
pub struct Fences(Option<(char, usize)>);

impl Fences {
    pub fn outside(&mut self, line: &str) -> bool {
        match (self.0, fence_run(line)) {
            (Some((mark, run)), Some((found, length, rest)))
                if found == mark && length >= run && rest.trim().is_empty() =>
            {
                self.0 = None;
                false
            }
            (Some(_), _) => false,
            (None, Some((mark, run, _))) => {
                self.0 = Some((mark, run));
                false
            }
            (None, None) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Fences, each, fence_run, heading};
    use crate::text::one_line;

    fn lines(text: &str) -> Vec<&str> {
        each(text).collect()
    }

    fn outside(text: &str) -> Vec<usize> {
        let mut fences = Fences::default();
        each(text)
            .enumerate()
            .filter(|(_, line)| fences.outside(line))
            .map(|(index, _)| index)
            .collect()
    }

    #[test]
    fn lines_fences_and_headings_are_read_as_0_20_read_them() {
        assert_eq!(lines("a\r\nb\r\n"), ["a", "b"]);
        assert_eq!(lines("a\n\nb"), ["a", "", "b"]);
        assert_eq!(lines(""), Vec::<&str>::new());
        assert_eq!(lines("\u{feff}a\n"), ["\u{feff}a"]);

        for line in ["#", "# ", "#tag", "####### x", " ## x", "#\tx", "## ##"] {
            assert_eq!(heading(line), None, "{line:?}");
        }
        assert_eq!(heading("## Foo ##"), Some((2, "Foo".into())));
        assert_eq!(heading("## C#"), Some((2, "C#".into())));
        assert_eq!(heading("##   a   b"), Some((2, "a b".into())));
        assert_eq!(heading("## Foo ##   "), Some((2, "Foo".into())));
        assert_eq!(heading("\u{feff}# Beds"), None);
        assert_eq!(heading("# A\tB"), Some((1, "A B".into())));
        assert!(!one_line("# A\tB"));
        assert!(one_line("# A B"));

        assert_eq!(fence_run("```rust"), Some(('`', 3, "rust")));
        assert_eq!(fence_run("   ~~~~"), Some(('~', 4, "")));
        assert_eq!(fence_run("``"), None);
        assert_eq!(fence_run("``` a`b"), None);
        assert_eq!(fence_run("~~~ a`b"), Some(('~', 3, " a`b")));
        assert_eq!(fence_run("    ```"), None);

        assert_eq!(outside("a\n```\n# b\n```\nc\n"), [0, 4]);
        assert_eq!(outside("a\n```\nb\n````\nc\n"), [0, 4]);
        assert_eq!(outside("a\n````\nb\n```\nc\n"), [0]);
        assert_eq!(outside("a\n~~~\nb\n```\nc\n~~~\nd\n"), [0, 6]);
        assert_eq!(outside("a\n```\nb\n``` x\nc\n```\nd\n"), [0, 6]);
        assert_eq!(outside("a\n```\nb\n"), [0]);
        assert_eq!(outside("a\n    ```\nb\n"), [0, 1, 2]);
        assert_eq!(outside("# a\n```\n# b\n```\n"), [0]);
    }
}
