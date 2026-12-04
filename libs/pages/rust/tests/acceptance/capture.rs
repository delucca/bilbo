use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use bilbo_pages::capture::{Capture, Ports, Reason, from_file, from_url};
use bilbo_pages::convert::{Convert, Converted, Heading, OverBound, Page};
use bilbo_pages::extract::{Extract, Extracted, Failure};
use bilbo_pages::fetch::{Body, Chain, Fault, Fetch, Head, Target};
use bilbo_pages::keys::ConvertBounds;
use bilbo_pages::media::{ReadAs, of_file};

struct Converting {
    answer: Result<Converted, OverBound>,
    seen: RefCell<Vec<(String, ConvertBounds)>>,
    given: Cell<usize>,
}

impl Convert for Converting {
    fn convert(&self, html: &str, bounds: &ConvertBounds) -> Result<Converted, OverBound> {
        self.seen.borrow_mut().push((html.to_owned(), *bounds));
        let answer = self.answer.clone();
        if let Ok(converted) = &answer {
            self.given.set(converted.markdown.as_ptr() as usize);
        }
        answer
    }
}

struct Extracting {
    answer: Result<Extracted, Failure>,
    seen: RefCell<Vec<(Vec<u8>, bool)>>,
}

impl Extract for Extracting {
    fn extract(&self, pdf: &[u8], layout: bool) -> Result<Extracted, Failure> {
        self.seen.borrow_mut().push((pdf.to_vec(), layout));
        self.answer.clone()
    }
}

fn converting(answer: Result<Converted, OverBound>) -> Converting {
    Converting {
        answer,
        seen: RefCell::default(),
        given: Cell::default(),
    }
}

fn extracting(answer: Result<Extracted, Failure>) -> Extracting {
    Extracting {
        answer,
        seen: RefCell::default(),
    }
}

fn page(markdown: &str) -> Converted {
    Converted {
        markdown: markdown.to_owned(),
        page: Page {
            headings: vec![Heading {
                level: 1,
                text: "Beds".to_owned(),
            }],
            content: Some("# Beds\n".to_owned()),
        },
    }
}

fn program(output: &[u8], version: Option<&str>) -> Extracted {
    Extracted {
        output: output.to_vec(),
        name: "pdftotext".to_owned(),
        version: version.map(str::to_owned),
    }
}

const BOUNDS: ConvertBounds = ConvertBounds {
    size: 5_000,
    depth: 17,
};
const PDF: &[u8] = b"%PDF-1.7\nsoil\n";

fn take(
    name: &str,
    bytes: &[u8],
    columns: bool,
    convert: &Converting,
    extract: &Extracting,
) -> Result<Capture, Reason> {
    from_file(
        of_file(name, bytes),
        bytes,
        columns,
        &BOUNDS,
        convert,
        extract,
    )
}

fn idle() -> (Converting, Extracting) {
    (
        converting(Err(OverBound::Size)),
        extracting(Err(Failure::Signal)),
    )
}

#[test]
fn a_saved_text_file_is_kept_as_it_comes_with_line_feeds() {
    let (convert, extract) = idle();
    let capture = take("notes.txt", b"a\r\nb\rc", false, &convert, &extract).expect("kept");
    assert_eq!(capture.text, "a\nb\nc\n");
    assert_eq!(capture.read_as, ReadAs::Text);
    assert!(capture.external);
    assert_eq!((capture.page, capture.extractor), (None, None));
    assert!(convert.seen.borrow().is_empty() && extract.seen.borrow().is_empty());
}

