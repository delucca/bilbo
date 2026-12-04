use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

use super::scratch::{Scratch, closed};

const STAND_IN: &str = include_str!("../../../libs/pages/rust/fixtures/programs/stand-in.sh");
const PDF: &[u8] = b"%PDF-1.7\nnothing a reader would use\n";
const ORIGIN: &str = "https://example.org/papers/soil.pdf";

fn program(scratch: &Scratch) -> PathBuf {
    let folder = scratch.dir.join("bin");
    fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join("pdftotext");
    fs::write(&path, STAND_IN).expect("the stand-in");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("a mode");
    path
}

fn beside(program: &std::path::Path, word: &str) -> PathBuf {
    let mut name = program.as_os_str().to_owned();
    name.push(format!(".{word}"));
    PathBuf::from(name)
}

fn configured(scratch: &Scratch, program: &std::path::Path, more: &str) {
    scratch.config(&closed(&format!(
        "pages.pdf.program = \"{}\"\n{more}",
        program.display()
    )));
}

fn saved(scratch: &Scratch) -> String {
    let path = scratch.dir.join("saved.pdf");
    fs::write(&path, PDF).expect("a saved file");
    path.to_str().expect("UTF-8").to_owned()
}

fn kept_as(stderr: &str, origin: &str) -> String {
    let lead = format!("bilbo: kept {origin} as ");
    stderr
        .lines()
        .find_map(|line| line.strip_prefix(&lead).map(str::to_owned))
        .unwrap_or_else(|| panic!("no line says the keep of {origin}: {stderr}"))
}

fn id_of(stderr: &str) -> String {
    stderr
        .lines()
        .find_map(|line| line.split_once(" as ").map(|(_, id)| id.to_owned()))
        .expect("a kept line")
}

#[test]
fn a_saved_pdf_is_read_by_the_program_the_key_names() {
    let scratch = Scratch::new("pages_pdf");
    configured(&scratch, &program(&scratch), "");
    let file = saved(&scratch);
    let layout = scratch.run(&[
        "remember",
        &file,
        "--origin",
        ORIGIN,
        "--title",
        "Soil in raised beds",
    ]);
    assert_eq!(layout.code, 0, "{}", layout.stderr);
    let id = id_of(&layout.stderr);
    let read = scratch.run(&["read", &format!("{id}#r1-12")]);
    assert_eq!(read.code, 0, "{}", read.stderr);
    for line in [
        "capture: external\n",
        "extractor: pdftotext 26.11.0 -layout\n",
        "# Soil in raised beds\n",
        "left one      right one\nleft two      right two\n",
    ] {
        assert!(read.stdout.contains(line), "{line:?} in {}", read.stdout);
    }

    let other = "https://example.org/papers/columns.pdf";
    let columns = scratch.run(&[
        "remember",
        &file,
        "--origin",
        other,
        "--title",
        "Soil in raised beds",
        "--columns",
    ]);
    assert_eq!(columns.code, 0, "{}", columns.stderr);
    let id = id_of(&columns.stderr);
    let read = scratch.run(&["read", &format!("{id}#r1-14")]);
    assert!(
        read.stdout.contains("extractor: pdftotext 26.11.0\n"),
        "{}",
        read.stdout
    );
    assert!(!read.stdout.contains("-layout"), "{}", read.stdout);
    assert!(
        read.stdout
            .contains("left one\nleft two\nright one\nright two\n"),
        "{}",
        read.stdout
    );
}

