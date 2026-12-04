use std::ops::RangeInclusive;
use std::time::Duration;

use bilbo_settings::duration::{self, MILLISECOND, MINUTE, SECOND};
use bilbo_settings::error::Error;
use bilbo_settings::key::{About, Default, Key, Resolved, Shown, Source, Value, quote};
use bilbo_settings::size::{self, MIB};

fn within(value: &Value<'_>, range: RangeInclusive<Duration>) -> Result<Duration, Error> {
    duration::read(value)
        .filter(|length| range.contains(length))
        .ok_or_else(|| value.refuse())
}

fn count<T: TryFrom<i64> + PartialOrd>(
    value: &Value<'_>,
    range: RangeInclusive<T>,
) -> Result<T, Error> {
    value
        .integer()
        .and_then(|count| T::try_from(count).ok())
        .filter(|count| range.contains(count))
        .ok_or_else(|| value.refuse())
}

pub const SIZE: Key<u64> = Key {
    about: About {
        name: "pages.size",
        variable: Some("BILBO_PAGES_SIZE"),
        default: Default::Toml(r#""16 MiB""#),
        allowed: "between 1 KiB and 256 MiB",
        doc: "The most bytes bilbo takes of a page: of an answer's body, of a saved file, of what the PDF program prints, and of the Markdown a page converts to.",
    },
    parse: |value| {
        size::read(value)
            .filter(|bytes| (1024..=256 * MIB).contains(bytes))
            .ok_or_else(|| value.refuse())
    },
    show: |bytes| size::show(*bytes),
};

pub const TIMEOUT: Key<Duration> = Key {
    about: About {
        name: "pages.timeout",
        variable: Some("BILBO_PAGES_TIMEOUT"),
        default: Default::Toml(r#""1m""#),
        allowed: "between 1s and 10m",
        doc: "How long one fetch may take, its redirects included, and one run of the PDF program.",
    },
    parse: |value| within(value, SECOND..=10 * MINUTE),
    show: |length| duration::show(*length),
};

pub const POLL: Key<Duration> = Key {
    about: About {
        name: "pages.poll",
        variable: Some("BILBO_PAGES_POLL"),
        default: Default::Toml(r#""5ms""#),
        allowed: "between 1ms and 1s",
        doc: "How often a run looks whether the PDF program it started has ended: a child has no timed wait.",
    },
    parse: |value| within(value, MILLISECOND..=SECOND),
    show: |length| duration::show(*length),
};

pub const REDIRECTS: Key<u8> = Key {
    about: About {
        name: "pages.redirects",
        variable: Some("BILBO_PAGES_REDIRECTS"),
        default: Default::Toml("10"),
        allowed: "a whole number from 0 to 20",
        doc: "How many redirects a fetch follows; 0 follows none.",
    },
    parse: |value| count(value, 0..=20),
    show: ToString::to_string,
};

pub const HTML_DEPTH: Key<usize> = Key {
    about: About {
        name: "pages.html.depth",
        variable: Some("BILBO_PAGES_HTML_DEPTH"),
        default: Default::Toml("128"),
        allowed: "a whole number from 8 to 256",
        doc: "How deep the elements of an HTML page may nest, html counted as 1; a page that nests deeper is refused.",
    },
    parse: |value| count(value, 8..=256),
    show: ToString::to_string,
};

pub const PDF_PROGRAM: Key<String> = Key {
    about: About {
        name: "pages.pdf.program",
        variable: Some("BILBO_PAGES_PDF_PROGRAM"),
        default: Default::Toml(r#""pdftotext""#),
        allowed: "a program's name or path, not empty, with no control character, no final / and no white space at the start of its name",
        doc: "The program bilbo starts to read a PDF's text, with the arguments pdftotext takes.",
    },
    parse: |value| {
        value
            .text()
            .filter(|program| {
                !program.is_empty()
                    && !program.ends_with('/')
                    && !program.chars().any(char::is_control)
                    && !program
                        .rsplit('/')
                        .next()
                        .is_some_and(|name| name.starts_with(char::is_whitespace))
            })
            .map(str::to_owned)
            .ok_or_else(|| value.refuse())
    },
    show: |program| quote(program),
};

pub const PDF_COLUMN_GAP: Key<usize> = Key {
    about: About {
        name: "pages.pdf.column_gap",
        variable: Some("BILBO_PAGES_PDF_COLUMN_GAP"),
        default: Default::Toml("4"),
        allowed: "a whole number from 2 to 64",
        doc: "How many spaces in a row inside a line of a PDF's text bilbo takes for the gap between two columns.",
    },
    parse: |value| count(value, 2..=64),
    show: ToString::to_string,
};

pub const PDF_COLUMN_SHARE: Key<f64> = Key {
    about: About {
        name: "pages.pdf.column_share",
        variable: Some("BILBO_PAGES_PDF_COLUMN_SHARE"),
        default: Default::Toml("0.3"),
        allowed: "a number from 0 to 1",
        doc: "A look says a PDF may be set in columns when at least this share of its lines hold such a gap; 0 never says it.",
    },
    parse: |value| {
        value
            .decimal()
            .filter(|share| (0.0..=1.0).contains(share))
            .ok_or_else(|| value.refuse())
    },
    show: ToString::to_string,
};

pub const LOOK_HEADINGS_LISTED: Key<usize> = Key {
    about: About {
        name: "pages.look.headings_listed",
        variable: Some("BILBO_PAGES_LOOK_HEADINGS_LISTED"),
        default: Default::Toml("10"),
        allowed: "a whole number from 1 to 100",
        doc: "How many headings a look names of those the conversion lost, before it says how many more there are.",
    },
    parse: |value| count(value, 1..=100),
    show: ToString::to_string,
};

pub const LOOK_NAVIGATION_LINES: Key<usize> = Key {
    about: About {
        name: "pages.look.navigation_lines",
        variable: Some("BILBO_PAGES_LOOK_NAVIGATION_LINES"),
        default: Default::Toml("5"),
        allowed: "a whole number from 2 to 100",
        doc: "How many lines of links in a row a look takes for a menu.",
    },
    parse: |value| count(value, 2..=100),
    show: ToString::to_string,
};

pub const ABOUT: [&About; 10] = [
    &SIZE.about,
    &TIMEOUT.about,
    &POLL.about,
    &REDIRECTS.about,
    &HTML_DEPTH.about,
    &PDF_PROGRAM.about,
    &PDF_COLUMN_GAP.about,
    &PDF_COLUMN_SHARE.about,
    &LOOK_HEADINGS_LISTED.about,
    &LOOK_NAVIGATION_LINES.about,
];

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub size: Resolved<u64>,
    pub timeout: Resolved<Duration>,
    pub poll: Resolved<Duration>,
    pub redirects: Resolved<u8>,
    pub html_depth: Resolved<usize>,
    pub pdf_program: Resolved<String>,
    pub pdf_column_gap: Resolved<usize>,
    pub pdf_column_share: Resolved<f64>,
    pub look_headings_listed: Resolved<usize>,
    pub look_navigation_lines: Resolved<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchBounds {
    pub size: u64,
    pub timeout: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConvertBounds {
    pub size: u64,
    pub depth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramBounds {
    pub program: String,
    pub size: u64,
    pub timeout: Duration,
    pub poll: Duration,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Advice {
    pub headings_listed: usize,
    pub navigation_lines: usize,
    pub column_gap: usize,
    pub column_share: f64,
}

pub fn section(source: &Source<'_>) -> Result<Section, Error> {
    Ok(Section {
        size: SIZE.resolve(source)?,
        timeout: TIMEOUT.resolve(source)?,
        poll: POLL.resolve(source)?,
        redirects: REDIRECTS.resolve(source)?,
        html_depth: HTML_DEPTH.resolve(source)?,
        pdf_program: PDF_PROGRAM.resolve(source)?,
        pdf_column_gap: PDF_COLUMN_GAP.resolve(source)?,
        pdf_column_share: PDF_COLUMN_SHARE.resolve(source)?,
        look_headings_listed: LOOK_HEADINGS_LISTED.resolve(source)?,
        look_navigation_lines: LOOK_NAVIGATION_LINES.resolve(source)?,
    })
}

impl Section {
    pub fn shown(&self) -> [Shown; 10] {
        [
            SIZE.shown(&self.size),
            TIMEOUT.shown(&self.timeout),
            POLL.shown(&self.poll),
            REDIRECTS.shown(&self.redirects),
            HTML_DEPTH.shown(&self.html_depth),
            PDF_PROGRAM.shown(&self.pdf_program),
            PDF_COLUMN_GAP.shown(&self.pdf_column_gap),
            PDF_COLUMN_SHARE.shown(&self.pdf_column_share),
            LOOK_HEADINGS_LISTED.shown(&self.look_headings_listed),
            LOOK_NAVIGATION_LINES.shown(&self.look_navigation_lines),
        ]
    }

    pub fn fetch_bounds(&self) -> FetchBounds {
        FetchBounds {
            size: self.size.value,
            timeout: self.timeout.value,
        }
    }

    pub fn convert_bounds(&self) -> ConvertBounds {
        ConvertBounds {
            size: self.size.value,
            depth: self.html_depth.value,
        }
    }

    pub fn program_bounds(&self) -> ProgramBounds {
        ProgramBounds {
            program: self.pdf_program.value.clone(),
            size: self.size.value,
            timeout: self.timeout.value,
            poll: self.poll.value,
        }
    }

    pub fn advice(&self) -> Advice {
        Advice {
            headings_listed: self.look_headings_listed.value,
            navigation_lines: self.look_navigation_lines.value,
            column_gap: self.pdf_column_gap.value,
            column_share: self.pdf_column_share.value,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;
    use std::time::Duration;

    use bilbo_settings::file::File;
    use bilbo_settings::key::Source;

    use super::{ABOUT, Section, section};

    fn resolve(env: &[(&str, &str)], text: &str) -> Result<Section, String> {
        let var = |name: &str| {
            env.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        };
        let file = File::parse(Path::new("/c/config.toml"), text.as_bytes()).expect("toml");
        section(&Source {
            var: &var,
            file: &file,
        })
        .map_err(|error| error.to_string())
    }

    fn accepts(key: &str, accepted: &[&str], refused: &[&str]) {
        for text in accepted {
            assert!(
                resolve(&[], &format!("{key} = {text}")).is_ok(),
                "{key} = {text}"
            );
        }
        for text in refused {
            assert!(
                resolve(&[], &format!("{key} = {text}")).is_err(),
                "{key} = {text}"
            );
        }
    }

    #[test]
    fn each_key_takes_its_default_its_variable_and_refuses_what_is_outside() {
        let section = resolve(&[], "").expect("defaults");
        let shown: Vec<String> = section
            .shown()
            .iter()
            .map(|shown| format!("{} = {} ({})", shown.name, shown.value, shown.origin))
            .collect();
        assert_eq!(
            shown,
            [
                "pages.size = \"16 MiB\" (default)",
                "pages.timeout = \"1m\" (default)",
                "pages.poll = \"5ms\" (default)",
                "pages.redirects = 10 (default)",
                "pages.html.depth = 128 (default)",
                "pages.pdf.program = \"pdftotext\" (default)",
                "pages.pdf.column_gap = 4 (default)",
                "pages.pdf.column_share = 0.3 (default)",
                "pages.look.headings_listed = 10 (default)",
                "pages.look.navigation_lines = 5 (default)",
            ]
        );
        let variables: Vec<_> = ABOUT.iter().map(|about| about.variable).collect();
        assert_eq!(
            variables,
            [
                Some("BILBO_PAGES_SIZE"),
                Some("BILBO_PAGES_TIMEOUT"),
                Some("BILBO_PAGES_POLL"),
                Some("BILBO_PAGES_REDIRECTS"),
                Some("BILBO_PAGES_HTML_DEPTH"),
                Some("BILBO_PAGES_PDF_PROGRAM"),
                Some("BILBO_PAGES_PDF_COLUMN_GAP"),
                Some("BILBO_PAGES_PDF_COLUMN_SHARE"),
                Some("BILBO_PAGES_LOOK_HEADINGS_LISTED"),
                Some("BILBO_PAGES_LOOK_NAVIGATION_LINES"),
            ]
        );

        let fetch = section.fetch_bounds();
        assert_eq!(fetch.size, 16 << 20);
        assert_eq!(fetch.timeout, Duration::from_secs(60));
        assert_eq!(section.redirects.value, 10);
        let convert = section.convert_bounds();
        assert_eq!((convert.size, convert.depth), (16 << 20, 128));
        let program = section.program_bounds();
        assert_eq!(program.program, "pdftotext");
        assert_eq!(program.size, 16 << 20);
        assert_eq!(program.timeout, Duration::from_secs(60));
        assert_eq!(program.poll, Duration::from_millis(5));
        let advice = section.advice();
        assert_eq!(
            (
                advice.headings_listed,
                advice.navigation_lines,
                advice.column_gap
            ),
            (10, 5, 4)
        );
        assert!((advice.column_share - 0.3).abs() < f64::EPSILON);

        let set = resolve(
            &[
                ("BILBO_PAGES_SIZE", "2 KiB"),
                ("BILBO_PAGES_REDIRECTS", "0"),
            ],
            "pages.size = \"1 MiB\"\npages.redirects = 3",
        )
        .expect("variables win");
        assert_eq!((set.size.value, set.redirects.value), (2048, 0));

        let variables = [
            ("BILBO_PAGES_SIZE", "2 KiB"),
            ("BILBO_PAGES_TIMEOUT", "2m"),
            ("BILBO_PAGES_POLL", "20ms"),
            ("BILBO_PAGES_REDIRECTS", "3"),
            ("BILBO_PAGES_HTML_DEPTH", "9"),
            ("BILBO_PAGES_PDF_PROGRAM", "/opt/poppler/pdf"),
            ("BILBO_PAGES_PDF_COLUMN_GAP", "7"),
            ("BILBO_PAGES_PDF_COLUMN_SHARE", "0.5"),
            ("BILBO_PAGES_LOOK_HEADINGS_LISTED", "12"),
            ("BILBO_PAGES_LOOK_NAVIGATION_LINES", "8"),
        ];
        let set = resolve(&variables, "").expect("variables");
        let fetch = set.fetch_bounds();
        assert_eq!(
            (fetch.size, fetch.timeout, set.redirects.value),
            (2048, Duration::from_secs(120), 3)
        );
        let convert = set.convert_bounds();
        assert_eq!((convert.size, convert.depth), (2048, 9));
        let program = set.program_bounds();
        assert_eq!(
            (
                program.program.as_str(),
                program.size,
                program.timeout,
                program.poll
            ),
            (
                "/opt/poppler/pdf",
                2048,
                Duration::from_secs(120),
                Duration::from_millis(20)
            )
        );
        let advice = set.advice();
        assert_eq!(
            (
                advice.headings_listed,
                advice.navigation_lines,
                advice.column_gap
            ),
            (12, 8, 7)
        );
        assert!((advice.column_share - 0.5).abs() < f64::EPSILON);

        accepts(
            "pages.size",
            &["1024", "\"1 KiB\"", "\"256 MiB\""],
            &["1023", "\"257 MiB\""],
        );
        accepts(
            "pages.timeout",
            &["\"1s\"", "\"10m\""],
            &["\"0s\"", "\"11m\""],
        );
        accepts("pages.poll", &["\"1ms\"", "\"1s\""], &["\"0ms\"", "\"2s\""]);
        accepts("pages.redirects", &["0", "20"], &["-1", "21", "\"3\""]);
        accepts(
            "pages.html.depth",
            &["8", "128", "256"],
            &["7", "257", "\"9\"", "-1"],
        );
        accepts("pages.pdf.column_gap", &["2", "64"], &["1", "65"]);
        accepts(
            "pages.pdf.column_share",
            &["0", "0.3", "1", "0.0"],
            &["-0.1", "1.1", "\"0.5\""],
        );
        accepts("pages.look.headings_listed", &["1", "100"], &["0", "101"]);
        accepts("pages.look.navigation_lines", &["2", "100"], &["1", "101"]);
        accepts(
            "pages.pdf.program",
            &[
                "\"pdftotext\"",
                "\"/opt/poppler/bin/pdftotext\"",
                "\"/opt /bin/pdf\"",
            ],
            &[
                "\"\"",
                "\"pdftotext\\n\"",
                "\"bin/\"",
                "\"/\"",
                "3",
                "\"/opt/bin/ pdf\"",
                "\" pdftotext\"",
            ],
        );
    }
}
