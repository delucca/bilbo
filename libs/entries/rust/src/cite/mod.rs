pub mod draft;
mod fold;
mod text;

use std::collections::HashMap;
use std::rc::Rc;

use bilbo_settings::key::{About as KeyAbout, Default, Key};
use bilbo_store::entries::{Entries, Generation, RecordRange, StoreError};
use bilbo_store::id::Id;

use crate::read::refs::{Locator, Malformed, Ref, Target, last};
use crate::read::{self, Chosen, Error};
use crate::reader::Reader;
use draft::Citation;
use text::Text;

pub const LEAST_WORDS: Key<usize> = Key {
    about: KeyAbout {
        name: "cite.least_words",
        variable: Some("BILBO_CITE_LEAST_WORDS"),
        default: Default::Toml("6"),
        allowed: "a whole number from 1 to 64",
        doc: "The fewest words a quote must have once its entry and its locator are sound: bilbo cite says too short of a shorter one and does not look for it.",
    },
    parse: |value| {
        value
            .integer()
            .and_then(|words| usize::try_from(words).ok())
            .filter(|words| (1..=64).contains(words))
            .ok_or_else(|| value.refuse())
    },
    show: ToString::to_string,
};

pub const HINT_WIDTH: Key<usize> = Key {
    about: KeyAbout {
        name: "cite.hint_width",
        variable: Some("BILBO_CITE_HINT_WIDTH"),
        default: Default::Toml("300"),
        allowed: "a whole number from 20 to 1000",
        doc: "The most characters of the nearest text bilbo cite shows for a quote it did not find, an ellipsis included: a longer one is cut and ends in one.",
    },
    parse: |value| {
        value
            .integer()
            .and_then(|width| usize::try_from(width).ok())
            .filter(|width| (20..=1000).contains(width))
            .ok_or_else(|| value.refuse())
    },
    show: ToString::to_string,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub least_words: usize,
    pub hint_width: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Elsewhere,
    NotFound,
    TooShort,
    NotAnId,
    NoEntry,
    SeveralEntries,
    UnreadKind,
    NotALocator,
    OutsideTheEntry,
}

impl Verdict {
    #[must_use]
    pub fn passes(self) -> bool {
        matches!(self, Self::Ok | Self::Elsewhere)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nearest {
    pub locator: Locator,
    pub words: String,
}

#[derive(Debug, Clone)]
pub enum Reason {
    Anchor(Malformed),
    Entry(Rc<Error>),
}

#[derive(Debug, Clone)]
pub enum Detail {
    Malformed,
    Entry(Rc<Error>),
    Locator {
        reason: Reason,
        place: Option<Locator>,
    },
    Short {
        words: usize,
        least: usize,
    },
    Found(Locator),
    Elsewhere(Locator),
    Nearest(Option<Nearest>),
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub citation: Citation,
    pub detail: Detail,
}

struct Held<'a> {
    reader: &'a dyn Reader,
    generation: Generation,
    current: Generation,
    records: Vec<Vec<u8>>,
}

struct Need<'a> {
    id: Id,
    reader: &'a dyn Reader,
    chosen: Chosen,
}

enum Standing {
    Malformed,
    Entry(Rc<Error>),
    Locator {
        reason: Reason,
        held: usize,
    },
    Sound {
        held: usize,
        records: Option<RecordRange>,
    },
}

struct Check {
    citation: Citation,
    standing: Standing,
}

pub struct Fetched<'a> {
    checks: Vec<Check>,
    held: Vec<Held<'a>>,
}

fn lacks(error: &Error) -> bool {
    matches!(error, Error::NoEntry(_))
}

fn of_error(error: &Error) -> Verdict {
    match error {
        // No outcome carries a store's error: `lifted` ends `fetch` on it.
        Error::NoEntry(_) | Error::Store(_) => Verdict::NoEntry,
        Error::Ambiguous { .. } => Verdict::SeveralEntries,
        Error::UnreadKind { .. } => Verdict::UnreadKind,
        Error::NoGeneration { .. } | Error::OutOfRange { .. } => Verdict::OutsideTheEntry,
    }
}

