use crate::convert::{Convert, OverBound, Page};
use crate::extract::{Extract, Failure};
use crate::fetch::{self, Ended, Fault, Fetch, Target, Unfit};
use crate::keys::ConvertBounds;
use crate::media::{self, Declared, ReadAs};
use crate::text;

const LAYOUT: &str = " -layout";

pub fn read_by_columns(read_as: ReadAs, extractor: &str) -> bool {
    read_as == ReadAs::Pdf && !extractor.ends_with(LAYOUT)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    pub text: String,
    pub read_as: ReadAs,
    pub external: bool,
    pub page: Option<Page>,
    pub extractor: Option<String>,
    pub columns_ignored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    Over,
    MarkdownOver,
    TooDeep,
    NotUtf8(usize),
    NoText(ReadAs),
    Program(Failure),
    Fault(Fault),
    Status(u16),
    Coding(String),
    CodingUnreadable,
    Media(String),
    MediaUnreadable,
    Redirect(Target),
}

pub fn from_file(
    read_as: ReadAs,
    bytes: &[u8],
    columns: bool,
    bounds: &ConvertBounds,
    convert: &dyn Convert,
    extract: &dyn Extract,
) -> Result<Capture, Reason> {
    if bytes.len() as u64 > bounds.size {
        return Err(Reason::Over);
    }
    from_bytes(read_as, bytes, true, columns, bounds, convert, extract)
}

fn from_bytes(
    read_as: ReadAs,
    bytes: &[u8],
    external: bool,
    columns: bool,
    bounds: &ConvertBounds,
    convert: &dyn Convert,
    extract: &dyn Extract,
) -> Result<Capture, Reason> {
    let mut capture = Capture {
        text: String::new(),
        read_as,
        external,
        page: None,
        extractor: None,
        columns_ignored: columns && read_as != ReadAs::Pdf,
    };
    let output;
    let raw: &[u8] = match read_as {
        ReadAs::Pdf => {
            let layout = !columns;
            let extracted = extract.extract(bytes, layout).map_err(Reason::Program)?;
            let version = extracted
                .version
                .map(|version| format!(" {version}"))
                .unwrap_or_default();
            let flag = if layout { LAYOUT } else { "" };
            capture.extractor = Some(format!("{}{version}{flag}", extracted.name));
            output = extracted.output;
            &output
        }
        ReadAs::Html | ReadAs::Text => bytes,
    };
    let utf8 = text::utf8(raw).map_err(Reason::NotUtf8)?;
    let held = if read_as == ReadAs::Html {
        let converted = convert
            .convert(utf8, bounds)
            .map_err(|refused| match refused {
                OverBound::Size => Reason::MarkdownOver,
                OverBound::Depth => Reason::TooDeep,
            })?;
        capture.page = Some(converted.page);
        converted.markdown
    } else {
        text::line_feeds(utf8)
    };
    if held.len() as u64 > bounds.size {
        return Err(Reason::Over);
    }
    if text::is_blank(&held) {
        return Err(Reason::NoText(read_as));
    }
    capture.text = held;
    Ok(capture)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub capture: Capture,
    pub redirected: Option<String>,
    pub at: std::time::SystemTime,
}

pub struct Ports<'a> {
    pub fetch: &'a dyn Fetch,
    pub convert: &'a dyn Convert,
    pub extract: &'a dyn Extract,
    pub clock: &'a dyn Fn() -> std::time::SystemTime,
    pub redirects: u8,
    pub told: &'a dyn Fn(ReadAs),
}

pub fn from_url(
    url: &str,
    columns: bool,
    bounds: &ConvertBounds,
    ports: &Ports<'_>,
) -> Result<Fetched, Reason> {
    let mut walked =
        fetch::walk(ports.fetch, url, ports.redirects).map_err(|ended| match ended {
            Ended::Fault(fault) => Reason::Fault(fault),
            Ended::Redirect(target) => Reason::Redirect(target),
        })?;
    let declared = fetch::judge(&walked.head).map_err(|unfit| match unfit {
        Unfit::Status(status) => Reason::Status(status),
        Unfit::Coding(coding) => Reason::Coding(coding),
        Unfit::CodingUnreadable => Reason::CodingUnreadable,
        Unfit::Media(essence) => Reason::Media(essence),
        Unfit::MediaUnreadable => Reason::MediaUnreadable,
    })?;
    let bytes = walked.body.read().map_err(|fault| match fault {
        Fault::Over => Reason::Over,
        other => Reason::Fault(other),
    })?;
    let at = (ports.clock)();
    let read_as = match declared {
        Declared::Is(read_as) => read_as,
        _ => media::sniffed(&bytes),
    };
    (ports.told)(read_as);
    let capture = from_bytes(
        read_as,
        &bytes,
        false,
        columns,
        bounds,
        ports.convert,
        ports.extract,
    )?;
    Ok(Fetched {
        capture,
        redirected: walked.redirected,
        at,
    })
}
