use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::hash;
use crate::lines::{self, Fences};
use crate::media::ReadAs;
use crate::origin::Origin;
use crate::text;

const DIGITS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stem {
    origin: String,
    text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    Capture,
    Record,
}

impl Stem {
    pub fn of(origin: &Origin, capture: &[u8]) -> Self {
        Self {
            origin: hash::sha256(origin.label().as_bytes())[..DIGITS].to_owned(),
            text: hash::sha256(capture)[..DIGITS].to_owned(),
        }
    }

    pub fn capture_name(&self) -> String {
        format!("{}-{}.capture", self.origin, self.text)
    }

    pub fn record_name(&self) -> String {
        format!("{}-{}.look", self.origin, self.text)
    }

    pub fn of_path(path: &Path) -> Option<(Self, Held)> {
        let name = path.file_name()?.to_str()?;
        let (stem, held) = if let Some(stem) = name.strip_suffix(".capture") {
            (stem, Held::Capture)
        } else {
            (name.strip_suffix(".look")?, Held::Record)
        };
        let (origin, text) = stem.split_once('-')?;
        let digits = |part: &str| {
            part.len() == DIGITS && part.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        };
        (digits(origin) && digits(text)).then(|| {
            (
                Self {
                    origin: origin.to_owned(),
                    text: text.to_owned(),
                },
                held,
            )
        })
    }
}