#[test]
fn a_saved_html_file_goes_through_the_converter_with_the_size_as_its_bound() {
    let converted = page("# Beds\n\nsoil\n");
    let convert = converting(Ok(converted.clone()));
    let extract = extracting(Err(Failure::Signal));
    let capture = take(
        "beds.html",
        b"\xEF\xBB\xBF<h1>Beds</h1>",
        false,
        &convert,
        &extract,
    )
    .expect("kept");
    assert_eq!(
        *convert.seen.borrow(),
        [("<h1>Beds</h1>".to_owned(), BOUNDS)]
    );
    assert_eq!(capture.text, "# Beds\n\nsoil\n");
    assert_eq!(
        capture.text.as_ptr() as usize,
        convert.given.get(),
        "the converter's Markdown is moved into the capture, never copied"
    );
    assert_eq!(capture.read_as, ReadAs::Html);
    assert_eq!(capture.page, Some(converted.page));
    assert!(extract.seen.borrow().is_empty());
    let convert = converting(Ok(page("# Beds\n\nsoil\n")));
    let extract = extracting(Err(Failure::Signal));
    let bytes = b"\x0B<html><body>soil</body></html>";
    let capture = take("page", bytes, false, &convert, &extract).expect("kept");
    assert_eq!(capture.read_as, ReadAs::Html);
    assert_eq!(convert.seen.borrow().len(), 1);
}

#[test]
fn a_saved_pdf_goes_through_the_extractor_with_layout_unless_columns() {
    let convert = converting(Err(OverBound::Size));
    for (columns, version, line, layout) in [
        (false, Some("26.11.0"), "pdftotext 26.11.0 -layout", true),
        (true, Some("26.11.0"), "pdftotext 26.11.0", false),
        (false, None, "pdftotext -layout", true),
        (true, None, "pdftotext", false),
    ] {
        let extract = extracting(Ok(program(b"left\nright\n", version)));
        let capture = take("soil.pdf", PDF, columns, &convert, &extract).expect("kept");
        assert_eq!(*extract.seen.borrow(), [(PDF.to_vec(), layout)]);
        assert_eq!(capture.extractor.as_deref(), Some(line));
        assert_eq!(capture.text, "left\nright\n");
        assert_eq!(capture.read_as, ReadAs::Pdf);
        assert!(capture.external && !capture.columns_ignored);
    }
    assert!(convert.seen.borrow().is_empty());
    let named = Extracted {
        name: "pdf-reader".to_owned(),
        ..program(b"left\n", Some("26.11.0"))
    };
    let extract = extracting(Ok(named));
    let capture = take("soil.pdf", PDF, false, &convert, &extract).expect("kept");
    assert_eq!(
        capture.extractor.as_deref(),
        Some("pdf-reader 26.11.0 -layout")
    );
}

#[test]
fn bytes_that_are_not_utf8_are_refused_at_their_byte() {
    let (convert, extract) = idle();
    assert_eq!(
        take("a.txt", b"ab\xFFc", false, &convert, &extract),
        Err(Reason::NotUtf8(2))
    );
    assert_eq!(
        take("a.html", b"\xEF\xBB\xBFab\xFF", false, &convert, &extract),
        Err(Reason::NotUtf8(5))
    );
    assert!(convert.seen.borrow().is_empty());
    let extract = extracting(Ok(program(b"fine\n", None)));
    let pdf = b"%PDF-\xFF\xFE binary";
    assert!(take("a.pdf", pdf, false, &convert, &extract).is_ok());
    assert_eq!(*extract.seen.borrow(), [(pdf.to_vec(), true)]);
}

#[test]
fn no_text_is_said_in_the_words_of_what_was_read() {
    let (convert, extract) = idle();
    assert_eq!(
        take("a.txt", b" \n\t\r\n", false, &convert, &extract),
        Err(Reason::NoText(ReadAs::Text))
    );
    let convert = converting(Ok(page("\n")));
    assert_eq!(
        take("a.html", b"<p></p>", false, &convert, &extract),
        Err(Reason::NoText(ReadAs::Html))
    );
    let extract = extracting(Ok(program(b"\n  \n", None)));
    assert_eq!(
        take("a.pdf", PDF, false, &convert, &extract),
        Err(Reason::NoText(ReadAs::Pdf))
    );
}

#[test]
fn a_conversion_over_the_bound_is_its_own_refusal() {
    let extract = extracting(Err(Failure::Signal));
    for (refused, reason) in [
        (OverBound::Size, Reason::MarkdownOver),
        (OverBound::Depth, Reason::TooDeep),
    ] {
        let convert = converting(Err(refused));
        assert_eq!(
            take("a.html", b"<p>x</p>", false, &convert, &extract),
            Err(reason)
        );
    }
}