impl Outcome {
    #[must_use]
    pub fn verdict(&self) -> Verdict {
        match &self.detail {
            Detail::Malformed => Verdict::NotAnId,
            Detail::Entry(error)
            | Detail::Locator {
                reason: Reason::Entry(error),
                ..
            } => of_error(error),
            Detail::Locator {
                reason: Reason::Anchor(_),
                ..
            } => Verdict::NotALocator,
            Detail::Short { .. } => Verdict::TooShort,
            Detail::Found(_) => Verdict::Ok,
            Detail::Elsewhere(_) => Verdict::Elsewhere,
            Detail::Nearest(_) => Verdict::NotFound,
        }
    }

    #[must_use]
    pub fn lacks_an_entry(&self) -> bool {
        matches!(&self.detail, Detail::Entry(error) if lacks(error))
    }
}

impl Fetched<'_> {
    #[must_use]
    pub fn lacks_an_entry(&self) -> bool {
        self.checks
            .iter()
            .any(|check| matches!(&check.standing, Standing::Entry(error) if lacks(error)))
    }
}

type Resolved<'a> = Result<(Id, &'a dyn Reader), Rc<Error>>;
type Newest = Result<(Generation, u64), Rc<Error>>;

struct Gathering<'e, 'a> {
    entries: &'e dyn Entries,
    readers: &'a [Box<dyn Reader>],
    listed: usize,
    resolved: HashMap<String, Resolved<'a>>,
    newest: HashMap<Id, Newest>,
    asked: HashMap<(Id, Generation), Result<Chosen, Rc<Error>>>,
    needs: Vec<Need<'a>>,
    need_at: HashMap<(Id, Generation), usize>,
}

fn lifted<T>(result: Result<T, Error>) -> Result<Result<T, Rc<Error>>, StoreError> {
    match result {
        Ok(found) => Ok(Ok(found)),
        Err(Error::Store(error)) => Err(error),
        Err(error) => Ok(Err(Rc::new(error))),
    }
}

pub fn fetch<'a>(
    citations: &[Citation],
    entries: &dyn Entries,
    readers: &'a [Box<dyn Reader>],
    listed: usize,
) -> Result<Fetched<'a>, StoreError> {
    let mut gathering = Gathering {
        entries,
        readers,
        listed,
        resolved: HashMap::new(),
        newest: HashMap::new(),
        asked: HashMap::new(),
        needs: Vec::new(),
        need_at: HashMap::new(),
    };
    let mut checks = Vec::with_capacity(citations.len());
    for citation in citations {
        let standing = gathering.stand(citation)?;
        checks.push(Check {
            citation: citation.clone(),
            standing,
        });
    }
    let needs = gathering.needs;
    let mut first: HashMap<Id, usize> = HashMap::new();
    for (at, need) in needs.iter().enumerate() {
        first.entry(need.id).or_insert(at);
    }
    let mut order: Vec<usize> = (0..needs.len()).collect();
    order.sort_by_key(|&at| (first[&needs[at].id], at));
    let mut place = vec![0; needs.len()];
    let mut held = Vec::with_capacity(needs.len());
    for (read_at, &at) in order.iter().enumerate() {
        let need = &needs[at];
        held.push(Held {
            reader: need.reader,
            generation: need.chosen.generation,
            current: need.chosen.current,
            records: read::read_whole(need.id, &need.chosen, entries)?,
        });
        place[at] = read_at;
    }
    for check in &mut checks {
        if let Standing::Locator { held, .. } | Standing::Sound { held, .. } = &mut check.standing {
            *held = place[*held];
        }
    }
    Ok(Fetched { checks, held })
}

