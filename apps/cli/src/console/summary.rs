use crate::console::message::{Detail, Message, Piece};
use crate::console::text::count as count_of;
use crate::console::theme::Mark;

pub struct Summary {
    mark: Mark,
    clause: String,
    details: Vec<String>,
}

impl Summary {
    pub fn new(mark: Mark, clause: impl Into<String>) -> Self {
        Self {
            mark,
            clause: clause.into(),
            details: Vec::new(),
        }
    }

    #[must_use]
    pub fn counts(mut self, counts: &[(u64, &str, &str)]) -> Self {
        let kept: Vec<String> = counts
            .iter()
            .filter(|(count, _, _)| *count > 0)
            .map(|(count, one, many)| count_of(*count, one, many))
            .collect();
        if !kept.is_empty() {
            self.details.push(kept.join(", "));
        }
        self
    }

    #[must_use]
    pub fn measure(mut self, line: impl Into<String>) -> Self {
        self.details.push(line.into());
        self
    }

    pub fn message(self) -> Message {
        let mut message = Message::made_of(self.mark, &[Piece::Words(&self.clause)]);
        message.details = self.details.into_iter().map(Detail::Text).collect();
        message
    }
}

#[cfg(test)]
mod tests {
    use super::Summary;
    use crate::console::theme::Mark;
    use crate::console::view::View;

    #[test]
    fn a_zero_count_is_left_out_and_an_empty_line_with_it() {
        let said = Summary::new(Mark::Done, "remembered 2 entries")
            .counts(&[
                (2, "new", "new"),
                (0, "appended", "appended"),
                (0, "new generation", "new generation"),
            ])
            .counts(&[(0, "unchanged", "unchanged"), (0, "refused", "refused")])
            .message();
        assert_eq!(said.details.len(), 1);
        assert_eq!(
            said.plain_lines(),
            ["bilbo: remembered 2 entries", "bilbo: 2 new"]
        );
    }

    #[test]
    fn a_summary_is_its_mark_its_clause_and_dim_counts() {
        let said = Summary::new(Mark::Done, "remembered 1,412 entries")
            .counts(&[(1_400, "new", "new"), (12, "appended", "appended")])
            .counts(&[(1, "entry", "entries")])
            .counts(&[(1_412, "entry", "entries")])
            .measure("12 records, 4.8 KiB raw")
            .message();
        assert_eq!(
            said.human_lines(&View::HUMAN),
            [
                "\x1b[32m◆\x1b[39m  remembered 1,412 entries",
                "   \x1b[2m1,400 new, 12 appended\x1b[22m",
                "   \x1b[2m1 entry\x1b[22m",
                "   \x1b[2m1,412 entries\x1b[22m",
                "   \x1b[2m12 records, 4.8 KiB raw\x1b[22m"
            ]
        );
    }
}
