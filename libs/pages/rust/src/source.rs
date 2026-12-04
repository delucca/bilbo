use crate::hash;
use crate::lines;
use crate::origin::Origin;
use crate::ranges::Ranges;
use crate::text;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Title<'a> {
    Given(&'a str),
    Line(usize, &'a str),
    Absent,
}

#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub capture: &'a str,
    pub ranges: Option<&'a Ranges>,
    pub title: Title<'a>,
    pub origin: &'a Origin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    NoText,
    PastEnd { last: usize, count: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub body: String,
    pub digest: String,
    pub kept: Option<String>,
    pub titled_by_origin: bool,
    pub moved_down: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Front<'a> {
    pub origin: &'a Origin,
    pub day: &'a str,
    pub external: bool,
    pub extractor: Option<&'a str>,
}

fn is_heading(line: &str) -> bool {
    lines::heading(line).is_some() || line.starts_with("# ")
}

fn selected<'a>(
    capture: &'a str,
    pairs: &'a [(usize, usize)],
) -> impl Iterator<Item = &'a str> + 'a {
    let mut at = 0;
    lines::each(capture)
        .enumerate()
        .take(pairs.last().map_or(0, |pair| pair.1))
        .filter_map(move |(index, line)| {
            let number = index + 1;
            while at < pairs.len() && pairs[at].1 < number {
                at += 1;
            }
            (at < pairs.len() && pairs[at].0 <= number).then_some(line)
        })
}

pub fn make(request: &Request<'_>) -> Result<Made, Refusal> {
    let count = lines::each(request.capture).count();
    let selected_ranges = match request.ranges {
        Some(ranges) if ranges.last() > count => {
            return Err(Refusal::PastEnd {
                last: ranges.last(),
                count,
            });
        }
        Some(ranges) => ranges.clone(),
        None => Ranges::all(count),
    };
    let (title, left, titled_by_origin) = match request.title {
        Title::Given(title) => (title.to_owned(), selected_ranges.clone(), false),
        Title::Line(line, title) => (title.to_owned(), selected_ranges.without(line), false),
        Title::Absent => (request.origin.shown(), selected_ranges.clone(), true),
    };
    let mut fences = lines::Fences::default();
    let mut holds_text = false;
    let mut moved_down = false;
    for line in selected(request.capture, left.pairs()) {
        holds_text |= !text::is_blank(line);
        moved_down |= fences.outside(line) && line.starts_with("# ");
    }
    if !holds_text {
        return Err(Refusal::NoText);
    }
    let mut fences = lines::Fences::default();
    let mut body = format!("# {title}\n\n");
    for line in selected(request.capture, left.pairs()) {
        if fences.outside(line) && moved_down && is_heading(line) {
            body.push('#');
        }
        body.push_str(line);
        body.push('\n');
    }
    let digest = format!("sha256:{}", hash::sha256(body.as_bytes()));
    Ok(Made {
        body,
        digest,
        kept: (!selected_ranges.is_whole(count)).then(|| left.spelled()),
        titled_by_origin,
        moved_down,
    })
}

pub fn text(made: &Made, front: &Front<'_>, id: &str) -> String {
    let mut entry = format!(
        "---\nid: {id}\nfetched: {}\norigin: {}\ndigest: {}\n",
        front.day,
        front.origin.frontmatter(),
        made.digest
    );
    if let Some(kept) = &made.kept {
        entry.push_str(&format!("kept: {kept}\n"));
    }
    if front.external {
        entry.push_str("capture: external\n");
    }
    if let Some(extractor) = front.extractor {
        entry.push_str(&format!("extractor: {extractor}\n"));
    }
    entry.push_str("---\n");
    entry.push_str(&made.body);
    entry
}