impl<'a> Gathering<'_, 'a> {
    fn stand(&mut self, citation: &Citation) -> Result<Standing, StoreError> {
        let Ok(Ref {
            target: target @ (Target::Entry(_) | Target::Short(_)),
            ..
        }) = Ref::parse(&citation.entry)
        else {
            return Ok(Standing::Malformed);
        };
        let (id, reader) = match self.entry(&citation.entry, &target)? {
            Ok(found) => found,
            Err(error) => return Ok(Standing::Entry(error)),
        };
        let (current, total) = match self.newest(id)? {
            Ok(found) => found,
            Err(error) => return Ok(Standing::Entry(error)),
        };
        let newest = Chosen {
            generation: current,
            current,
            total,
        };
        let locator = match &citation.anchor {
            None => Locator::default(),
            Some(anchor) => match Ref::parse(&format!("{}#{anchor}", citation.entry)) {
                Ok(parsed) => parsed.locator,
                Err(malformed) => {
                    let held = self.need(id, reader, newest);
                    return Ok(Standing::Locator {
                        reason: Reason::Anchor(malformed),
                        held,
                    });
                }
            },
        };
        let chosen = match locator.generation {
            Some(generation) if generation != current => {
                match self.asked(id, current, generation)? {
                    Ok(chosen) => chosen,
                    Err(error) => {
                        let held = self.need(id, reader, newest);
                        return Ok(Standing::Locator {
                            reason: Reason::Entry(error),
                            held,
                        });
                    }
                }
            }
            _ => newest,
        };
        let held = self.need(id, reader, chosen);
        if let Some(asked) = locator.records
            && last(asked) > chosen.total
        {
            let error = Error::OutOfRange {
                id,
                total: chosen.total,
                asked,
            };
            return Ok(Standing::Locator {
                reason: Reason::Entry(Rc::new(error)),
                held,
            });
        }
        Ok(Standing::Sound {
            held,
            records: locator.records,
        })
    }

    fn entry(&mut self, text: &str, target: &Target) -> Result<Resolved<'a>, StoreError> {
        if let Some(found) = self.resolved.get(text) {
            return Ok(found.clone());
        }
        let found = lifted(
            read::resolve(target, self.listed, self.entries).and_then(|id| {
                let meta = self
                    .entries
                    .meta(id)?
                    .ok_or(Error::NoEntry(Target::Entry(id)))?;
                let readers = self.readers;
                match readers.iter().find(|reader| reader.kind() == meta.kind) {
                    Some(reader) => Ok((id, &**reader)),
                    None => {
                        let kind = meta.kind;
                        Err(Error::UnreadKind { id, kind })
                    }
                }
            }),
        )?;
        self.resolved.insert(text.to_owned(), found.clone());
        Ok(found)
    }

    fn newest(&mut self, id: Id) -> Result<Newest, StoreError> {
        if let Some(found) = self.newest.get(&id) {
            return Ok(found.clone());
        }
        let found = lifted(read::newest(id, self.entries))?;
        self.newest.insert(id, found.clone());
        Ok(found)
    }

    fn asked(
        &mut self,
        id: Id,
        current: Generation,
        generation: Generation,
    ) -> Result<Result<Chosen, Rc<Error>>, StoreError> {
        if let Some(found) = self.asked.get(&(id, generation)) {
            return Ok(found.clone());
        }
        let found = lifted(read::asked_generation(
            id,
            current,
            Some(generation),
            self.entries,
        ))?;
        self.asked.insert((id, generation), found.clone());
        Ok(found)
    }

    fn need(&mut self, id: Id, reader: &'a dyn Reader, chosen: Chosen) -> usize {
        *self
            .need_at
            .entry((id, chosen.generation))
            .or_insert_with(|| {
                self.needs.push(Need { id, reader, chosen });
                self.needs.len() - 1
            })
    }
}

fn made(held: &Held) -> Text {
    let records: Vec<&[u8]> = held.records.iter().map(Vec::as_slice).collect();
    Text::new(&held.reader.passages(&records))
}