#[test]
fn columns_on_bytes_that_are_no_pdf_is_carried_for_the_warning() {
    let convert = converting(Ok(page("# Beds\n")));
    let extract = extracting(Ok(program(b"x\n", None)));
    for (name, bytes, columns, ignored) in [
        ("a.txt", &b"x"[..], true, true),
        ("a.html", b"<p>x</p>", true, true),
        ("a.pdf", PDF, true, false),
        ("a.txt", b"x", false, false),
    ] {
        let capture = take(name, bytes, columns, &convert, &extract).expect("kept");
        assert_eq!(capture.columns_ignored, ignored, "{name} {columns}");
    }
}

#[test]
fn each_failure_of_the_extractor_is_carried_as_it_came() {
    let convert = converting(Err(OverBound::Size));
    for failure in [
        Failure::NotStarted("no such file or folder".to_owned()),
        Failure::System("broken".to_owned()),
        Failure::OverLimit,
        Failure::TimedOut,
        Failure::Signal,
        Failure::Exited(1),
    ] {
        let extract = extracting(Err(failure.clone()));
        assert_eq!(
            take("a.pdf", PDF, false, &convert, &extract),
            Err(Reason::Program(failure))
        );
    }
}

#[test]
fn a_pdfs_text_that_is_not_utf8_is_refused_as_text_is() {
    let convert = converting(Err(OverBound::Size));
    let extract = extracting(Ok(program(b"ab\xFFc", Some("26.11.0"))));
    assert_eq!(
        take("a.pdf", PDF, false, &convert, &extract),
        Err(Reason::NotUtf8(2))
    );
}

#[test]
fn the_capture_is_bounded_with_its_final_line_feed() {
    let bounds = ConvertBounds {
        size: 1024,
        depth: 128,
    };
    let (convert, extract) = idle();
    let with = format!("{}\n", "x".repeat(1023));
    let without = "x".repeat(1024);
    let kept = from_file(
        ReadAs::Text,
        with.as_bytes(),
        false,
        &bounds,
        &convert,
        &extract,
    )
    .expect("exactly the size");
    assert_eq!(kept.text.len(), 1024);
    assert_eq!(
        from_file(
            ReadAs::Text,
            without.as_bytes(),
            false,
            &bounds,
            &convert,
            &extract
        ),
        Err(Reason::Over)
    );
    for (output, kept) in [(with.as_bytes(), true), (without.as_bytes(), false)] {
        let extract = extracting(Ok(program(output, None)));
        let taken = from_file(ReadAs::Pdf, PDF, false, &bounds, &convert, &extract);
        assert_eq!(taken.is_ok(), kept);
        if !kept {
            assert_eq!(taken, Err(Reason::Over));
        }
    }
    let spaces = " ".repeat(1024);
    assert_eq!(
        from_file(
            ReadAs::Text,
            spaces.as_bytes(),
            false,
            &bounds,
            &convert,
            &extract
        ),
        Err(Reason::Over)
    );
    let extract = extracting(Ok(program(spaces.as_bytes(), None)));
    assert_eq!(
        from_file(ReadAs::Pdf, PDF, false, &bounds, &convert, &extract),
        Err(Reason::Over)
    );
    let longer = "y".repeat(1025);
    assert_eq!(
        from_file(
            ReadAs::Text,
            longer.as_bytes(),
            false,
            &bounds,
            &convert,
            &extract
        ),
        Err(Reason::Over)
    );
}

struct Reading {
    bytes: Vec<u8>,
    fault: Option<Fault>,
    reads: Rc<Cell<usize>>,
}

impl Body for Reading {
    fn read(&mut self) -> Result<Vec<u8>, Fault> {
        self.reads.set(self.reads.get() + 1);
        match &self.fault {
            Some(fault) => Err(fault.clone()),
            None => Ok(self.bytes.clone()),
        }
    }
}

