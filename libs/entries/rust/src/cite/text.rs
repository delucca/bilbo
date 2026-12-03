use std::collections::{HashMap, VecDeque};

use bilbo_store::entries::RecordRange;

use crate::cite::fold;
use crate::read::outline;
use crate::read::page::units;
use crate::read::refs::last;
use crate::reader::Passage;

pub struct Text {
    raw: String,
    folded: String,
    lines: Vec<Line>,
}

struct Line {
    record: u64,
    raw: usize,
    folded: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub records: RecordRange,
    pub words: String,
}

impl Text {
    pub fn new(passages: &[Passage]) -> Text {
        let everything = RecordRange {
            first: 1,
            count: u64::MAX,
        };
        let mut raw = String::new();
        let mut lines: Vec<Line> = Vec::new();
        let mut open = None;
        for unit in units(passages, everything) {
            if open.is_some_and(|passage| passage != unit.passage) {
                raw.push('\n');
            }
            open = Some(unit.passage);
            lines.push(Line {
                record: unit.record,
                raw: raw.len(),
                folded: 0,
            });
            raw.push_str(unit.text);
        }
        let mut folded = String::with_capacity(raw.len());
        let mut passed = 0;
        for (source, next) in fold::folded(&raw) {
            while passed < lines.len() && lines[passed].raw <= source {
                lines[passed].folded = folded.len();
                passed += 1;
            }
            folded.push(next);
        }
        for line in &mut lines[passed..] {
            line.folded = folded.len();
        }
        Text { raw, folded, lines }
    }

    pub fn find(&self, quote: &str, range: Option<RecordRange>) -> Option<RecordRange> {
        let (from, to) = self.stretch(range, |line| line.folded, self.folded.len());
        let searched = &self.folded[from..to];
        let mut at = 0;
        let mut first = None;
        for part in fold::parts(quote) {
            let place = at + searched[at..].find(part.as_str())?;
            first.get_or_insert(place);
            at = place + part.len();
        }
        let (start, end) = (from + first?, from + at);
        let ending = end - self.folded[..end].chars().next_back()?.len_utf8();
        Some(records(
            self.record_at(start, |line| line.folded),
            self.record_at(ending, |line| line.folded),
        ))
    }

    pub fn nearest(&self, quote: &str, range: Option<RecordRange>, width: usize) -> Option<Run> {
        let wanted = fold::words(quote);
        let length = wanted.len();
        if length == 0 {
            return None;
        }
        let mut index: HashMap<&str, usize> = HashMap::new();
        for word in &wanted {
            let next = index.len();
            index.entry(word.as_str()).or_insert(next);
        }
        let (from, to) = self.stretch(range, |line| line.folded, self.folded.len());
        let mut counts = vec![0usize; index.len()];
        let mut distinct = 0;
        let mut window: VecDeque<(Option<usize>, usize, usize)> = VecDeque::new();
        let mut best = (0, 0, 0);
        let mut full = false;
        let mut at = from;
        for word in self.folded[from..to].split(' ') {
            let start = at;
            at += word.len() + 1;
            if word.is_empty() {
                continue;
            }
            if window.len() == length
                && let Some((Some(gone), ..)) = window.pop_front()
            {
                counts[gone] -= 1;
                distinct -= usize::from(counts[gone] == 0);
            }
            let id = index.get(word).copied();
            if let Some(id) = id {
                counts[id] += 1;
                distinct += usize::from(counts[id] == 1);
            }
            window.push_back((id, start, start + word.len()));
            full = window.len() == length;
            if full && distinct > best.0 {
                best = (distinct, window[0].1, start + word.len());
            }
        }
        if !full && distinct > best.0 {
            best = (distinct, window.front()?.1, window.back()?.2);
        }
        if best.0 == 0 {
            return None;
        }
        let bounds = self.stretch(range, |line| line.raw, self.raw.len());
        let words = self.sources(best.1, best.2);
        let first = self.own(*words.first()?, bounds).0;
        let end = self.own(*words.last()?, bounds).1;
        let ending = end - self.raw[..end].chars().next_back()?.len_utf8();
        let mut shown = String::new();
        let mut room = width.saturating_add(1);
        for (at, &word) in words.iter().enumerate() {
            if room == 0 {
                break;
            }
            if at > 0 {
                shown.push(' ');
                room -= 1;
            }
            let (start, end) = self.own(word, bounds);
            for next in self.raw[start..end].chars().take(room) {
                shown.push(next);
                room -= 1;
            }
        }
        Some(Run {
            records: records(
                self.record_at(first, |line| line.raw),
                self.record_at(ending, |line| line.raw),
            ),
            words: outline::shown(&shown, width),
        })
    }

