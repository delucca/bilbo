use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use bilbo_pages::fetch::{Ended, Fault, Fetch, Head, Target, Unfit, judge, walk};
use bilbo_pages::keys::FetchBounds;
use bilbo_pages::ureq::Ureq;
use bilbo_provider::{Provider, Reply};

const ACCEPT: &str = "text/html, application/xhtml+xml, text/markdown;q=0.9, text/plain;q=0.8, application/pdf;q=0.8, */*;q=0.1";

fn fetcher(size: u64, wait: Duration) -> Ureq {
    Ureq::new(
        FetchBounds {
            size,
            timeout: wait,
        },
        "9.9.9",
    )
}

fn plain() -> Ureq {
    fetcher(1024, Duration::from_secs(10))
}

fn html(body: &str) -> Reply {
    Reply::answer(200, body).with_header("content-type", "text/html")
}

fn ask(fetch: &Ureq, url: &str) -> Result<(Head, Box<dyn bilbo_pages::fetch::Body>), Fault> {
    fetch.begin(url).ask(url)
}

fn body_of(url: &str) -> (Head, Vec<u8>) {
    let (head, mut body) = ask(&plain(), url).expect("an answer");
    let bytes = body.read().expect("a body");
    (head, bytes)
}

#[test]
fn a_page_comes_back_with_its_status_its_type_and_its_body() {
    let provider = Provider::start(vec![html("hello")]);
    let url = format!("{}/garden/beds", provider.url());
    let (head, bytes) = body_of(&url);
    assert_eq!(head.status, 200);
    assert_eq!(head.content_types, [b"text/html".to_vec()]);
    assert!(head.codings.is_empty() && head.locations.is_empty());
    assert_eq!(bytes, b"hello");
    let seen = provider.requests();
    assert_eq!(seen.len(), 1);
    assert_eq!(
        (seen[0].method.as_str(), seen[0].path.as_str()),
        ("GET", "/garden/beds")
    );
}

#[test]
fn a_fetch_sends_host_accept_accept_encoding_and_user_agent_and_no_other_header() {
    let provider = Provider::start(vec![
        Reply::answer(302, "").with_header("location", "/b"),
        html("x"),
    ]);
    let fetch = plain();
    let url = format!("{}/a", provider.url());
    walk(&fetch, &url, 10).unwrap_or_else(|_| panic!("a chain"));
    let seen = provider.requests();
    assert_eq!(seen.len(), 2);
    for request in &seen {
        let mut names: Vec<String> = request
            .headers
            .iter()
            .map(|(name, _)| name.to_ascii_lowercase())
            .collect();
        names.sort();
        assert_eq!(names, ["accept", "accept-encoding", "host", "user-agent"]);
        assert_eq!(request.header("accept"), [ACCEPT]);
        assert_eq!(request.header("accept-encoding"), ["identity"]);
        assert_eq!(request.header("user-agent"), ["bilbo/9.9.9"]);
    }
}

#[test]
fn redirects_are_followed_to_the_last_answer_and_carried() {
    let provider = Provider::start(vec![
        Reply::answer(301, "").with_header("location", "/b"),
        Reply::answer(302, "").with_header("location", "/c"),
        html("there"),
    ]);
    let walked =
        walk(&plain(), &format!("{}/a", provider.url()), 10).unwrap_or_else(|_| panic!("a chain"));
    let mut body = walked.body;
    assert_eq!(body.read().expect("a body"), b"there");
    assert_eq!(walked.redirected, Some(format!("{}/c", provider.url())));
    let paths: Vec<String> = provider
        .requests()
        .into_iter()
        .map(|request| request.path)
        .collect();
    assert_eq!(paths, ["/a", "/b", "/c"]);

    let (held, release) = Reply::head_then_held(302, "never read");
    let provider = Provider::start(vec![held.with_header("location", "/b"), html("page")]);
    let walked =
        walk(&plain(), &format!("{}/a", provider.url()), 10).unwrap_or_else(|_| panic!("a chain"));
    let mut body = walked.body;
    assert_eq!(body.read().expect("a body"), b"page");
    release.release();
}

#[test]
fn the_number_of_redirects_passes_one_more_is_too_many_and_with_none_a_redirect_is_the_answer() {
    let hop = |to: &str| Reply::answer(301, "").with_header("location", to);
    let provider = Provider::start(vec![hop("/b"), hop("/c"), html("end")]);
    let two = fetcher(1024, Duration::from_secs(10));
    let walked =
        walk(&two, &format!("{}/a", provider.url()), 2).unwrap_or_else(|_| panic!("two hops"));
    assert_eq!(walked.head.status, 200);

    let provider = Provider::start(vec![hop("/b"), hop("/c"), hop("/d"), html("end")]);
    let refused = walk(&two, &format!("{}/a", provider.url()), 2);
    assert!(matches!(
        refused,
        Err(Ended::Fault(Fault::TooManyRedirects(2)))
    ));

    let provider = Provider::start(vec![hop("/b")]);
    let none = fetcher(1024, Duration::from_secs(10));
    let walked =
        walk(&none, &format!("{}/a", provider.url()), 0).unwrap_or_else(|_| panic!("the answer"));
    assert_eq!(walked.head.status, 301);
    assert_eq!(provider.requests().len(), 1);

    let provider = Provider::start(vec![hop("//me:secret@example.org/x")]);
    let refused = walk(&plain(), &format!("{}/a", provider.url()), 10);
    assert!(matches!(refused, Err(Ended::Redirect(Target::UserInfo))));
    assert_eq!(provider.requests().len(), 1);
}