struct Chained {
    script: RefCell<VecDeque<Result<Head, Fault>>>,
    bytes: Vec<u8>,
    body_fault: Option<Fault>,
    reads: Rc<Cell<usize>>,
    seen: Rc<RefCell<Vec<String>>>,
}

struct Asked(Rc<Chained>);

impl Chain for Asked {
    fn ask(&mut self, url: &str) -> Result<(Head, Box<dyn Body>), Fault> {
        self.0.seen.borrow_mut().push(url.to_owned());
        let head = self
            .0
            .script
            .borrow_mut()
            .pop_front()
            .expect("an answer is scripted for each ask")?;
        Ok((
            head,
            Box::new(Reading {
                bytes: self.0.bytes.clone(),
                fault: self.0.body_fault.clone(),
                reads: Rc::clone(&self.0.reads),
            }),
        ))
    }
}

struct Fetching {
    inner: Rc<Chained>,
    reads: Rc<Cell<usize>>,
    seen: Rc<RefCell<Vec<String>>>,
}

impl Fetch for Fetching {
    fn begin(&self, url: &str) -> Box<dyn Chain> {
        self.seen.borrow_mut().push(format!("begin {url}"));
        Box::new(Asked(Rc::clone(&self.inner)))
    }
}

fn chain(answers: Vec<Result<Head, Fault>>, bytes: &[u8], body_fault: Option<Fault>) -> Fetching {
    let reads = Rc::new(Cell::new(0));
    let seen = Rc::new(RefCell::new(Vec::new()));
    Fetching {
        inner: Rc::new(Chained {
            script: RefCell::new(answers.into()),
            bytes: bytes.to_vec(),
            body_fault,
            reads: Rc::clone(&reads),
            seen: Rc::clone(&seen),
        }),
        reads,
        seen,
    }
}

fn fetching(answer: Result<Head, Fault>, bytes: &[u8]) -> Fetching {
    chain(vec![answer], bytes, None)
}

fn answer(status: u16, content_type: Option<&str>, coding: Option<&str>) -> Result<Head, Fault> {
    Ok(Head {
        status,
        locations: Vec::new(),
        content_types: content_type
            .map(|value| value.as_bytes().to_vec())
            .into_iter()
            .collect(),
        codings: coding
            .map(|value| value.as_bytes().to_vec())
            .into_iter()
            .collect(),
    })
}

fn redirect(status: u16, to: &str) -> Result<Head, Fault> {
    let mut head = answer(status, None, None)?;
    head.locations.push(to.as_bytes().to_vec());
    Ok(head)
}

const MOMENT: Duration = Duration::from_secs(1_796_342_400);

fn fetched_by(
    fetch: &Fetching,
    redirects: u8,
    convert: &Converting,
    extract: &Extracting,
) -> Result<bilbo_pages::capture::Fetched, Reason> {
    let clock = || SystemTime::UNIX_EPOCH + MOMENT;
    from_url(
        "https://Example.org/articles/page?x=1",
        false,
        &BOUNDS,
        &Ports {
            fetch,
            convert,
            extract,
            clock: &clock,
            redirects,
            told: &|_| {},
        },
    )
}

fn fetched(
    fetch: &Fetching,
    convert: &Converting,
    extract: &Extracting,
) -> Result<bilbo_pages::capture::Fetched, Reason> {
    fetched_by(fetch, 10, convert, extract)
}

#[test]
fn a_fetched_page_is_not_external_and_keeps_the_url_as_typed() {
    let fetch = chain(
        vec![
            redirect(301, "https://example.org/b"),
            answer(200, Some("text/html"), None),
        ],
        b"<h1>Beds</h1>",
        None,
    );
    let convert = converting(Ok(page("# Beds\n\nsoil\n")));
    let extract = extracting(Err(Failure::Signal));
    let got = fetched(&fetch, &convert, &extract).expect("kept");
    assert!(!got.capture.external);
    assert_eq!(got.capture.text, "# Beds\n\nsoil\n");
    assert_eq!(got.redirected.as_deref(), Some("https://example.org/b"));
    assert_eq!(got.at, SystemTime::UNIX_EPOCH + MOMENT);
    assert_eq!(
        *fetch.seen.borrow(),
        [
            "begin https://Example.org/articles/page?x=1",
            "https://Example.org/articles/page?x=1",
            "https://example.org/b"
        ]
    );
    assert_eq!(
        *convert.seen.borrow(),
        [("<h1>Beds</h1>".to_owned(), BOUNDS)]
    );
}