pub fn old(dated: SystemTime, now: SystemTime, old_after: Duration) -> bool {
    match now.duration_since(dated) {
        Err(_) => true,
        Ok(span) => Duration::from_secs(span.as_secs()) >= old_after,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub label: String,
    pub digest: String,
    pub looked: u64,
    pub external: bool,
    pub file: String,
    pub read_as: ReadAs,
    pub extractor: String,
    pub title: Option<usize>,
}

const KEYS: [&str; 9] = [
    "look",
    "label",
    "digest",
    "looked",
    "external",
    "file",
    "read",
    "extractor",
    "title",
];

fn number(text: &str) -> Option<u64> {
    let canonical = !text.is_empty()
        && text.bytes().all(|b| b.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'));
    canonical.then(|| text.parse().ok())?
}

pub struct Seen {
    pub external: bool,
    pub file: String,
    pub read_as: ReadAs,
    pub extractor: Option<String>,
    pub title: Option<usize>,
}

impl Record {
    pub fn made(origin: &Origin, bytes: &[u8], at: SystemTime, seen: Seen) -> Self {
        Self {
            label: origin.label(),
            digest: format!("sha256:{}", hash::sha256(bytes)),
            looked: at
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs()),
            external: seen.external,
            file: seen.file,
            read_as: seen.read_as,
            extractor: seen.extractor.unwrap_or_default(),
            title: seen.title,
        }
    }

    pub fn looked_at(&self) -> SystemTime {
        UNIX_EPOCH
            .checked_add(Duration::from_secs(self.looked))
            .unwrap_or(UNIX_EPOCH)
    }

    fn is_whole(&self) -> bool {
        let one_line = [&self.label, &self.digest, &self.file, &self.extractor]
            .iter()
            .all(|value| text::one_line(value));
        let hex = self.digest.strip_prefix("sha256:").is_some_and(|hex| {
            hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        });
        let program = self.extractor.split(' ').next().unwrap_or_default();
        let begins_with_a_word = !self.extractor.starts_with(char::is_whitespace);
        one_line
            && hex
            && self.title != Some(0)
            && (self.file.is_empty() || self.file.starts_with('/'))
            && begins_with_a_word
            && !program.contains('/')
            && Origin::from_label(&self.label).is_some()
            && self.extractor.is_empty() != (self.read_as == ReadAs::Pdf)
            && (self.external || self.file.is_empty())
            && (self.external || self.label.starts_with("url:"))
    }

    pub fn text(&self) -> Option<String> {
        if !self.is_whole() {
            return None;
        }
        let value = |key: &str, value: &str| {
            if value.is_empty() {
                format!("{key}:\n")
            } else {
                format!("{key}: {value}\n")
            }
        };
        let lines = [
            value("look", "1"),
            value("label", &self.label),
            value("digest", &self.digest),
            value("looked", &self.looked.to_string()),
            value("external", if self.external { "yes" } else { "no" }),
            value("file", &self.file),
            value("read", self.read_as.word()),
            value("extractor", &self.extractor),
            value(
                "title",
                &self.title.map(|line| line.to_string()).unwrap_or_default(),
            ),
        ];
        Some(lines.concat())
    }

    pub fn read(text: &str, stem: &Stem) -> Option<Self> {
        let body = text.strip_suffix('\n')?;
        let mut values = Vec::with_capacity(KEYS.len());
        let mut lines = body.split('\n');
        for key in KEYS {
            let line = lines.next()?;
            let value = if line.strip_prefix(key)? == ":" {
                ""
            } else {
                let value = line.strip_prefix(key)?.strip_prefix(": ")?;
                if value.is_empty() {
                    return None;
                }
                value
            };
            values.push(value);
        }
        if lines.next().is_some() || values[0] != "1" {
            return None;
        }
        let hex = values[2].strip_prefix("sha256:")?;
        if !hex.starts_with(&stem.text)
            || hash::sha256(values[1].as_bytes())[..DIGITS] != stem.origin
        {
            return None;
        }
        let record = Self {
            label: values[1].to_owned(),
            digest: values[2].to_owned(),
            looked: number(values[3])?,
            external: match values[4] {
                "yes" => true,
                "no" => false,
                _ => return None,
            },
            file: values[5].to_owned(),
            read_as: ReadAs::from_word(values[6])?,
            extractor: values[7].to_owned(),
            title: match values[8] {
                "" => None,
                line => Some(usize::try_from(number(line).filter(|n| *n > 0)?).ok()?),
            },
        };
        record.is_whole().then_some(record)
    }

    pub fn title_is_a_heading(&self, capture: &str) -> bool {
        let Some(number) = self.title else {
            return true;
        };
        let mut fences = Fences::default();
        for (index, line) in lines::each(capture).enumerate().take(number) {
            let outside = fences.outside(line);
            if index + 1 == number {
                return outside && lines::title(line).is_some();
            }
        }
        false
    }

    pub fn is_capture(&self, bytes: &[u8]) -> bool {
        self.digest == format!("sha256:{}", hash::sha256(bytes))
    }

    pub fn is_old(&self, now: SystemTime, old_after: Duration) -> bool {
        UNIX_EPOCH
            .checked_add(Duration::from_secs(self.looked))
            .is_none_or(|dated| old(dated, now, old_after))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, UNIX_EPOCH};

    use super::{Held, Record, Seen, Stem, old};
    use crate::hash::sha256;
    use crate::media::ReadAs;
    use crate::origin::Origin;

    const LABEL: &str = "url:https://example.org/garden/beds";

    fn capture() -> &'static [u8] {
        b"# Raised beds\nsoil\n"
    }

    fn stem() -> Stem {
        Stem::of(
            &Origin::parse("https://example.org/garden/beds").expect("a URL"),
            capture(),
        )
    }

    fn record() -> Record {
        Record {
            label: LABEL.to_owned(),
            digest: format!("sha256:{}", sha256(capture())),
            looked: 1_796_342_400,
            external: false,
            file: String::new(),
            read_as: ReadAs::Html,
            extractor: String::new(),
            title: Some(14),
        }
    }

    #[test]
    fn a_record_is_its_nine_lines_and_reads_back() {
        judged_whole();
        let digest = sha256(capture());
        let written = format!(
            "look: 1\nlabel: {LABEL}\ndigest: sha256:{digest}\nlooked: 1796342400\nexternal: no\nfile:\nread: html\nextractor:\ntitle: 14\n"
        );
        assert_eq!(record().text(), Some(written.clone()));
        assert_eq!(Record::read(&written, &stem()), Some(record()));
        let at = UNIX_EPOCH + Duration::from_millis(1_796_342_400_900);
        let origin = Origin::parse(LABEL.trim_start_matches("url:")).expect("a URL");
        let made = Record::made(
            &origin,
            capture(),
            at,
            Seen {
                external: false,
                file: String::new(),
                read_as: ReadAs::Html,
                extractor: None,
                title: Some(14),
            },
        );
        assert_eq!(made, record());
        assert_eq!(
            made.looked_at(),
            UNIX_EPOCH + Duration::from_secs(1_796_342_400)
        );

        let full = Record {
            external: true,
            file: "/home/me/saved/soil.pdf".to_owned(),
            read_as: ReadAs::Pdf,
            extractor: "pdftotext 26.11.0 -layout".to_owned(),
            title: None,
            ..record()
        };
        assert_eq!(
            Record::read(&full.text().expect("a whole record"), &stem()),
            Some(full)
        );

        let lines: Vec<&str> = written.lines().collect();
        let join = |lines: &[String]| lines.join("\n") + "\n";
        let with = |at: usize, line: &str| {
            let mut changed: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
            changed[at] = line.to_owned();
            join(&changed)
        };
        let swapped = {
            let mut changed: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
            changed.swap(3, 4);
            join(&changed)
        };
        let missing = join(
            &lines[..8]
                .iter()
                .map(|l| (*l).to_owned())
                .collect::<Vec<_>>(),
        );
        let repeated = {
            let mut changed: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
            changed[8] = changed[7].clone();
            join(&changed)
        };
        let other_origin = with(1, "label: url:https://example.org/other");
        let other_digest = with(2, &format!("digest: sha256:{}", sha256(b"other")));
        let short_digest = with(2, &format!("digest: sha256:{}", &digest[..63]));
        let upper_digest = with(2, &format!("digest: sha256:{}", digest.to_uppercase()));
        let extra = format!("{written}extra:\n");
        for (what, text) in [
            ("first line", with(0, "look: 2")),
            ("swapped", swapped),
            ("missing", missing),
            ("repeated", repeated),
            ("maybe", with(4, "external: maybe")),
            ("sign", with(3, "looked: +1796342400")),
            ("leading zero", with(3, "looked: 01796342400")),
            ("empty looked", with(3, "looked:")),
            ("empty value", with(1, "label: ")),
            ("read", with(6, "read: markdown")),
            ("title zero", with(8, "title: 0")),
            ("title sign", with(8, "title: -3")),
            ("other origin", other_origin),
            ("other digest", other_digest),
            ("short digest", short_digest),
            ("upper digest", upper_digest),
            ("extra line", extra),
            ("no final line feed", written.trim_end().to_owned()),
            ("empty", String::new()),
        ] {
            assert_eq!(Record::read(&text, &stem()), None, "{what}");
        }
    }

    fn raw(record: &Record) -> String {
        let value = |key: &str, value: &str| {
            if value.is_empty() {
                format!("{key}:\n")
            } else {
                format!("{key}: {value}\n")
            }
        };
        format!(
            "look: 1\n{}{}{}{}{}{}{}{}",
            value("label", &record.label),
            value("digest", &record.digest),
            value("looked", &record.looked.to_string()),
            value("external", if record.external { "yes" } else { "no" }),
            value("file", &record.file),
            value("read", record.read_as.word()),
            value("extractor", &record.extractor),
            value(
                "title",
                &record.title.map(|n| n.to_string()).unwrap_or_default()
            ),
        )
    }

    fn named_by_its_own_bytes(record: &Record) -> Stem {
        Stem {
            origin: sha256(record.label.as_bytes())[..32].to_owned(),
            text: record.digest["sha256:".len()..][..32].to_owned(),
        }
    }

    fn judged_whole() {
        let pdf = Record {
            external: true,
            file: "/home/me/saved/soil.pdf".to_owned(),
            read_as: ReadAs::Pdf,
            extractor: "pdftotext".to_owned(),
            ..record()
        };
        let unfit = |what: &str, record: Record| {
            let stem = named_by_its_own_bytes(&record);
            assert_eq!(Record::read(&raw(&record), &stem), None, "{what}");
            assert_eq!(record.text(), None, "{what}");
        };
        let fit = |record: Record| {
            let stem = named_by_its_own_bytes(&record);
            assert_eq!(Record::read(&raw(&record), &stem), Some(record.clone()));
            assert_eq!(record.text(), Some(raw(&record)));
        };
        fit(record());
        fit(pdf.clone());
        fit(Record {
            external: true,
            file: "/home/me/beds.pdf".to_owned(),
            ..record()
        });
        fit(Record {
            extractor: "pdftotext 26.11.0 -layout".to_owned(),
            ..pdf.clone()
        });
        unfit(
            "a relative file",
            Record {
                external: true,
                file: "beds.pdf".to_owned(),
                ..record()
            },
        );
        unfit(
            "a path for a program",
            Record {
                extractor: "/home/me/bin/pdftotext 26.11.0".to_owned(),
                ..pdf.clone()
            },
        );
        for extractor in [
            " ",
            " /home/me/bin/pdftotext",
            " 26.11.0",
            " /home/me/bin/pdftotext 26.11.0",
        ] {
            unfit(
                "an extractor that begins with white space",
                Record {
                    extractor: extractor.to_owned(),
                    ..pdf.clone()
                },
            );
        }
        let writes_nothing = |what: &str, record: Record| assert_eq!(record.text(), None, "{what}");
        writes_nothing(
            "a title of 0",
            Record {
                title: Some(0),
                ..record()
            },
        );
        writes_nothing(
            "a short digest",
            Record {
                digest: "sha256:x".to_owned(),
                ..record()
            },
        );
        let digits = sha256(capture());
        let at = digits
            .find(|c: char| c.is_ascii_lowercase())
            .expect("a letter");
        let mut shouted = digits.clone();
        shouted.replace_range(at..=at, &digits[at..=at].to_uppercase());
        writes_nothing(
            "an upper-case digit",
            Record {
                digest: format!("sha256:{shouted}"),
                ..record()
            },
        );
        writes_nothing(
            "a relative file",
            Record {
                external: true,
                file: "beds.pdf".to_owned(),
                ..record()
            },
        );
        writes_nothing(
            "a path for a program",
            Record {
                extractor: "/home/me/bin/pdftotext".to_owned(),
                ..pdf.clone()
            },
        );
        fit(Record {
            external: true,
            label: "doc:Shed manual".to_owned(),
            ..record()
        });
        unfit(
            "extractor under html",
            Record {
                extractor: "pdftotext".to_owned(),
                ..record()
            },
        );
        unfit(
            "a pdf with no extractor",
            Record {
                extractor: String::new(),
                ..pdf.clone()
            },
        );
        unfit(
            "a file under external no",
            Record {
                file: "/x".to_owned(),
                ..record()
            },
        );
        unfit(
            "external no with a doc label",
            Record {
                label: "doc:Shed manual".to_owned(),
                ..record()
            },
        );
        unfit(
            "a tab in file",
            Record {
                external: true,
                file: "/a\tb".to_owned(),
                ..record()
            },
        );
        unfit(
            "a carriage return ending extractor",
            Record {
                extractor: "pdftotext\r".to_owned(),
                ..pdf.clone()
            },
        );
        for label in ["url:ftp://example.org/x", "url:https://", "doc:", "page:x"] {
            unfit(
                label,
                Record {
                    external: true,
                    label: label.to_owned(),
                    ..record()
                },
            );
        }
    }

    #[test]
    fn a_records_title_is_a_heading_the_look_could_take() {
        let capture = "intro\n# Beds\n\n## Two\n```\n# x\n```\n# A\tB\n";
        let at = |title: Option<usize>| Record { title, ..record() }.title_is_a_heading(capture);
        assert!(at(Some(2)));
        assert!(at(None));
        for (what, line) in [
            ("past the end", 9),
            ("blank", 3),
            ("level 2", 4),
            ("inside a fence", 6),
            ("a tab", 8),
            ("plain text", 1),
        ] {
            assert!(!at(Some(line)), "{what}");
        }
    }

    #[test]
    fn a_capture_is_a_records_only_by_its_whole_digest() {
        let record = record();
        assert!(record.is_capture(capture()));
        assert!(!record.is_capture(b"# Raised beds\nsoiL\n"));
        let mut last = record.digest.clone();
        let flipped = if last.ends_with('0') { '1' } else { '0' };
        last.pop();
        last.push(flipped);
        let near = Record {
            digest: last,
            ..record
        };
        assert_eq!(
            Record::read(&near.text().expect("whole"), &stem()),
            Some(near.clone())
        );
        assert!(!near.is_capture(capture()));
    }

    #[test]
    fn a_pairs_stem_says_its_origin_and_its_text() {
        let stem = stem();
        assert_eq!(stem.origin, sha256(LABEL.as_bytes())[..32]);
        assert_eq!(stem.text, sha256(capture())[..32]);
        let url = Origin::parse("https://Example.org/Garden/beds").expect("a URL");
        assert_eq!(
            Stem::of(&url, capture()).origin,
            sha256(b"url:https://Example.org/Garden/beds")[..32]
        );
        let document = Origin::parse("doc:Shed manual").expect("a name");
        let by_document = Stem::of(&document, capture());
        assert_eq!(by_document.origin, sha256(b"doc:Shed manual")[..32]);
        assert_eq!(by_document.origin.len(), 32);
        assert_eq!(
            stem.capture_name(),
            format!("{}-{}.capture", stem.origin, stem.text)
        );
        assert_eq!(
            stem.record_name(),
            format!("{}-{}.look", stem.origin, stem.text)
        );
        let at = |name: String| Path::new("/home/me/.local/state/bilbo/.looks").join(name);
        assert_eq!(
            Stem::of_path(&at(stem.capture_name())),
            Some((stem.clone(), Held::Capture))
        );
        assert_eq!(
            Stem::of_path(&at(stem.record_name())),
            Some((stem.clone(), Held::Record))
        );
        for name in [
            "beds.capture".to_owned(),
            format!("{}.capture", stem.origin),
            format!("{}-{}.md", stem.origin, stem.text),
            format!("{}-{}.capture.part", stem.origin, stem.text),
            format!("{}-{}.capture", stem.origin.to_uppercase(), stem.text),
            format!("{}-{}x.capture", stem.origin, stem.text),
            ".lock".to_owned(),
        ] {
            assert_eq!(Stem::of_path(&at(name.clone())), None, "{name}");
        }
        assert!(!stem.capture_name().contains('/'));
        let slashed = Origin::parse("https://example.org/a/b?c=d/e").expect("a URL");
        assert!(!Stem::of(&slashed, capture()).capture_name().contains('/'));
        assert_eq!(
            stem.origin,
            sha256(b"url:https://example.org/garden/beds")[..32]
        );
    }

    #[test]
    fn a_look_is_old_at_the_limit_and_from_the_future() {
        let limit = Duration::from_secs(24 * 60 * 60);
        let record = record();
        let looked = record.looked;
        let at = |now: u64| record.is_old(UNIX_EPOCH + Duration::from_secs(now), limit);
        assert!(!at(looked));
        assert!(!at(looked + limit.as_secs() - 1));
        assert!(at(looked + limit.as_secs()));
        assert!(at(looked + limit.as_secs() + 1));
        assert!(at(looked - 1));
        let odd = Duration::from_millis(60_001);
        let moment = |seconds: u64| UNIX_EPOCH + Duration::from_secs(seconds);
        assert!(!record.is_old(moment(looked + 60), odd));
        assert!(record.is_old(moment(looked + 61), odd));

        let minute = Duration::from_secs(60);
        let now = moment(1_000_000);
        assert!(!old(now - Duration::from_millis(59_900), now, minute));
        assert!(old(now - Duration::from_secs(60), now, minute));
        assert!(old(now + Duration::from_millis(1), now, minute));
        assert!(old(UNIX_EPOCH - Duration::from_secs(1), now, minute));
        let beyond = Record {
            looked: u64::MAX,
            ..record.clone()
        };
        assert!(beyond.is_old(now, minute));
    }
}
