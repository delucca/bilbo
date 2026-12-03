const ELLIPSIS: char = '…';
const DOTS: usize = 3;

pub fn fold(text: &str) -> String {
    folded(text).map(|(_, next)| next).collect()
}

pub fn folded(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut marked = marked(text);
    let mut started = false;
    let mut held = None;
    std::iter::from_fn(move || {
        if let Some(next) = held.take() {
            return Some(next);
        }
        let mut blank = None;
        loop {
            let (at, next) = marked.next()?;
            if next.is_whitespace() {
                blank.get_or_insert(at);
                continue;
            }
            let first = !std::mem::replace(&mut started, true);
            return match blank {
                Some(space) if !first => {
                    held = Some((at, next));
                    Some((space, ' '))
                }
                _ => Some((at, next)),
            };
        }
    })
}

fn marked(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut chars = text
        .char_indices()
        .map(|(at, next)| (at, straight(next)))
        .peekable();
    std::iter::from_fn(move || {
        loop {
            let (at, next) = chars.next()?;
            match next {
                '*' | '_' | '`' => {}
                '~' if chars.peek().is_some_and(|&(_, after)| after == '~') => {
                    chars.next();
                }
                _ => return Some((at, next)),
            }
        }
    })
}

pub fn parts(quote: &str) -> Vec<String> {
    let folded = fold(quote);
    let mut parts = Vec::new();
    let mut part = String::new();
    let mut dots = 0;
    for next in folded.chars() {
        if next == '.' {
            dots += 1;
            continue;
        }
        if dots >= DOTS {
            parts.push(std::mem::take(&mut part));
        } else {
            part.push_str(&".".repeat(dots));
        }
        dots = 0;
        if next == ELLIPSIS {
            parts.push(std::mem::take(&mut part));
        } else {
            part.push(next);
        }
    }
    if dots >= DOTS {
        parts.push(std::mem::take(&mut part));
    } else {
        part.push_str(&".".repeat(dots));
    }
    parts.push(part);
    parts
        .into_iter()
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

pub fn words(quote: &str) -> Vec<String> {
    parts(quote)
        .iter()
        .flat_map(|part| part.split(' ').map(str::to_owned))
        .collect()
}

fn straight(next: char) -> char {
    match next {
        '‘' | '’' | '‚' | '‛' | '′' => '\'',
        '“' | '”' | '„' | '‟' | '″' => '"',
        _ => next,
    }
}

#[cfg(test)]
mod tests {
    use super::{fold, parts, words};

    #[test]
    fn runs_of_white_space_are_one_space_and_the_ends_go() {
        assert_eq!(fold("  a \t b\r\n\n c\u{a0}\u{a0}d \n"), "a b c d");
        assert_eq!(fold(" \t\n"), "");
    }

    #[test]
    fn the_ten_curly_characters_become_the_straight_ones() {
        for next in ['‘', '’', '‚', '‛', '′'] {
            assert_eq!(fold(&format!("a{next}b")), "a'b", "{next}");
        }
        for next in ['“', '”', '„', '‟', '″'] {
            assert_eq!(fold(&format!("a{next}b")), "a\"b", "{next}");
        }
    }

    #[test]
    fn the_marks_go_in_one_pass_and_a_tilde_alone_stays() {
        let table = [
            ("**a**", "a"),
            ("a_b", "ab"),
            ("`a`", "a"),
            ("~~a~~", "a"),
            ("a ~ b", "a ~ b"),
            ("~~~", "~"),
            ("~_~", "~~"),
        ];
        for (text, expected) in table {
            assert_eq!(fold(text), expected, "{text}");
        }
    }

    #[test]
    fn a_word_of_marks_alone_is_no_word() {
        assert_eq!(fold("a * b"), "a b");
        assert_eq!(fold("***"), "");
    }

    #[test]
    fn nothing_else_is_folded() {
        let table = ["Garden", "&amp;", "a\\b", "[a](b)", "\u{e9}", "e\u{301}"];
        for text in table {
            assert_eq!(fold(text), text);
        }
        assert_ne!(fold("\u{e9}"), fold("e\u{301}"));
    }

    #[test]
    fn three_dots_or_more_or_the_ellipsis_part_a_quote() {
        assert_eq!(parts("a ... b .... c .. d"), ["a", "b", "c .. d"]);
        assert_eq!(parts("a…b"), ["a", "b"]);
        assert_eq!(parts("a … b"), ["a", "b"]);
        assert!(parts("... …").is_empty());
        assert!(parts("   ").is_empty());
    }

    #[test]
    fn a_quotes_words_count_its_parts_together() {
        assert_eq!(words("one two three ... four five six").len(), 6);
        assert_eq!(words("one two three ... ** ... four five six").len(), 6);
        assert_eq!(words("one two ... three"), ["one", "two", "three"]);
    }

    #[test]
    fn the_fold_of_a_text_is_the_fold_of_its_words() {
        let table = [
            "  a  *b*  ~~c~~ ",
            "“x” `y` ~ _ ~",
            "***  a\n\tb",
            "~_~ ~~ ~~~ a~~b",
            "",
        ];
        for text in table {
            let joined = text
                .split_whitespace()
                .map(fold)
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(fold(text), joined, "{text:?}");
        }
    }

    #[test]
    fn the_fold_goes_quotes_then_marks_then_white_space() {
        assert_eq!(fold("one * two"), "one two");
        assert_eq!(fold("“*a*”"), "\"a\"");
        assert_eq!(fold(" * _ \t ` "), "");
    }

    #[test]
    fn a_quote_is_parted_after_it_is_folded() {
        assert_eq!(parts("three ._.. four"), ["three", "four"]);
        assert_eq!(parts(". . ."), [". . ."]);
        assert_eq!(parts("a..b"), ["a..b"]);
    }
}