    fn stretch(
        &self,
        range: Option<RecordRange>,
        place: fn(&Line) -> usize,
        whole: usize,
    ) -> (usize, usize) {
        let (low, high) = self.among(range);
        let at = |index: usize| self.lines.get(index).map_or(whole, place);
        (at(low), at(high))
    }

    fn among(&self, range: Option<RecordRange>) -> (usize, usize) {
        match range {
            None => (0, self.lines.len()),
            Some(range) if range.count == 0 => (0, 0),
            Some(range) => (
                self.lines.partition_point(|line| line.record < range.first),
                self.lines
                    .partition_point(|line| line.record <= last(range)),
            ),
        }
    }

    fn record_at(&self, at: usize, place: fn(&Line) -> usize) -> u64 {
        self.lines[self.lines.partition_point(|line| place(line) <= at) - 1].record
    }

    fn sources(&self, first: usize, end: usize) -> Vec<(usize, usize)> {
        let mut words = Vec::new();
        let mut open: Option<(usize, usize)> = None;
        let mut at = 0;
        let mut folded = fold::folded(&self.raw);
        while at < end {
            let Some((source, next)) = folded.next() else {
                break;
            };
            if at >= first {
                if next == ' ' {
                    words.extend(open.take());
                } else {
                    open = Some((open.map_or(source, |word| word.0), source));
                }
            }
            at += next.len_utf8();
        }
        words.extend(open);
        words
    }

    fn own(&self, (first, last_source): (usize, usize), bounds: (usize, usize)) -> (usize, usize) {
        let after = last_source
            + self.raw[last_source..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        let from = self.raw[bounds.0..first]
            .char_indices()
            .rev()
            .find(|(_, next)| next.is_whitespace())
            .map_or(bounds.0, |(at, next)| bounds.0 + at + next.len_utf8());
        let to = self.raw[after..bounds.1]
            .find(char::is_whitespace)
            .map_or(bounds.1, |at| after + at);
        (from, to)
    }
}

fn records(first: u64, last_record: u64) -> RecordRange {
    RecordRange {
        first,
        count: last_record - first + 1,
    }
}

#[cfg(test)]
mod tests {
    use bilbo_store::entries::RecordRange;

    use super::{Run, Text};
    use crate::fake::{section, single};

    fn at(first: u64, count: u64) -> RecordRange {
        RecordRange { first, count }
    }

    fn characters(text: &Text) -> Vec<(char, u64)> {
        text.folded
            .char_indices()
            .map(|(at, next)| (next, text.record_at(at, |line| line.folded)))
            .collect()
    }

    fn written(letters: &str, records: &[u64]) -> Vec<(char, u64)> {
        letters.chars().zip(records.iter().copied()).collect()
    }

    #[test]
    fn a_generations_text_is_its_records_texts_in_order() {
        let text = Text::new(&[
            single(1, "one"),
            section(2, &["two ", "three"]),
            single(5, "four"),
        ]);
        assert_eq!(text.raw, "one\ntwo three\nfour");
        let last = Text::new(&[single(u64::MAX, "only")]);
        assert_eq!(last.raw, "only");
    }

    #[test]
    fn the_locator_of_nearest_covers_every_record_it_shows() {
        let text = Text::new(&[section(1, &["**", "north bed", "**"])]);
        let run = text.nearest("north south", None, 300).expect("a run");
        assert_eq!(run.words, "**north bed**");
        assert_eq!(run.records, at(1, 3));
        let cited = text.nearest("north south", Some(at(2, 1)), 300);
        let cited = cited.expect("a run");
        assert_eq!(cited.words, "north bed");
        assert_eq!(cited.records, at(2, 1));
        assert_eq!(text.find("north bed", None), Some(at(2, 1)));
    }

