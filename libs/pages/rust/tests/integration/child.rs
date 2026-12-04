use std::io;
use std::time::Duration;

use bilbo_pages::child::{Bounds, End, run};

use crate::{
    beside, choose, fifo, held_by_the_child, read_beside, scratch, serial, stand_in, watching,
};

const TWO_COLUMNS: &str = "left one      right one\nleft two      right two\n";
const STDERR: &str = "the program's own words\n";

fn bounds(limit: usize, timeout: Duration) -> Bounds {
    Bounds {
        limit,
        timeout,
        poll: Duration::from_millis(10),
    }
}

const SECOND: Duration = Duration::from_secs(1);
const WAIT: Duration = Duration::from_secs(15);

fn program(path: &std::path::Path) -> &str {
    path.to_str().expect("UTF-8")
}

#[test]
fn a_program_gets_its_bytes_on_standard_input_and_both_its_streams_come_back() {
    let _serial = serial();
    let folder = scratch();
    let tool = stand_in(&folder);
    let ran = run(
        program(&tool),
        &["-layout"],
        b"%PDF-1.7\nfirst\nsecond\n",
        bounds(4096, WAIT),
    )
    .expect("a run");
    assert_eq!(ran.end, End::Exited(0));
    assert_eq!(read_beside(&tool, "input"), "%PDF-1.7\nfirst\nsecond\n");
    assert_eq!(ran.stdout, TWO_COLUMNS.as_bytes());
    assert_eq!(ran.stderr, STDERR.as_bytes());
}

#[test]
fn a_program_that_outlasts_its_wait_is_stopped_with_what_it_started() {
    let _serial = serial();
    let folder = scratch();
    let tool = stand_in(&folder);
    choose(&tool, "mode", "waits");
    let held = fifo(&tool, "held");
    fifo(&tool, "never");
    let watch = watching(&held);
    let ran = run(program(&tool), &[], b"", bounds(4096, 2 * SECOND)).expect("a run");
    assert_eq!(ran.end, End::TimedOut);
    held_by_the_child(&watch);
}

#[test]
fn each_stream_has_its_own_cap() {
    let _serial = serial();
    let folder = scratch();
    let tool = stand_in(&folder);
    for mode in ["floods", "floods-err"] {
        choose(&tool, "mode", mode);
        let ran = run(program(&tool), &[], b"", bounds(1024, WAIT)).expect("a run");
        assert_eq!(ran.end, End::OverLimit, "{mode}");
        let (flooded, other) = if mode == "floods" {
            (&ran.stdout, &ran.stderr)
        } else {
            (&ran.stderr, &ran.stdout)
        };
        assert_eq!(flooded.len(), 1025, "{mode}");
        assert!(other.is_empty(), "{mode}");
    }
    choose(&tool, "mode", "ok");
    let cap = TWO_COLUMNS.len().max(STDERR.len());
    assert!(TWO_COLUMNS.len() + STDERR.len() > cap);
    let ran = run(program(&tool), &["-layout"], b"", bounds(cap, WAIT)).expect("a run");
    assert_eq!(ran.end, End::Exited(0));
    assert_eq!(
        (ran.stdout.len(), ran.stderr.len()),
        (TWO_COLUMNS.len(), STDERR.len())
    );
}

#[test]
fn a_program_that_is_not_there_was_not_started_and_says_why() {
    let _serial = serial();
    let folder = scratch();
    let nothing = folder.join("nothing");
    let ran = run(program(&nothing), &[], b"", bounds(4096, SECOND)).expect("a run");
    let End::NotStarted(words) = ran.end else {
        panic!("{:?}", ran.end);
    };
    assert_eq!(
        words,
        bilbo_settings::fault::words(&io::Error::from_raw_os_error(2))
    );
    assert!(ran.stdout.is_empty() && ran.stderr.is_empty());
    assert!(!beside(&nothing, "args").exists());
}

#[test]
fn a_program_ended_by_a_signal_has_no_exit_code() {
    let _serial = serial();
    let folder = scratch();
    let tool = stand_in(&folder);
    choose(&tool, "mode", "signals");
    let ran = run(program(&tool), &[], b"", bounds(4096, WAIT)).expect("a run");
    assert_eq!(ran.end, End::NoExitCode);
}