#[test]
fn a_head_bilbo_refuses_is_refused_with_its_body_unread() {
    for (status, headers, check) in [
        (404, vec![("content-type", "text/html")], 0),
        (
            200,
            vec![("content-type", "text/html"), ("content-encoding", "gzip")],
            1,
        ),
        (200, vec![("content-type", "image/png")], 2),
        (
            200,
            vec![
                ("content-encoding", "identity"),
                ("content-encoding", "gzip"),
            ],
            1,
        ),
        (200, vec![("content-type", "image/png; x=\u{e9}")], 2),
    ] {
        let (reply, release) = Reply::head_then_held(status, "never read");
        let mut reply = reply;
        for (name, value) in headers {
            reply = reply.with_header(name, value);
        }
        let provider = Provider::start(vec![reply]);
        let (head, body) = ask(&plain(), &provider.url()).expect("a head");
        match (check, judge(&head)) {
            (0, verdict) => assert_eq!(verdict, Err(Unfit::Status(404))),
            (1, verdict) => assert_eq!(verdict, Err(Unfit::Coding("gzip".to_owned()))),
            (_, verdict) => assert_eq!(verdict, Err(Unfit::Media("image/png".to_owned()))),
        }
        drop(body);
        release.release();
    }
}

#[test]
fn a_body_of_the_size_passes_and_one_byte_more_is_too_large() {
    let exact = "a".repeat(1024);
    let provider = Provider::start(vec![html(&exact), html(&format!("{exact}b"))]);
    let fetch = plain();
    let (_, mut body) = ask(&fetch, &provider.url()).expect("a head");
    assert_eq!(body.read().expect("the body").len(), 1024);
    let (_, mut body) = ask(&fetch, &provider.url()).expect("a head");
    assert_eq!(body.read(), Err(Fault::Over));
    let provider = Provider::start(vec![html(&"b".repeat(2048))]);
    let (_, mut body) = ask(&fetch, &provider.url()).expect("a head");
    assert_eq!(body.read(), Err(Fault::Over));
}

#[test]
fn a_server_that_stalls_runs_out_the_wait() {
    let provider = Provider::start(vec![Reply::Stall]);
    let short = fetcher(1024, Duration::from_millis(500));
    assert!(matches!(ask(&short, &provider.url()), Err(Fault::Timeout)));
    drop(provider);

    let wait = fetcher(1024, Duration::from_millis(500));
    let mut ended = false;
    for _ in 0..40 {
        let (reply, release) = Reply::head_then_held(200, "held");
        let provider = Provider::start(vec![reply.with_header("content-type", "text/html")]);
        let mut chain = wait.begin(&provider.url());
        match chain.ask(&provider.url()) {
            Ok((_, mut body)) => {
                assert_eq!(body.read(), Err(Fault::Timeout));
                ended = true;
            }
            Err(Fault::Timeout) => {}
            Err(other) => panic!("not a head and not the wait: {other:?}"),
        }
        release.release();
        drop(provider);
        if ended {
            break;
        }
    }
    assert!(ended, "no head came within the wait in forty tries");

    let wait = fetcher(1024, Duration::from_secs(1));
    let mut both = false;
    for _ in 0..40 {
        let provider = Provider::start_with(|own| {
            vec![
                Reply::answer(302, "").with_header("location", &format!("{own}/b")),
                Reply::Stall,
            ]
        });
        let result = walk(&wait, &format!("{}/a", provider.url()), 10);
        assert!(matches!(result, Err(Ended::Fault(Fault::Timeout))));
        if provider.requests().len() == 2 {
            both = true;
            break;
        }
    }
    assert!(both, "no try saw both requests in forty tries");
}

#[test]
fn a_body_cut_short_broke_off_and_one_over_the_size_is_too_large_though_it_broke_off() {
    let provider = Provider::start(vec![
        Reply::short(200, 100, b"short").with_header("content-type", "text/html"),
        Reply::short(200, 4096, &[b'a'; 2048]).with_header("content-type", "text/html"),
    ]);
    let (_, mut body) = ask(&plain(), &provider.url()).expect("a head");
    assert!(matches!(body.read(), Err(Fault::BrokeOff(_))));
    let (_, mut body) = ask(&plain(), &provider.url()).expect("a head");
    assert_eq!(body.read(), Err(Fault::Over));
}

#[test]
fn a_handshake_that_fails_is_the_secure_connections_failure() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port of this machine");
    let port = listener.local_addr().expect("an address").port();
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buffer = [0u8; 512];
                let _ = stream.read(&mut buffer);
                let _ = stream.write_all(b"this is plain text, not a handshake\r\n");
            }
        }
    });
    let fetch = fetcher(1024, Duration::from_secs(10));
    let typed = format!("https://127.0.0.1:{port}/");
    match ask(&fetch, &typed) {
        Err(Fault::Secure(words)) => assert!(!words.is_empty()),
        Err(other) => panic!("not the secure connection's failure: {other:?}"),
        Ok(_) => panic!("a handshake that cannot have worked"),
    }
    let provider = Provider::start(vec![Reply::answer(302, "").with_header("location", &typed)]);
    match walk(&fetch, &format!("{}/a", provider.url()), 10) {
        Err(Ended::Fault(Fault::Secure(words))) => assert!(!words.is_empty()),
        Err(_) => panic!("not the secure connection's failure"),
        Ok(_) => panic!("a handshake that cannot have worked"),
    }
    server.join().expect("the listener ends");
}