#[test]
fn each_fault_of_the_fetch_is_its_reason() {
    let convert = converting(Err(OverBound::Size));
    let extract = extracting(Err(Failure::Signal));
    for fault in [
        Fault::NotAUrl,
        Fault::HostNotFound,
        Fault::Secure("unknown issuer".to_owned()),
        Fault::Connection(Some("refused".to_owned())),
        Fault::Connection(None),
        Fault::TooManyRedirects(10),
        Fault::Timeout,
        Fault::BrokeOff("eof".to_owned()),
        Fault::Request,
    ] {
        let fetch = fetching(Err(fault.clone()), b"");
        assert_eq!(
            fetched(&fetch, &convert, &extract).map(|_| ()),
            Err(Reason::Fault(fault.clone()))
        );
        assert_eq!(fetch.reads.get(), 0);
        let fetch = chain(
            vec![answer(200, Some("text/html"), None)],
            b"",
            Some(fault.clone()),
        );
        assert_eq!(
            fetched(&fetch, &convert, &extract).map(|_| ()),
            Err(Reason::Fault(fault))
        );
        assert_eq!(fetch.reads.get(), 1);
    }
    let fetch = fetching(answer(404, Some("text/html"), None), b"gone");
    assert_eq!(
        fetched(&fetch, &convert, &extract).map(|_| ()),
        Err(Reason::Status(404))
    );
    assert_eq!(fetch.reads.get(), 0);
}

#[test]
fn an_answer_is_judged_in_the_order_of_its_phases() {
    let convert = converting(Ok(page("# Beds\n")));
    let extract = extracting(Ok(program(b"left\n", None)));
    let big = vec![b'a'; 6000];
    let fetch = fetching(answer(200, Some("image/png"), Some("gzip")), &big);
    assert_eq!(
        fetched(&fetch, &convert, &extract).map(|_| ()),
        Err(Reason::Coding("gzip".to_owned()))
    );
    assert_eq!(fetch.reads.get(), 0);
    let fetch = fetching(answer(200, Some("image/png"), None), &big);
    assert_eq!(
        fetched(&fetch, &convert, &extract).map(|_| ()),
        Err(Reason::Media("image/png".to_owned()))
    );
    assert_eq!(fetch.reads.get(), 0);
    let fetch = chain(
        vec![answer(200, Some("text/html"), None)],
        &big,
        Some(Fault::Over),
    );
    assert_eq!(
        fetched(&fetch, &convert, &extract).map(|_| ()),
        Err(Reason::Over)
    );
    assert_eq!(fetch.reads.get(), 1);
    let fetch = fetching(answer(200, None, None), b"%PDF-1.7\nsoil\n");
    let got = fetched(&fetch, &convert, &extract).expect("a PDF");
    assert_eq!(got.capture.read_as, ReadAs::Pdf);
    assert_eq!(fetch.reads.get(), 1);
    let fetch = fetching(
        answer(200, Some("application/octet-stream"), None),
        b"plain\n",
    );
    let got = fetched(&fetch, &convert, &extract).expect("text");
    assert_eq!(got.capture.read_as, ReadAs::Text);
}