fn held_digest(bytes: &[u8]) -> Option<&[u8]> {
    let bytes = bytes.strip_prefix(text::BYTE_ORDER_MARK).unwrap_or(bytes);
    let mut lines = bytes
        .split(|byte| *byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    if lines.next()? != b"---" {
        return None;
    }
    let mut digest = None;
    for line in lines {
        if line == b"---" {
            return digest;
        }
        if digest.is_none() {
            digest = line.strip_prefix(b"digest: ");
        }
    }
    None
}

pub fn bytes(made: &Made, front: &Front<'_>, id: &str, earlier: Option<&[u8]>) -> Vec<u8> {
    match earlier {
        Some(held) if held_digest(held) == Some(made.digest.as_bytes()) => held.to_vec(),
        _ => text(made, front, id).into_bytes(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Front, Made, Refusal, Request, Title, bytes, make, text};
    use crate::hash::sha256;
    use crate::origin::Origin;
    use crate::ranges::Ranges;

    const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE";

    fn origin() -> Origin {
        Origin::parse("https://example.org/garden/beds").expect("a URL")
    }

    fn front(origin: &Origin) -> Front<'_> {
        Front {
            origin,
            day: "2026-12-03",
            external: false,
            extractor: None,
        }
    }

    fn built(capture: &str, ranges: Option<&str>, title: Title<'_>) -> Result<Made, Refusal> {
        let ranges = ranges.map(|text| Ranges::parse(text).expect("ranges"));
        make(&Request {
            capture,
            ranges: ranges.as_ref(),
            title,
            origin: &origin(),
        })
    }

    const EIGHT: &str = "intro\n# Raised beds\nsoil\nmore soil\n\nwater\nsun\nend\n";

    #[test]
    fn a_page_kept_whole_is_its_frontmatter_its_title_line_and_every_other_line() {
        let capture = "intro\n# Raised beds\nsoil\nwater\nend\n";
        let made = built(capture, None, Title::Line(2, "Raised beds")).expect("made");
        let body = "# Raised beds\n\nintro\nsoil\nwater\nend\n";
        assert_eq!(made.body, body);
        assert_eq!(made.kept, None);
        assert_eq!(made.digest, format!("sha256:{}", sha256(body.as_bytes())));
        let origin = origin();
        assert_eq!(
            text(&made, &front(&origin), ID),
            format!(
                "---\nid: {ID}\nfetched: 2026-12-03\norigin: \"url: https://example.org/garden/beds\"\ndigest: {}\n---\n{body}",
                made.digest
            )
        );
    }

    #[test]
    fn kept_is_left_out_only_when_the_lines_selected_are_the_whole_capture() {
        let line_two = Title::Line(2, "Raised beds");
        let kept = |ranges: Option<&str>, title| built(EIGHT, ranges, title).expect("made");
        let rendered = |ranges: &str| {
            let made = kept(Some(ranges), line_two);
            let origin = origin();
            let entry = text(&made, &front(&origin), ID);
            let digest = format!("digest: {}\n", made.digest);
            let after = entry.split_once(&digest).expect("a digest line").1;
            (
                made.kept.clone(),
                after.lines().take(2).map(str::to_owned).collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            rendered("1-3,4-5"),
            (
                Some("1-1,3-5".to_owned()),
                vec!["kept: 1-1,3-5".to_owned(), "---".to_owned()]
            )
        );
        assert_eq!(
            rendered("1-1,3-8"),
            (
                Some("1-1,3-8".to_owned()),
                vec!["kept: 1-1,3-8".to_owned(), "---".to_owned()]
            )
        );
        assert_eq!(
            kept(Some("1-3,4-5"), line_two).kept.as_deref(),
            Some("1-1,3-5")
        );
        for ranges in ["1-8", "1-4,5-8"] {
            let made = kept(Some(ranges), line_two);
            assert_eq!(made.kept, None, "{ranges}");
            assert!(!made.body.contains("intro\n# Raised"), "{ranges}");
            assert!(made.body.starts_with("# Raised beds\n\nintro\nsoil\n"));
        }
        assert_eq!(
            kept(Some("1-1,3-8"), line_two).kept.as_deref(),
            Some("1-1,3-8")
        );
        let given = kept(Some("1-8"), Title::Given("Beds"));
        assert_eq!(given.kept, None);
        assert!(given.body.contains("\n## Raised beds\n"));
        assert_eq!(kept(None, line_two).kept, None);
    }

    #[test]
    fn the_titles_line_is_a_line_number_and_no_other_line_of_its_text_goes() {
        let capture = "# Beds\nsoil\n# Beds\nwater\n";
        let made = built(capture, None, Title::Line(3, "Beds")).expect("made");
        assert_eq!(made.body, "# Beds\n\n## Beds\nsoil\nwater\n");
        assert!(made.moved_down);
        assert_eq!(made.kept, None);
    }

    #[test]
    fn a_level_1_heading_left_moves_every_heading_down_outside_fences() {
        let capture = "# One\n## Two\n```\n# in a fence\n```\n###### Six\n#\nplain\n";
        let made = built(capture, None, Title::Given("T")).expect("made");
        assert_eq!(
            made.body,
            "# T\n\n## One\n### Two\n```\n# in a fence\n```\n####### Six\n#\nplain\n"
        );
        assert!(made.moved_down);
        let empty = built("# \n## Two\n", None, Title::Given("T")).expect("made");
        assert_eq!(empty.body, "# T\n\n## \n### Two\n");
        let fenced = built("## Two\n```\n# x\n```\n", None, Title::Given("T")).expect("made");
        assert_eq!(fenced.body, "# T\n\n## Two\n```\n# x\n```\n");
        assert!(!fenced.moved_down);
    }

    #[test]
    fn a_title_given_is_the_title_and_takes_no_line_out() {
        let made = built("# Beds\nsoil\n", None, Title::Given("Beds")).expect("made");
        assert_eq!(made.body, "# Beds\n\n## Beds\nsoil\n");
        assert!(!made.titled_by_origin);
    }

    #[test]
    fn with_no_title_line_the_title_is_the_origin_and_it_is_said() {
        let made = built("soil\n", None, Title::Absent).expect("made");
        assert_eq!(made.body, "# https://example.org/garden/beds\n\nsoil\n");
        assert!(made.titled_by_origin);
        let document = Origin::parse("doc:Shed manual").expect("a name");
        let made = make(&Request {
            capture: "soil\n",
            ranges: None,
            title: Title::Absent,
            origin: &document,
        })
        .expect("made");
        assert_eq!(made.body, "# doc:Shed manual\n\nsoil\n");
        assert!(made.titled_by_origin);
    }

    #[test]
    fn capture_and_extractor_stand_only_where_they_apply_and_last() {
        let origin = origin();
        let made = built(EIGHT, Some("3-4"), Title::Given("Beds")).expect("made");
        let keys = |front: &Front<'_>| -> Vec<String> {
            text(&made, front, ID)
                .lines()
                .skip(1)
                .take_while(|line| *line != "---")
                .map(|line| line.split(':').next().expect("a key").to_owned())
                .collect()
        };
        let plain = front(&origin);
        assert_eq!(keys(&plain), ["id", "fetched", "origin", "digest", "kept"]);
        let external = Front {
            external: true,
            ..plain
        };
        assert_eq!(
            keys(&external),
            ["id", "fetched", "origin", "digest", "kept", "capture"]
        );
        let extracted = Front {
            extractor: Some("pdftotext"),
            ..plain
        };
        assert_eq!(
            keys(&extracted),
            ["id", "fetched", "origin", "digest", "kept", "extractor"]
        );
        let both = Front {
            external: true,
            extractor: Some("pdftotext 26.11.0 -layout"),
            ..plain
        };
        assert_eq!(
            keys(&both),
            [
                "id",
                "fetched",
                "origin",
                "digest",
                "kept",
                "capture",
                "extractor"
            ]
        );
        assert!(
            text(&made, &both, ID)
                .contains("\ncapture: external\nextractor: pdftotext 26.11.0 -layout\n---\n")
        );
        for extractor in [
            "pdftotext",
            "pdftotext 26.11.0",
            "pdftotext 26.11.0 -layout",
        ] {
            let front = Front {
                extractor: Some(extractor),
                ..plain
            };
            assert!(
                text(&made, &front, ID).contains(&format!("\nextractor: {extractor}\n---\n")),
                "{extractor}"
            );
        }
        let whole = built(EIGHT, None, Title::Given("Beds")).expect("made");
        assert!(!text(&whole, &plain, ID).contains("kept:"));
    }

    #[test]
    fn the_same_body_gives_back_the_bytes_held_whatever_the_day() {
        let origin = origin();
        let made = built(EIGHT, None, Title::Line(2, "Raised beds")).expect("made");
        let earlier_day = Front {
            day: "2026-01-02",
            ..front(&origin)
        };
        let held = text(&made, &earlier_day, "01JC5Q3V7XKM4P8R2T6W9YB0DF").into_bytes();
        let today = front(&origin);
        assert_eq!(bytes(&made, &today, ID, Some(&held)), held);
        let other = built(EIGHT, None, Title::Given("Other")).expect("made");
        let new = text(&other, &today, ID).into_bytes();
        assert_eq!(bytes(&other, &today, ID, Some(&held)), new);
        let no_digest = b"---\nid: x\n---\n# Beds\n".to_vec();
        let no_frontmatter = made.body.clone().into_bytes();
        let unclosed = format!("---\nid: x\ndigest: {}\n", made.digest).into_bytes();
        let new = text(&made, &today, ID).into_bytes();
        let after_the_closing_line =
            format!("---\nid: x\n---\ndigest: {}\n", made.digest).into_bytes();
        for earlier in [
            Some(&no_digest[..]),
            Some(&no_frontmatter[..]),
            Some(&unclosed[..]),
            Some(&after_the_closing_line[..]),
            None,
        ] {
            assert_eq!(bytes(&made, &today, ID, earlier), new);
        }
        let digest = &made.digest;
        let crlf = format!("---\r\nid: x\r\ndigest: {digest}\r\n---\r\n# Beds\r\n").into_bytes();
        let marked = format!("\u{feff}---\nid: x\ndigest: {digest}\n---\n# Beds\n").into_bytes();
        let mut tail = format!("---\nid: x\ndigest: {digest}\n---\n").into_bytes();
        tail.extend_from_slice(b"\xff\xfe not utf-8\n");
        for held in [crlf, marked, tail] {
            assert_eq!(bytes(&made, &today, ID, Some(&held)), held);
        }
    }

    #[test]
    fn ranges_past_the_captures_end_are_refused_before_a_line_is_copied() {
        assert_eq!(
            built("soil\n", Some("1-999999999"), Title::Absent),
            Err(Refusal::PastEnd {
                last: 999_999_999,
                count: 1
            })
        );
        assert_eq!(
            built("soil\n", Some("1-2"), Title::Absent),
            Err(Refusal::PastEnd { last: 2, count: 1 })
        );
        assert!(built("soil\n", Some("1-1"), Title::Absent).is_ok());
    }

    #[test]
    fn lines_that_hold_no_text_are_refused() {
        assert_eq!(
            built("\n\nsoil\n", Some("1-2"), Title::Absent),
            Err(Refusal::NoText)
        );
        assert_eq!(
            built("a\n   \n\t\n", Some("2-3"), Title::Given("T")),
            Err(Refusal::NoText)
        );
        assert_eq!(
            built("# Beds\nsoil\n", Some("1-1"), Title::Line(1, "Beds")),
            Err(Refusal::NoText)
        );
        assert!(built("# Beds\nsoil\n", Some("1-2"), Title::Line(1, "Beds")).is_ok());
    }
}