fn locate(held: &Held<'_>, records: RecordRange) -> Locator {
    Locator {
        generation: (held.generation != held.current).then_some(held.generation),
        records: Some(records),
    }
}

fn outcome(check: &Check, detail: Detail) -> Option<Outcome> {
    Some(Outcome {
        citation: check.citation.clone(),
        detail,
    })
}

pub fn judge(fetched: &Fetched<'_>, options: &Options) -> Vec<Outcome> {
    let mut outcomes: Vec<Option<Outcome>> = fetched.checks.iter().map(|_| None).collect();
    let mut by_held: Vec<Vec<usize>> = vec![Vec::new(); fetched.held.len()];
    for (at, check) in fetched.checks.iter().enumerate() {
        match &check.standing {
            Standing::Malformed => {
                outcomes[at] = outcome(check, Detail::Malformed);
            }
            Standing::Entry(error) => {
                outcomes[at] = outcome(check, Detail::Entry(Rc::clone(error)));
            }
            Standing::Locator { held, .. } | Standing::Sound { held, .. } => {
                by_held[*held].push(at);
            }
        }
    }
    for (held_at, citations) in by_held.iter().enumerate() {
        let held = &fetched.held[held_at];
        let mut text: Option<Text> = None;
        for &at in citations {
            let check = &fetched.checks[at];
            let quote = check.citation.quote.as_str();
            let detail = match &check.standing {
                Standing::Locator { reason, .. } => {
                    let place = if fold::parts(quote).is_empty() {
                        None
                    } else {
                        text.get_or_insert_with(|| made(held))
                            .find(quote, None)
                            .map(|records| locate(held, records))
                    };
                    Detail::Locator {
                        reason: reason.clone(),
                        place,
                    }
                }
                Standing::Sound { records, .. } => {
                    let words = fold::words(quote).len();
                    if words < options.least_words {
                        Detail::Short {
                            words,
                            least: options.least_words,
                        }
                    } else {
                        let searched = text.get_or_insert_with(|| made(held));
                        if let Some(found) = searched.find(quote, *records) {
                            Detail::Found(locate(held, found))
                        } else if let Some(found) = records.and_then(|_| searched.find(quote, None))
                        {
                            Detail::Elsewhere(locate(held, found))
                        } else {
                            let nearest = searched
                                .nearest(quote, *records, options.hint_width)
                                .map(|run| Nearest {
                                    locator: locate(held, run.records),
                                    words: run.words,
                                });
                            Detail::Nearest(nearest)
                        }
                    }
                }
                Standing::Malformed | Standing::Entry(_) => continue,
            };
            outcomes[at] = outcome(check, detail);
        }
    }
    outcomes.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bilbo_settings::file::File;
    use bilbo_settings::key::{Key, Origin as From, Source};

    use std::rc::Rc;

    use bilbo_store::entries::{Generation, RecordRange};
    use bilbo_store::id::Id;

    use super::draft::Citation;
    use super::{Detail, Error, HINT_WIDTH, LEAST_WORDS, Outcome, Reason, Verdict};
    use crate::read::refs::{Ref, Target};

    const ENTRY: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DG";

    fn verdict_of(detail: Detail) -> Verdict {
        Outcome {
            citation: Citation {
                entry: ENTRY.to_owned(),
                anchor: None,
                quote: "the garden beds were turned".to_owned(),
                line: 1,
            },
            detail,
        }
        .verdict()
    }

    #[test]
    fn a_failed_refs_verdict_goes_by_reads_error_wherever_it_stands() {
        let id = Id::parse(ENTRY).expect("an id");
        let errors = [
            (Error::NoEntry(Target::Entry(id)), Verdict::NoEntry),
            (Error::NoEntry(Target::Short(id.short())), Verdict::NoEntry),
            (
                Error::Ambiguous {
                    given: "2T6W9YB0DE".to_owned(),
                    entries: Vec::new(),
                    listed: 5,
                },
                Verdict::SeveralEntries,
            ),
            (
                Error::UnreadKind {
                    id,
                    kind: "summary".to_owned(),
                },
                Verdict::UnreadKind,
            ),
            (
                Error::NoGeneration {
                    id,
                    generation: Generation(9),
                },
                Verdict::OutsideTheEntry,
            ),
            (
                Error::OutOfRange {
                    id,
                    total: 34,
                    asked: RecordRange {
                        first: 35,
                        count: 6,
                    },
                },
                Verdict::OutsideTheEntry,
            ),
        ];
        for (error, expected) in errors {
            let error = Rc::new(error);
            assert_eq!(verdict_of(Detail::Entry(Rc::clone(&error))), expected);
            let in_a_locator = Detail::Locator {
                reason: Reason::Entry(error),
                place: None,
            };
            assert_eq!(verdict_of(in_a_locator), expected);
        }
        let malformed = Ref::parse(&format!("{ENTRY}#Garden > Watering")).expect_err("no locator");
        let anchor = Detail::Locator {
            reason: Reason::Anchor(malformed),
            place: None,
        };
        assert_eq!(verdict_of(anchor), Verdict::NotALocator);
        assert_eq!(verdict_of(Detail::Malformed), Verdict::NotAnId);
        let passing: Vec<Verdict> = [
            Verdict::Ok,
            Verdict::Elsewhere,
            Verdict::NotFound,
            Verdict::TooShort,
            Verdict::NotAnId,
            Verdict::NoEntry,
            Verdict::SeveralEntries,
            Verdict::UnreadKind,
            Verdict::NotALocator,
            Verdict::OutsideTheEntry,
        ]
        .into_iter()
        .filter(|verdict| verdict.passes())
        .collect();
        assert_eq!(passing, [Verdict::Ok, Verdict::Elsewhere]);
    }

    fn count(
        key: &Key<usize>,
        variable: &str,
        env: Option<&str>,
        file: &str,
    ) -> Result<(usize, From), String> {
        let file = File::parse(Path::new("/c/config.toml"), file.as_bytes()).expect("toml");
        let var = |name: &str| (name == variable).then(|| env.map(Into::into)).flatten();
        key.resolve(&Source {
            var: &var,
            file: &file,
        })
        .map(|resolved| (resolved.value, resolved.origin))
        .map_err(|error| error.to_string())
    }

    fn bounded(key: &Key<usize>, variable: &'static str, default: usize, low: usize, high: usize) {
        let allowed = format!("a whole number from {low} to {high}");
        assert_eq!(count(key, variable, None, ""), Ok((default, From::Default)));
        assert_eq!(
            count(key, variable, Some(&low.to_string()), "").map(|found| found.0),
            Ok(low)
        );
        assert_eq!(
            count(key, variable, Some(&high.to_string()), ""),
            Ok((high, From::Variable(variable)))
        );
        for text in [low - 1, high + 1] {
            let text = text.to_string();
            assert_eq!(
                count(key, variable, Some(&text), ""),
                Err(format!("{variable} must be {allowed}, got \"{text}\""))
            );
        }
        assert_eq!(
            count(key, variable, Some("wide"), ""),
            Err(format!("{variable} must be {allowed}, got \"wide\""))
        );
    }

    #[test]
    fn the_least_words_default_to_6_and_take_1_to_64() {
        bounded(&LEAST_WORDS, "BILBO_CITE_LEAST_WORDS", 6, 1, 64);
        assert_eq!(
            count(&LEAST_WORDS, "BILBO_CITE_LEAST_WORDS", Some("0"), "")
                .expect_err("zero")
                .as_str(),
            "BILBO_CITE_LEAST_WORDS must be a whole number from 1 to 64, got \"0\""
        );
    }

    #[test]
    fn the_hint_width_defaults_to_300_and_takes_20_to_1000() {
        bounded(&HINT_WIDTH, "BILBO_CITE_HINT_WIDTH", 300, 20, 1000);
    }
}
