use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use bilbo_provider::{Provider, Reply};

fn connect(provider: &Provider) -> TcpStream {
    TcpStream::connect(provider.url().trim_start_matches("http://")).expect("a socket")
}

fn send(provider: &Provider, request: &str) -> String {
    let mut stream = connect(provider);
    stream.write_all(request.as_bytes()).expect("a socket");
    let mut text = String::new();
    stream.read_to_string(&mut text).expect("a socket");
    text
}

#[test]
fn a_head_is_sent_and_its_body_held_until_released() {
    let (reply, release) = Reply::head_then_held(404, "late");
    let provider = Provider::start(vec![reply.with_header("content-type", "text/html")]);
    let mut stream = connect(&provider);
    stream
        .write_all(b"GET / HTTP/1.1\r\nhost: h\r\n\r\n")
        .expect("a socket");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a socket");
    let mut seen = Vec::new();
    let mut byte = [0u8; 1];
    while !seen.ends_with(b"\r\n\r\n") {
        assert_eq!(stream.read(&mut byte).expect("a socket"), 1);
        seen.push(byte[0]);
    }
    stream
        .set_read_timeout(Some(Duration::from_millis(300)))
        .expect("a socket");
    let head = String::from_utf8(seen).expect("a socket");
    assert!(head.starts_with("HTTP/1.1 404 Not Found\r\n"), "{head}");
    assert!(head.contains("content-type: text/html\r\n"), "{head}");
    assert!(head.contains("content-length: 4\r\n"), "{head}");
    assert!(stream.read(&mut byte).is_err(), "the body was held");
    release.release();
    stream.set_read_timeout(None).expect("a socket");
    let mut rest = String::new();
    stream.read_to_string(&mut rest).expect("a socket");
    assert_eq!(rest, "late");
}

#[test]
fn a_declared_length_is_followed_by_fewer_bytes_and_the_end() {
    for (status, reason) in [
        (200, "OK"),
        (301, "Status"),
        (302, "Found"),
        (404, "Not Found"),
        (500, "Internal Server Error"),
        (418, "Status"),
    ] {
        let provider = Provider::start(vec![Reply::answer(status, "x")]);
        let text = send(&provider, "GET / HTTP/1.1\r\nhost: h\r\n\r\n");
        assert_eq!(
            text,
            format!(
                "HTTP/1.1 {status} {reason}\r\ncontent-length: 1\r\nconnection: close\r\n\r\nx"
            )
        );
    }
    let provider = Provider::start(vec![Reply::short(200, 100, b"short")]);
    let text = send(&provider, "GET / HTTP/1.1\r\nhost: h\r\n\r\n");
    assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "{text}");
    assert!(text.contains("content-length: 100\r\n"), "{text}");
    assert!(text.ends_with("\r\n\r\nshort"), "{text}");
}

#[test]
fn it_stands_for_a_proxy_in_both_forms() {
    let provider = Provider::start(vec![
        Reply::answer(200, "absolute"),
        Reply::answer(200, "tunnelled"),
    ]);
    let text = send(
        &provider,
        "GET http://example.org/a?b=1 HTTP/1.1\r\nhost: example.org\r\n\r\n",
    );
    assert!(text.ends_with("\r\n\r\nabsolute"), "{text}");
    let mut stream = connect(&provider);
    stream
        .write_all(b"CONNECT example.org:443 HTTP/1.1\r\nhost: example.org:443\r\n\r\n")
        .expect("a socket");
    let mut established = Vec::new();
    let mut byte = [0u8; 1];
    while !established.ends_with(b"\r\n\r\n") {
        assert_eq!(stream.read(&mut byte).expect("a socket"), 1);
        established.push(byte[0]);
    }
    assert!(
        String::from_utf8(established)
            .expect("a socket")
            .starts_with("HTTP/1.1 200 Connection established\r\n")
    );
    stream
        .write_all(b"GET /inside HTTP/1.1\r\nhost: example.org\r\n\r\n")
        .expect("a socket");
    let mut rest = String::new();
    stream.read_to_string(&mut rest).expect("a socket");
    assert!(rest.ends_with("\r\n\r\ntunnelled"), "{rest}");
    let seen = provider.requests();
    let targets: Vec<(&str, &str)> = seen
        .iter()
        .map(|request| (request.method.as_str(), request.path.as_str()))
        .collect();
    assert_eq!(
        targets,
        [
            ("GET", "http://example.org/a?b=1"),
            ("CONNECT", "example.org:443"),
            ("GET", "/inside"),
        ]
    );
}