    #[test]
    fn each_character_keeps_its_record_through_the_fold() {
        let text = Text::new(&[section(1, &["one two three four five gar", "den six"])]);
        assert_eq!(
            text.find("four five garden", Some(at(1, 2))),
            Some(at(1, 2))
        );
        assert_eq!(text.find("four five garden", Some(at(1, 1))), None);
        assert_eq!(text.find("den six", Some(at(2, 1))), Some(at(2, 1)));
        let marked = Text::new(&[section(1, &["gar**", "**den six"])]);
        assert_eq!(marked.find("garden", Some(at(1, 2))), Some(at(1, 2)));
        assert_eq!(marked.find("garden", Some(at(1, 1))), None);
        assert_eq!(marked.find("den", Some(at(2, 1))), Some(at(2, 1)));
        assert_eq!(marked.find("gar", Some(at(1, 1))), Some(at(1, 1)));
    }

    #[test]
    fn a_part_is_found_inside_words() {
        let text = Text::new(&[single(1, "the value is None, which")]);
        assert_eq!(text.find("lue is No", None), Some(at(1, 1)));
    }

    #[test]
    fn a_match_gives_the_records_it_begins_and_ends_in() {
        let lines = Text::new(&[section(1, &["alpha beta\n", "gamma delta\n", "eps\n"])]);
        assert_eq!(lines.find("beta gamma", None), Some(at(1, 2)));
        let passages = Text::new(&[single(4, "alpha beta"), single(5, "gamma delta")]);
        assert_eq!(passages.find("beta gamma", None), Some(at(4, 2)));
        assert_eq!(passages.find("delta", None), Some(at(5, 1)));
    }

    #[test]
    fn an_elided_quotes_parts_stand_in_order() {
        let text = Text::new(&[section(1, &["red ", "x ", "red ", "y blue"])]);
        assert_eq!(text.find("x ... blue", None), Some(at(2, 3)));
        assert_eq!(text.find("blue ... x", None), None);
        assert_eq!(text.find("red … blue", None), Some(at(1, 4)));
        assert_eq!(text.find("red ... y ... red", None), None);
    }

    #[test]
    fn a_match_lies_whole_inside_the_cited_records() {
        let text = Text::new(&[section(1, &["one two three ", "four five six"])]);
        assert_eq!(text.find("three four", Some(at(1, 1))), None);
        assert_eq!(text.find("three four", Some(at(2, 1))), None);
        assert_eq!(text.find("three four", Some(at(1, 2))), Some(at(1, 2)));
        assert_eq!(text.find("three four", None), Some(at(1, 2)));
    }

    #[test]
    fn the_first_match_is_the_one_given() {
        let text = Text::new(&[section(1, &["same words here ", "same words here"])]);
        assert_eq!(text.find("same words here", None), Some(at(1, 1)));
    }

    #[test]
    fn nearest_is_the_first_of_the_best() {
        let text = Text::new(&[section(1, &["gamma x ", "q q ", "gamma y"])]);
        let run = text.nearest("gamma beta", None, 300).expect("a run");
        assert_eq!(run.records, at(1, 1));
        assert_eq!(run.words, "gamma x");
        let later = Text::new(&[section(1, &["gamma x ", "q q ", "gamma beta"])]);
        let run = later.nearest("gamma beta", None, 300).expect("a run");
        assert_eq!(run.words, "gamma beta");
        assert_eq!(run.records, at(3, 1));
        let short = Text::new(&[single(1, "two three")]);
        let run = short
            .nearest("one two three four", None, 300)
            .expect("a run");
        assert_eq!(run.words, "two three");
    }

