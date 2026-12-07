use crate::plan::Due;
use crate::tags;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asks {
    pub windows: usize,
    pub tags: bool,
    pub summary: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Paying {
    pub tries: usize,
    pub summaries: bool,
    pub bound: bool,
}

impl Asks {
    #[must_use]
    pub fn of(due: &Due, paying: &Paying) -> Asks {
        let windows = due.windows.iter().filter(|planned| !planned.pass).count();
        let windowed = windows > 0;
        let tags = due.tags.as_ref().is_some_and(|planned| {
            windowed
                || (planned.state == Some(tags::plan::State::Due)
                    && !planned
                        .asking
                        .is_some_and(|(_, charges)| usize::from(charges) >= paying.tries))
        });
        let summary =
            paying.summaries && paying.bound && due.summary.as_ref().is_some_and(|planned| {
                windowed
                    || matches!(
                        (planned.asking, &planned.made, planned.retire),
                        (Some((_, charges)), Some(_), false) if usize::from(charges) < paying.tries
                    )
            });
        Asks {
            windows,
            tags,
            summary,
        }
    }

    #[must_use]
    pub fn count(&self) -> usize {
        self.windows + usize::from(self.tags) + usize::from(self.summary)
    }
}

#[must_use]
pub fn paid(due: &[Due], calls: usize, paying: &Paying) -> Vec<Asks> {
    let mut left = calls;
    let mut rows = Vec::new();
    for entry in due {
        let asks = Asks::of(entry, paying);
        let mut row = Asks {
            windows: 0,
            tags: false,
            summary: false,
        };
        for _ in 0..asks.windows {
            if left == 0 {
                rows.push(row);
                return rows;
            }
            left -= 1;
            row.windows += 1;
        }
        if asks.tags {
            if left == 0 {
                rows.push(row);
                return rows;
            }
            left -= 1;
            row.tags = true;
        }
        if asks.summary {
            if left == 0 {
                rows.push(row);
                return rows;
            }
            left -= 1;
            row.summary = true;
        }
        rows.push(row);
    }
    rows
}