#[test]
fn a_pdf_whose_program_is_missing_fails_or_outlasts_its_wait_keeps_nothing() {
    let scratch = Scratch::new("pages_pdf_fails");
    let file = saved(&scratch);
    let prefix = format!("bilbo: cannot read {ORIGIN}: it is a PDF and pdftotext ");
    let missing = scratch.dir.join("nothing/pdftotext");
    configured(&scratch, &missing, "");
    let run = scratch.run(&["remember", &file, "--origin", ORIGIN]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stdout, "");
    let line = run.stderr.trim_end();
    assert!(
        line.starts_with(&format!("{prefix}could not be started: "))
            && line.ends_with("; pages.pdf.program names the program"),
        "{line}"
    );

    let stand_in = program(&scratch);
    configured(&scratch, &stand_in, "");
    fs::write(beside(&stand_in, "mode"), "fails\n").expect("a mode");
    let run = scratch.run(&["remember", &file, "--origin", ORIGIN]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, format!("{prefix}exited with code 1\n"));

    configured(&scratch, &stand_in, "pages.timeout = \"1s\"\n");
    fs::write(beside(&stand_in, "mode"), "waits\n").expect("a mode");
    for word in ["never", "held"] {
        let made = Command::new("mkfifo")
            .arg(beside(&stand_in, word))
            .status()
            .expect("mkfifo");
        assert!(made.success());
    }
    let run = scratch.run(&["remember", &file, "--origin", ORIGIN]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, format!("{prefix}did not finish within 1s\n"));
    assert!(!scratch.dir.join("store").exists());
}

fn record(scratch: &Scratch, capture: &str) -> String {
    let path = std::path::Path::new(capture.trim()).with_extension("look");
    assert!(path.starts_with(scratch.dir.join("state/bilbo/.looks")));
    fs::read_to_string(path).expect("the record")
}

fn capture_line(stdout: &str) -> &str {
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("capture: "))
        .expect("a capture line")
}

#[test]
fn a_look_of_a_saved_pdf_advises_columns_and_holds_the_programs_line() {
    let scratch = Scratch::new("pages_look_pdf");
    configured(&scratch, &program(&scratch), "");
    let file = saved(&scratch);
    let laid = scratch.run(&["remember", &file, "--origin", ORIGIN, "--look"]);
    assert_eq!(laid.code, 0, "{}", laid.stderr);
    assert_eq!(
        laid.stderr,
        "bilbo: columns suspect: a gap of 4 spaces or more inside 2 of 2 lines; --columns reads a PDF column after column\n"
    );
    assert!(laid.stdout.contains("read as: pdf\n"), "{}", laid.stdout);
    let held = record(&scratch, capture_line(&laid.stdout));
    assert!(
        held.contains("extractor: pdftotext 26.11.0 -layout\n"),
        "{held}"
    );

    let columns = scratch.run(&["remember", &file, "--origin", ORIGIN, "--look", "--columns"]);
    assert_eq!(columns.code, 0, "{}", columns.stderr);
    assert_eq!(columns.stderr, "");
    let held = record(&scratch, capture_line(&columns.stdout));
    assert!(held.contains("extractor: pdftotext 26.11.0\n"), "{held}");
    assert!(!held.contains("-layout"), "{held}");
}

fn page() -> bilbo_provider::Reply {
    bilbo_provider::Reply::answer(200, MAIN_HTML).with_header("content-type", "text/html")
}

const MAIN_HTML: &str = include_str!("../../../libs/pages/rust/fixtures/pages/main.html");

