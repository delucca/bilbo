use std::path::Path;
use std::time::Duration;

use bilbo_pages::extract::{Extract, Extracted, Failure};
use bilbo_pages::keys::ProgramBounds;
use bilbo_pages::pdftotext::Pdftotext;

use crate::{beside, choose, fifo, read_beside, scratch, serial, stand_in};

const PDF: &[u8] = b"%PDF-1.7\n-n\nback\\slash \\n\nsecond sentence.\n";
const TWO_COLUMNS: &[u8] = b"left one      right one\nleft two      right two\n";
const IN_ORDER: &[u8] = b"left one\nleft two\nright one\nright two\n";
const SECOND: Duration = Duration::from_secs(1);

fn adapter(tool: &Path, size: u64, timeout: Duration) -> Pdftotext {
    Pdftotext::new(ProgramBounds {
        program: tool.to_str().expect("UTF-8").to_owned(),
        size,
        timeout,
        poll: Duration::from_millis(10),
    })
}

fn ok(tool: &Path) -> Pdftotext {
    adapter(tool, 4096, Duration::from_secs(15))
}

fn extracted(output: &[u8], version: Option<&str>) -> Extracted {
    Extracted {
        output: output.to_vec(),
        name: "pdftotext".to_owned(),
        version: version.map(str::to_owned),
    }
}

#[test]
fn a_pdfs_text_is_what_the_program_prints_and_its_version_the_first_line_of_v() {
    let _serial = serial();
    let folder = scratch();
    let tool = stand_in(&folder);
    assert_eq!(
        ok(&tool).extract(PDF, true),
        Ok(extracted(TWO_COLUMNS, Some("26.11.0")))
    );
    assert_eq!(
        read_beside(&tool, "args"),
        "8\n-layout\n-enc\nUTF-8\n-eol\nunix\n-nopgbrk\n-\n-\n"
    );
    assert_eq!(read_beside(&tool, "vargs"), "1\n-v\n");
    assert_eq!(read_beside(&tool, "input").as_bytes(), PDF);
}

#[test]
fn without_layout_the_argument_alone_is_left_out() {
    let _serial = serial();
    let folder = scratch();
    let tool = stand_in(&folder);
    assert_eq!(
        ok(&tool).extract(PDF, false),
        Ok(extracted(IN_ORDER, Some("26.11.0")))
    );
    assert_eq!(
        read_beside(&tool, "args"),
        "7\n-enc\nUTF-8\n-eol\nunix\n-nopgbrk\n-\n-\n"
    );
}

#[test]
fn a_version_line_bilbo_cannot_read_gives_no_version_and_stops_nothing() {
    let _serial = serial();
    let folder = scratch();
    let tool = stand_in(&folder);
    let long = format!("pdftotext version {}", "a".repeat(33));
    let longest = format!("pdftotext version {}", "a".repeat(32));
    for line in [
        "poppler 1.0",
        "pdftotext version ",
        long.as_str(),
        "pdftotext version 1/2",
        "pdftotext version 1;2",
    ] {
        choose(&tool, "version", line);
        assert_eq!(
            ok(&tool).extract(PDF, true),
            Ok(extracted(TWO_COLUMNS, None)),
            "{line}"
        );
    }
    choose(&tool, "version", &longest);
    let version = "a".repeat(32);
    assert_eq!(
        ok(&tool).extract(PDF, true),
        Ok(extracted(TWO_COLUMNS, Some(&version)))
    );
    choose(&tool, "version", "pdftotext version 26.11.0\u{a0}more");
    assert_eq!(
        ok(&tool).extract(PDF, true),
        Ok(extracted(TWO_COLUMNS, Some("26.11.0")))
    );
    choose(&tool, "version", "pdftotext version 26.11.0\u{b}more words");
    assert_eq!(
        ok(&tool).extract(PDF, true),
        Ok(extracted(TWO_COLUMNS, Some("26.11.0")))
    );
    choose(
        &tool,
        "version",
        "pdftotext version 25.1-rc+2_x and more words",
    );
    assert_eq!(
        ok(&tool).extract(PDF, true),
        Ok(extracted(TWO_COLUMNS, Some("25.1-rc+2_x")))
    );
}

#[test]
fn a_version_is_read_whatever_code_the_version_run_exits_with() {
    let _serial = serial();
    let folder = scratch();
    let tool = stand_in(&folder);
    choose(&tool, "vcode", "99");
    assert_eq!(
        ok(&tool).extract(PDF, true),
        Ok(extracted(TWO_COLUMNS, Some("26.11.0")))
    );
}

#[test]
fn each_end_of_the_text_run_is_its_own_failure_in_its_order() {
    let _serial = serial();
    let folder = scratch();
    let tool = stand_in(&folder);
    let run = |mode: &str, size: u64, timeout: Duration| {
        choose(&tool, "mode", mode);
        adapter(&tool, size, timeout).extract(PDF, true)
    };
    let patient = Duration::from_secs(15);
    assert_eq!(run("fails", 4096, patient), Err(Failure::Exited(1)));
    assert_eq!(run("floods", 1024, patient), Err(Failure::OverLimit));
    assert_eq!(run("floods-err", 1024, patient), Err(Failure::OverLimit));
    assert_eq!(run("signals", 4096, patient), Err(Failure::Signal));
    assert_eq!(
        run("silent", 4096, patient),
        Ok(extracted(b"", Some("26.11.0")))
    );
    fifo(&tool, "held");
    fifo(&tool, "never");
    assert_eq!(run("waits", 4096, SECOND), Err(Failure::TimedOut));

    let big = vec![b'x'; 1 << 20];
    let with_big = |mode: &str, size: u64, timeout: Duration| {
        choose(&tool, "mode", mode);
        adapter(&tool, size, timeout).extract(&big, true)
    };
    assert_eq!(with_big("fails", 4096, patient), Err(Failure::Exited(1)));
    assert_eq!(with_big("floods", 1024, patient), Err(Failure::OverLimit));
    assert_eq!(with_big("waits", 4096, SECOND), Err(Failure::TimedOut));

    let missing = folder.join("nothing");
    let Err(Failure::NotStarted(words)) = adapter(&missing, 4096, patient).extract(PDF, true)
    else {
        panic!("not started");
    };
    assert_eq!(
        words,
        bilbo_settings::fault::words(&std::io::Error::from_raw_os_error(2))
    );
    assert!(!beside(&missing, "args").exists());
}