#[test]
fn a_fetched_bodys_size_is_the_fetchs_alone_to_judge() {
    let small = ConvertBounds {
        size: 1_024,
        depth: 17,
    };
    let convert = converting(Ok(page("# Beds\n")));
    let extract = extracting(Ok(program(b"left\n", None)));
    let mut pdf = b"%PDF-1.7\n".to_vec();
    pdf.resize(2_048, b'x');
    let clock = || SystemTime::UNIX_EPOCH + MOMENT;
    let ports = |fetch: &Fetching| {
        from_url(
            "https://Example.org/articles/page?x=1",
            false,
            &small,
            &Ports {
                fetch,
                convert: &convert,
                extract: &extract,
                clock: &clock,
                redirects: 10,
                told: &|_| {},
            },
        )
    };
    let fetch = fetching(answer(200, Some("application/pdf"), None), &pdf);
    let got = ports(&fetch).expect("a capture");
    assert_eq!(got.capture.read_as, ReadAs::Pdf);
    assert_eq!(extract.seen.borrow().len(), 1);
    let fetch = chain(
        vec![answer(200, Some("application/pdf"), None)],
        &pdf,
        Some(Fault::Over),
    );
    assert_eq!(ports(&fetch).map(|_| ()), Err(Reason::Over));
}

#[test]
fn a_chain_of_redirects_is_walked_one_ask_at_a_time() {
    let convert = converting(Ok(page("# Beds\n")));
    let extract = extracting(Err(Failure::Signal));
    let asked = |fetch: &Fetching| fetch.seen.borrow()[1..].to_vec();

    let fetch = chain(
        vec![
            redirect(301, "/archive/2024/list"),
            redirect(302, "next?y=1#part"),
            answer(200, Some("text/html"), None),
        ],
        b"<h1>Beds</h1>",
        None,
    );
    let got = fetched(&fetch, &convert, &extract).expect("the page");
    assert_eq!(
        asked(&fetch),
        [
            "https://Example.org/articles/page?x=1",
            "https://Example.org/archive/2024/list",
            "https://Example.org/archive/2024/next?y=1"
        ]
    );
    assert_eq!(fetch.reads.get(), 1);
    assert_eq!(
        got.redirected.as_deref(),
        Some("https://Example.org/archive/2024/next?y=1")
    );

    let fetch = chain(
        vec![
            redirect(302, "?edition=2"),
            answer(200, Some("text/html"), None),
        ],
        b"x",
        None,
    );
    fetched(&fetch, &convert, &extract).expect("the page");
    assert_eq!(
        asked(&fetch),
        [
            "https://Example.org/articles/page?x=1",
            "https://Example.org/articles/page?edition=2"
        ]
    );

    let fetch = fetching(answer(300, None, None), b"");
    assert_eq!(
        fetched(&fetch, &convert, &extract).map(|_| ()),
        Err(Reason::Status(300))
    );

    let hops = || {
        vec![
            redirect(302, "/b"),
            redirect(302, "/c"),
            redirect(302, "/d"),
            answer(200, Some("text/html"), None),
        ]
    };
    assert_eq!(
        fetched_by(&chain(hops(), b"x", None), 2, &convert, &extract).map(|_| ()),
        Err(Reason::Fault(Fault::TooManyRedirects(2)))
    );
    let none = chain(hops(), b"x", None);
    assert_eq!(
        fetched_by(&none, 0, &convert, &extract).map(|_| ()),
        Err(Reason::Status(302))
    );
    assert_eq!(asked(&none).len(), 1);

    let fetch = chain(
        vec![
            redirect(302, "https://me:secret@example.org/x"),
            answer(200, Some("text/html"), None),
        ],
        b"x",
        None,
    );
    assert_eq!(
        fetched(&fetch, &convert, &extract).map(|_| ()),
        Err(Reason::Redirect(Target::UserInfo))
    );
    assert_eq!(asked(&fetch).len(), 1);
    assert_eq!(fetch.reads.get(), 0);

    let mut twice = redirect(302, "/b").expect("a head");
    twice.locations.push(b"/c".to_vec());
    let fetch = chain(vec![Ok(twice)], b"", None);
    assert_eq!(
        fetched(&fetch, &convert, &extract).map(|_| ()),
        Err(Reason::Redirect(Target::Unreadable(302)))
    );
    let fetch = chain(vec![redirect(302, "/b"), Err(Fault::NotAUrl)], b"", None);
    assert_eq!(
        fetched(&fetch, &convert, &extract).map(|_| ()),
        Err(Reason::Redirect(Target::Unfetchable))
    );
}