#[test]
fn the_route_is_chosen_for_the_url_as_typed() {
    let proxy = bilbo_provider::Provider::start(vec![]);
    let proxy_url = proxy.url();
    let proxied = [
        ("HTTP_PROXY", proxy_url.as_str()),
        ("HTTPS_PROXY", proxy_url.as_str()),
        ("ALL_PROXY", proxy_url.as_str()),
        ("NO_PROXY", ""),
        ("no_proxy", ""),
    ];
    let scratch = Scratch::new("pages_route");
    let origin = bilbo_provider::Provider::start_with(|own| {
        let by_name = format!("{}/b", own.replace("127.0.0.1", "localhost"));
        vec![
            bilbo_provider::Reply::answer(302, "").with_header("location", &by_name),
            page(),
        ]
    });
    let url = format!("{}/a", origin.url());
    let run = scratch.run_with(&["remember", &url], &proxied);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let targets: Vec<String> = origin
        .requests()
        .into_iter()
        .map(|request| request.path)
        .collect();
    assert_eq!(targets, ["/a", "/b"]);
    assert!(proxy.requests().is_empty());
    assert!(
        run.stderr.contains(&format!("kept {url} as ")),
        "{}",
        run.stderr
    );
    drop(origin);

    let origin = bilbo_provider::Provider::start(vec![]);
    let proxy = {
        let origin_url = origin.url();
        bilbo_provider::Provider::start(vec![
            bilbo_provider::Reply::answer(302, "")
                .with_header("location", &format!("{origin_url}/b")),
            page(),
        ])
    };
    let proxy_url = proxy.url();
    let proxied = [
        ("HTTP_PROXY", proxy_url.as_str()),
        ("HTTPS_PROXY", proxy_url.as_str()),
        ("ALL_PROXY", proxy_url.as_str()),
        ("NO_PROXY", ""),
        ("no_proxy", ""),
    ];
    let named = "http://pages.invalid/a";
    let again = Scratch::new("pages_route_named");
    let run = again.run_with(&["remember", named], &proxied);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let seen = proxy.requests();
    let origin_host = origin.url().replace("http://", "");
    let bare = |host: &str| host.trim_end_matches(":80").to_owned();
    let mut tunnel: Option<String> = None;
    let mut got: Vec<(String, String, String)> = Vec::new();
    for request in &seen {
        if request.method == "CONNECT" {
            tunnel = Some(bare(&request.path));
            continue;
        }
        let (host, path) = match request.path.strip_prefix("http://") {
            Some(rest) => {
                let (host, path) = rest.split_once('/').expect("a path");
                (bare(host), format!("/{path}"))
            }
            None => (tunnel.clone().expect("a tunnel"), request.path.clone()),
        };
        let named = request.header("host");
        got.push((host, path, bare(named.first().copied().unwrap_or_default())));
    }
    assert_eq!(
        got,
        [
            (
                "pages.invalid".to_owned(),
                "/a".to_owned(),
                "pages.invalid".to_owned()
            ),
            (origin_host.clone(), "/b".to_owned(), origin_host.clone()),
        ]
    );
    assert!(origin.requests().is_empty());
    assert!(
        run.stderr.contains(&format!("kept {named} as ")),
        "{}",
        run.stderr
    );
}

#[test]
fn a_proxy_bilbo_cannot_use_ends_the_fetch_before_anything_is_asked() {
    let scratch = Scratch::new("pages_socks");
    let origin = bilbo_provider::Provider::start(vec![page(), page()]);
    let proxy = bilbo_provider::Provider::start(vec![]);
    let url = format!("{}/a", origin.url().replace("127.0.0.1", "localhost"));
    let socks = proxy.url().replace("http://", "socks5://");
    let line = format!(
        "bilbo: cannot fetch {url}: the environment names a proxy that is neither http nor https, and bilbo uses no other\n"
    );
    let empty = [("NO_PROXY", ""), ("no_proxy", "")];
    let mut variables = vec![("ALL_PROXY", socks.as_str())];
    variables.extend(empty);
    let run = scratch.run_with(&["remember", &url], &variables);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stderr, line);
    assert_eq!(run.stdout, "");
    assert!(origin.requests().is_empty() && proxy.requests().is_empty());

    let http = proxy.url();
    let mut variables = vec![("ALL_PROXY", socks.as_str()), ("HTTP_PROXY", http.as_str())];
    variables.extend(empty);
    let run = scratch.run_with(&["remember", &url], &variables);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stderr, line);
    assert_eq!(run.stdout, "");
    assert!(origin.requests().is_empty() && proxy.requests().is_empty());

    let variables = [
        ("ALL_PROXY", socks.as_str()),
        ("NO_PROXY", "localhost"),
        ("no_proxy", "localhost"),
    ];
    let run = scratch.run_with(&["remember", &url], &variables);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(origin.requests().len(), 1);
    assert!(proxy.requests().is_empty());
}

