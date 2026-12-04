#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ranges(Vec<(usize, usize)>);

fn number(text: &str) -> Option<usize> {
    let digits = text.as_bytes();
    if !matches!(digits.first(), Some(b'1'..=b'9')) || digits.len() > 9 {
        return None;
    }
    if !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    text.parse().ok()
}

impl Ranges {
    pub fn parse(text: &str) -> Option<Self> {
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        for part in text.split(',') {
            let (from, to) = match part.split_once('-') {
                Some((from, to)) => (number(from)?, number(to)?),
                None => {
                    let line = number(part)?;
                    (line, line)
                }
            };
            if from > to {
                return None;
            }
            match ranges.last_mut() {
                Some(last) if from <= last.1 => return None,
                Some(last) if from == last.1 + 1 => last.1 = to,
                _ => ranges.push((from, to)),
            }
        }
        Some(Self(ranges))
    }

    pub fn all(count: usize) -> Self {
        Self(if count == 0 {
            Vec::new()
        } else {
            vec![(1, count)]
        })
    }

    pub fn last(&self) -> usize {
        self.0.last().map_or(0, |range| range.1)
    }

    pub fn without(&self, line: usize) -> Self {
        let mut kept = Vec::new();
        for &(from, to) in &self.0 {
            if !(from..=to).contains(&line) {
                kept.push((from, to));
                continue;
            }
            if from < line {
                kept.push((from, line - 1));
            }
            if line < to {
                kept.push((line + 1, to));
            }
        }
        Self(kept)
    }

    pub fn is_whole(&self, count: usize) -> bool {
        *self == Self::all(count)
    }

    pub fn pairs(&self) -> &[(usize, usize)] {
        &self.0
    }

    pub fn spelled(&self) -> String {
        self.0
            .iter()
            .map(|(from, to)| format!("{from}-{to}"))
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[cfg(test)]
mod tests {
    use super::Ranges;

    fn spelled(text: &str) -> Option<String> {
        Ranges::parse(text).map(|ranges| ranges.spelled())
    }

    #[test]
    fn ranges_are_digits_from_1_ascending_and_apart() {
        assert_eq!(spelled("2-70,83-87").as_deref(), Some("2-70,83-87"));
        assert_eq!(spelled("5").as_deref(), Some("5-5"));
        assert_eq!(spelled("5-5").as_deref(), Some("5-5"));
        assert_eq!(spelled("2-5,6-9").as_deref(), Some("2-9"));
        assert_eq!(spelled("1,3,5-6").as_deref(), Some("1-1,3-3,5-6"));
        assert_eq!(spelled("999999999").as_deref(), Some("999999999-999999999"));
        for text in [
            "3-2",
            "0-4",
            "2-5,5-9",
            "2-5,3-4",
            "2-",
            "-2",
            " 2-3",
            "2-3 ",
            "+7",
            "07",
            "1-07",
            "1000000000",
            "1-1000000000",
            "",
            ",",
            "2,",
            "2-3-4",
            "a",
        ] {
            assert_eq!(Ranges::parse(text), None, "{text:?}");
        }
        assert_eq!(Ranges::parse("2-70,83-87").expect("ranges").last(), 87);
        assert_eq!(Ranges::all(0).last(), 0);
    }

    #[test]
    fn one_line_taken_out_splits_or_shortens_a_range_and_kept_spells_each_range_whole() {
        let ranges = Ranges::parse("10-20").expect("ranges");
        assert_eq!(ranges.without(14).spelled(), "10-13,15-20");
        assert_eq!(ranges.without(10).spelled(), "11-20");
        assert_eq!(ranges.without(20).spelled(), "10-19");
        assert_eq!(ranges.without(9), ranges);
        assert_eq!(ranges.without(21), ranges);
        let single = Ranges::parse("7").expect("ranges");
        assert_eq!(single.spelled(), "7-7");
        assert_eq!(single.without(7).spelled(), "");
        assert_eq!(single.without(7).last(), 0);

        for (text, whole) in [
            ("1-412", true),
            ("1-200,201-412", true),
            ("1-13,15-412", false),
            ("2-412", false),
            ("1-411", false),
        ] {
            let ranges = Ranges::parse(text).expect("ranges");
            assert_eq!(ranges.is_whole(412), whole, "{text}");
        }
        assert!(Ranges::all(412).is_whole(412));
        assert!(!Ranges::all(412).without(1).is_whole(412));
        assert_eq!(
            Ranges::parse("2-3,5").expect("ranges").pairs(),
            [(2, 3), (5, 5)]
        );
        assert_eq!(
            Ranges::parse("2-3,5,6,9-9").expect("ranges").pairs(),
            [(2, 3), (5, 6), (9, 9)]
        );
        assert_eq!(Ranges::all(412).without(14).spelled(), "1-13,15-412");
    }
}