    #[test]
    fn nearest_shows_the_texts_own_words_with_their_records() {
        let text = Text::new(&[section(1, &["the **fast**\t\n", "SQLITE_BUSY path"])]);
        let run = text.nearest("fast SQLITE_BUSY", None, 300);
        assert_eq!(
            run,
            Some(Run {
                records: at(1, 2),
                words: "**fast** SQLITE_BUSY".to_owned(),
            })
        );
        let ranged = text.nearest("fast", Some(at(1, 1)), 300).expect("a run");
        assert_eq!(ranged.words, "**fast**");
        let inside = Text::new(&[section(1, &["gar", "den bed"])]);
        let run = inside.nearest("den", Some(at(2, 1)), 300).expect("a run");
        assert_eq!(run.words, "den");
    }

    #[test]
    fn nearest_is_cut_at_the_width_with_an_ellipsis() {
        let words = "a long run of words that is surely beyond twenty characters";
        let text = Text::new(&[single(1, words)]);
        let run = text.nearest(words, None, 20).expect("a run");
        assert_eq!(run.words.chars().count(), 20);
        assert_eq!(
            run.words,
            format!("{}…", words.chars().take(19).collect::<String>())
        );
    }

    #[test]
    fn no_shared_word_or_no_text_gives_no_run() {
        let text = Text::new(&[single(1, "north bed")]);
        assert_eq!(text.nearest("south west", None, 300), None);
        assert_eq!(text.nearest("...", None, 300), None);
        assert_eq!(text.nearest("bed", Some(at(2, 1)), 300), None);
        assert_eq!(Text::new(&[]).nearest("bed", None, 300), None);
        assert_eq!(
            Text::new(&[single(1, "  **  ")]).nearest("bed", None, 300),
            None
        );
    }

    #[test]
    fn the_one_fold_of_a_generation_keeps_each_characters_record() {
        let silent = Text::new(&[section(1, &["a ", "", "b"])]);
        assert_eq!(characters(&silent), written("a b", &[1, 1, 3]));
        assert!(characters(&silent).iter().all(|&(_, record)| record != 2));

        let blank = Text::new(&[section(1, &["north ", "\tbed"])]);
        assert_eq!(
            characters(&blank),
            written("north bed", &[1, 1, 1, 1, 1, 1, 2, 2, 2])
        );

        let tildes = Text::new(&[section(1, &["a~", "~b"])]);
        assert_eq!(characters(&tildes), written("ab", &[1, 2]));

        let passages = Text::new(&[section(1, &["one", "two"]), single(3, "three")]);
        assert_eq!(
            characters(&passages),
            written("onetwo three", &[1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 3])
        );
    }

    #[test]
    fn the_words_of_a_run_are_found_again_through_the_whole_fold() {
        let tilde = Text::new(&[section(1, &["x~", "~y b c"])]);
        let run = tilde.nearest("b c", None, 300).expect("a run");
        assert_eq!((run.words.as_str(), run.records), ("b c", at(2, 1)));
        let blank = Text::new(&[section(1, &["x", " b c d"])]);
        let run = blank.nearest("c d", None, 300).expect("a run");
        assert_eq!((run.words.as_str(), run.records), ("c d", at(2, 1)));
        let wide = Text::new(&[single(1, "“ééé” a b c")]);
        let run = wide.nearest("b c", None, 300).expect("a run");
        assert_eq!((run.words.as_str(), run.records), ("b c", at(1, 1)));
    }

    #[test]
    fn nearest_takes_the_shorter_length_and_counts_a_word_once() {
        let short = Text::new(&[single(1, "north bed")]);
        let run = short
            .nearest("south east west bed in out", None, 300)
            .expect("a run");
        assert_eq!(run.words, "north bed");

        let text = Text::new(&[section(
            1,
            &["bed a b c d e ", "f g h i j k ", "l bed bed bed m n"],
        )]);
        let run = text
            .nearest("bed foo bar baz qux quux", None, 300)
            .expect("a run");
        assert_eq!(run.records, at(1, 1));

        let spread = Text::new(&[section(1, &["alpha beta ", "gamma delta ", "epsilon zeta"])]);
        let words = "alpha beta gamma delta epsilon zeta";
        let run = spread.nearest(words, None, 20).expect("a run");
        assert_eq!(run.records, at(1, 3));
        assert_eq!(run.words.chars().count(), 20);
    }
}