#[test]
fn a_pdf_from_a_url_is_read_by_the_program() {
    let scratch = Scratch::new("pages_url_pdf");
    configured(&scratch, &program(&scratch), "");
    let provider = bilbo_provider::Provider::start(vec![
        bilbo_provider::Reply::answer(200, "%PDF-1.7\nnothing a reader would use\n")
            .with_header("content-type", "application/pdf"),
    ]);
    let url = format!("{}/papers/soil.pdf", provider.url());
    let run = scratch.run(&["remember", &url, "--tag", "soil"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let id = id_of(&run.stderr);
    let read = scratch.run(&["read", &format!("{id}#r1-11")]);
    assert_eq!(read.code, 0, "{}", read.stderr);
    assert!(
        read.stdout
            .contains("extractor: pdftotext 26.11.0 -layout\n"),
        "{}",
        read.stdout
    );
    assert!(!read.stdout.contains("capture:"), "{}", read.stdout);
}

#[test]
fn a_page_is_looked_at_trimmed_and_kept() {
    let scratch = Scratch::new("pages_trimmed");
    scratch.config(&closed(""));
    let provider = bilbo_provider::Provider::start(vec![page()]);
    let url = format!("{}/manifest", provider.url());
    let looked = scratch.run(&["remember", &url, "--look"]);
    assert_eq!(looked.code, 0, "{}", looked.stderr);
    let capture = capture_line(&looked.stdout).to_owned();
    assert!(
        looked.stdout.contains("lines: 14-19 of 21\n"),
        "{}",
        looked.stdout
    );
    let kept = scratch.run(&["remember", &capture, "--lines", "14-19", "--tag", "garden"]);
    assert_eq!(kept.code, 0, "{}", kept.stderr);
    let id = kept_as(&kept.stderr, &url);
    assert_eq!(
        kept.stdout.lines().next(),
        Some("new 1, appended 0, new generation 0, unchanged 0, refused 0")
    );
    assert!(kept.stdout.contains("records 15, "), "{}", kept.stdout);
    assert!(
        !std::path::Path::new(&capture)
            .with_extension("look")
            .exists()
    );
    let read = scratch.run(&["read", &format!("{id}#r1-15")]);
    assert!(read.stdout.contains("kept: 14-19\n"), "{}", read.stdout);
    assert!(read.stdout.contains("# The Manifest\n"), "{}", read.stdout);
    assert!(!std::path::Path::new(&capture).exists());
    assert_eq!(provider.requests().len(), 1);

    let file = scratch.dir.join("saved.html");
    fs::write(&file, MAIN_HTML).expect("a saved file");
    let file = file.to_str().expect("UTF-8");
    let origin = "https://example.org/manifest";
    let looked = scratch.run(&["remember", file, "--origin", origin, "--look"]);
    assert_eq!(looked.code, 0, "{}", looked.stderr);
    let capture = capture_line(&looked.stdout).to_owned();
    fs::remove_file(file).expect("the saved file goes");
    let kept = scratch.run(&["remember", &capture, "--lines", "14-19"]);
    assert_eq!(kept.code, 0, "{}", kept.stderr);
    let id = kept_as(&kept.stderr, origin);
    assert_eq!(
        kept.stdout.lines().next(),
        Some("new 1, appended 0, new generation 0, unchanged 0, refused 0")
    );
    assert!(kept.stdout.contains("records 16, "), "{}", kept.stdout);
    assert!(
        !std::path::Path::new(&capture)
            .with_extension("look")
            .exists()
    );
    let read = scratch.run(&["read", &format!("{id}#r1-16")]);
    assert!(
        read.stdout.contains("capture: external\n"),
        "{}",
        read.stdout
    );
    assert!(read.stdout.contains("kept: 14-19\n"), "{}", read.stdout);
    assert!(!std::path::Path::new(&capture).exists());
}
