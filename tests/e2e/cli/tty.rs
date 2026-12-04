use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::read;
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::Termios;

use super::binary;

pub(crate) const ENV: [(&str, &str); 2] = [("TERM", "xterm-256color"), ("LANG", "en_US.UTF-8")];

const DEADLINE: Duration = Duration::from_secs(10);

enum Tty {
    Stdout,
    Stderr,
}

#[derive(Debug)]
struct Seen {
    code: i32,
    piped: String,
    terminal: String,
}

fn open_pty() -> (rustix::fd::OwnedFd, File) {
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a pty master");
    rustix::io::fcntl_setfd(&master, rustix::io::FdFlags::CLOEXEC).expect("close on exec");
    grantpt(&master).expect("grantpt");
    unlockpt(&master).expect("unlockpt");
    let name = ptsname(&master, Vec::new()).expect("a pty name");
    let slave: File = OpenOptions::new()
        .read(true)
        .write(true)
        .open(OsStr::from_bytes(name.to_bytes()))
        .expect("the pty slave");
    (master, slave)
}

fn drain(master: &rustix::fd::OwnedFd, into: &mut Vec<u8>, wait: Duration) -> usize {
    let wait = Timespec {
        tv_sec: i64::try_from(wait.as_secs()).expect("seconds"),
        tv_nsec: i64::from(wait.subsec_nanos()),
    };
    poll(&mut [PollFd::new(master, PollFlags::IN)], Some(&wait)).expect("poll");
    let mut buffer = [0u8; 4096];
    let mut got = 0;
    while let Ok(count) = read(master, &mut buffer) {
        into.extend_from_slice(&buffer[..count]);
        got += count;
    }
    got
}

fn capture(command: Command, tty: &Tty) -> Seen {
    capture_within(command, tty, Stdio::piped(), DEADLINE)
}

fn capture_within(command: Command, tty: &Tty, other: Stdio, deadline: Duration) -> Seen {
    capture_sized(command, tty, other, deadline, None)
}

fn capture_sized(
    mut command: Command,
    tty: &Tty,
    other: Stdio,
    deadline: Duration,
    columns: Option<u16>,
) -> Seen {
    command.stdin(Stdio::null());
    let (master, slave) = open_pty();
    if let Some(columns) = columns {
        rustix::termios::tcsetwinsize(
            &master,
            rustix::termios::Winsize {
                ws_row: 24,
                ws_col: columns,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .expect("the window's size");
    }
    let on_terminal = || Stdio::from(slave.try_clone().expect("a slave handle"));
    match tty {
        Tty::Stdout => command.stdout(on_terminal()).stderr(other),
        Tty::Stderr => command.stdout(other).stderr(on_terminal()),
    };
    let mut child = command.spawn().expect("the command starts");
    let pipe: Option<Box<dyn Read + Send>> = match tty {
        Tty::Stdout => child.stderr.take().map(|p| Box::new(p) as _),
        Tty::Stderr => child.stdout.take().map(|p| Box::new(p) as _),
    };
    let piped = thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut pipe) = pipe {
            pipe.read_to_end(&mut text).expect("reads the pipe");
        }
        text
    });
    let flags = fcntl_getfl(&master).expect("flags");
    fcntl_setfl(&master, flags | OFlags::NONBLOCK).expect("nonblocking");
    let started = Instant::now();
    let mut terminal = Vec::new();
    let status = loop {
        // Asked before the drain: whatever the command wrote before it exited is then drained.
        let exited = child.try_wait().expect("try_wait");
        // The slave stays open here, so a drained master would block, not end.
        let got = drain(&master, &mut terminal, Duration::from_millis(20));
        match exited {
            Some(status) if got == 0 => break status,
            Some(_) => {}
            None if started.elapsed() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                panic!(
                    "the command is still running after {deadline:?}; the terminal had {} bytes: {:?}",
                    terminal.len(),
                    String::from_utf8_lossy(&terminal)
                );
            }
            None => {}
        }
    };
    drop(slave);
    Seen {
        code: status.code().expect("an exit code"),
        piped: String::from_utf8(piped.join().expect("the pipe reader")).expect("UTF-8"),
        terminal: String::from_utf8(terminal)
            .expect("UTF-8")
            .replace("\r\n", "\n"),
    }
}

fn run(args: &[&str], tty: &Tty) -> Seen {
    let mut command = Command::new(binary());
    let scratch = super::scratch::Scratch::new("tty_run");
    command
        .env_clear()
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .envs(ENV)
        .args(args);
    capture(command, tty)
}

#[test]
fn an_error_on_a_terminal_stderr_is_marked_while_a_piped_stdout_stays_plain() {
    let seen = run(&["frob"], &Tty::Stderr);
    assert_eq!(seen.code, 2);
    assert_eq!(seen.piped, "");
    assert_eq!(
        seen.terminal,
        "\x1b[31m■\x1b[39m  unknown verb 'frob'; the verbs are remember, refresh, recall, digest, read,\n   cite, tag, forget, reindex, derive, config, setup\n   \x1b[2msee\x1b[22m \x1b[36mbilbo --help\x1b[39m\n"
    );
}

fn sized(scratch: &super::scratch::Scratch, args: &[&str], tty: &Tty, columns: u16) -> Seen {
    let mut command = Command::new(binary());
    command
        .env_clear()
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .envs(ENV)
        .args(args);
    capture_sized(command, tty, Stdio::piped(), DEADLINE, Some(columns))
}

fn without_escapes(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn a_message_wraps_at_the_ptys_width() {
    let scratch = super::scratch::Scratch::new("tty_wraps");
    let seen = sized(&scratch, &["frob"], &Tty::Stderr, 40);
    assert_eq!(seen.code, 2);
    assert!(seen.terminal.ends_with('\n'));
    let plain = without_escapes(&seen.terminal);
    let lines: Vec<&str> = plain.lines().collect();
    assert!(lines.len() > 2, "{lines:?}");
    assert!(
        lines.iter().all(|line| line.chars().count() <= 40),
        "{lines:?}"
    );
    assert!(lines[0].starts_with("■  unknown verb"), "{lines:?}");
    assert!(
        lines[1..].iter().all(|line| line.starts_with("   ")),
        "{lines:?}"
    );
    let words: Vec<&str> = lines
        .iter()
        .flat_map(|line| line.split_whitespace())
        .skip(1)
        .collect();
    assert_eq!(
        words.join(" "),
        "unknown verb 'frob'; the verbs are remember, refresh, recall, digest, read, cite, tag, forget, reindex, derive, config, setup see bilbo --help"
    );
}

#[test]
fn a_word_wider_than_the_window_is_written_whole() {
    let scratch = super::scratch::Scratch::new("tty_wide_word");
    let target = format!("/nowhere/{}", "a".repeat(51));
    assert_eq!(target.len(), 60);
    let seen = sized(&scratch, &["remember", &target], &Tty::Stderr, 40);
    let plain = without_escapes(&seen.terminal);
    let lines: Vec<&str> = plain.lines().collect();
    let at = lines
        .iter()
        .position(|line| line.contains(&target))
        .unwrap_or_else(|| panic!("the path whole: {lines:?}"));
    assert_eq!(lines[at], format!("   {target}:"), "{lines:?}");
    let rejoined: Vec<&str> = lines
        .iter()
        .map(|line| {
            line.strip_prefix("■  ")
                .unwrap_or_else(|| line.trim_start())
        })
        .collect();
    let piped = scratch.run(&["remember", &target]);
    assert_eq!(piped.stderr.lines().count(), 1, "{:?}", piped.stderr);
    let base = piped
        .stderr
        .trim_end()
        .strip_prefix("bilbo: ")
        .expect("the prefix");
    assert_eq!(rejoined.join(" "), base);
}

#[test]
fn a_refused_set_keeps_its_line_on_standard_output() {
    let scratch = super::scratch::Scratch::new("tty_refused_set");
    let config = scratch.path("config/config.toml");
    std::fs::create_dir_all(std::path::Path::new(&config).parent().expect("a parent"))
        .expect("a folder");
    std::fs::write(&config, "derive = { enabled = false }\n").expect("a config");
    let line = "derive.enabled = true\n";
    let args = ["config", "set", "derive.enabled", "true"];

    let on_stderr = sized(&scratch, &args, &Tty::Stderr, 200);
    assert_eq!(on_stderr.code, 2);
    assert_eq!(on_stderr.piped, line);
    assert!(
        on_stderr
            .terminal
            .starts_with("\x1b[31m■\x1b[39m  cannot set derive.enabled in"),
        "{}",
        on_stderr.terminal
    );

    let on_stdout = sized(&scratch, &args, &Tty::Stdout, 200);
    assert_eq!(on_stdout.code, 2);
    assert_eq!(on_stdout.terminal, line);
    assert!(
        on_stdout
            .piped
            .starts_with("bilbo: cannot set derive.enabled in ")
    );
    assert!(!on_stdout.piped.contains('\x1b'));
}

#[test]
fn an_error_on_a_piped_stderr_is_plain_while_a_terminal_stdout_is_untouched() {
    let seen = run(&["frob"], &Tty::Stdout);
    assert_eq!(seen.code, 2);
    assert_eq!(seen.terminal, "");
    assert_eq!(
        seen.piped,
        "bilbo: unknown verb 'frob'; the verbs are remember, refresh, recall, digest, read, cite, tag, forget, reindex, derive, config, setup\nbilbo: see 'bilbo --help'\n"
    );
}

#[test]
fn help_on_a_terminal_stdout_is_styled() {
    let seen = run(&["--help"], &Tty::Stdout);
    assert_eq!(seen.code, 0);
    assert_eq!(seen.piped, "");
    assert!(
        seen.terminal.contains(
            "\x1b[1mUsage:\x1b[22m \x1b[36mbilbo \x1b[39m\x1b[2m<verb>\x1b[22m\x1b[36m [\x1b[39m\x1b[2m<args>\x1b[22m\x1b[36m]\x1b[39m"
        ),
        "{}",
        seen.terminal
    );
}

#[test]
fn help_on_a_piped_stdout_has_no_escape_byte_while_stderr_is_a_terminal() {
    let seen = run(&["--help"], &Tty::Stderr);
    assert_eq!(seen.code, 0);
    assert_eq!(seen.terminal, "");
    assert!(!seen.piped.contains('\x1b'), "{}", seen.piped);
    assert!(seen.piped.starts_with("bilbo keeps durable memory"));
}

#[test]
fn a_terminal_stream_larger_than_the_pty_buffer_is_read_while_the_command_runs() {
    let line = "0123456789012345678901234567890123456789012345678901234567890123";
    for (tty, redirect) in [(Tty::Stdout, ""), (Tty::Stderr, ">&2")] {
        let mut command = Command::new("/bin/sh");
        command.env_clear().args([
            "-c",
            &format!("i=0; while [ $i -lt 128 ]; do echo {line} {redirect}; i=$((i+1)); done"),
        ]);
        let seen = capture(command, &tty);
        assert_eq!(seen.code, 0);
        assert_eq!(seen.piped, "");
        assert_eq!(seen.terminal.len(), 128 * (line.len() + 1));
    }
}

#[test]
fn a_command_that_outlives_the_deadline_is_killed_and_the_test_fails() {
    let mut command = Command::new("/bin/sh");
    command
        .env_clear()
        .args(["-c", "echo pid=$$; exec /bin/sleep 37"]);
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        capture_within(
            command,
            &Tty::Stdout,
            Stdio::piped(),
            Duration::from_millis(500),
        )
    }))
    .expect_err("a command that never ends fails the test");
    let message = failure
        .downcast_ref::<String>()
        .expect("a formatted panic message");
    let pid = message
        .split("pid=")
        .nth(1)
        .and_then(|rest| rest.split("\\r").next())
        .expect("the command printed its pid");
    let alive = Command::new("/bin/kill")
        .args(["-0", pid])
        .stderr(Stdio::null())
        .status()
        .expect("kill runs");
    assert!(!alive.success(), "process {pid} is still running");
}

#[test]
fn a_write_just_before_the_command_exits_is_not_lost() {
    let mut command = Command::new("/bin/sh");
    command
        .env_clear()
        .args(["-c", "/bin/sleep 0.2; echo late"]);
    let seen = capture(command, &Tty::Stdout);
    assert_eq!(seen.terminal, "late\n");
}

#[test]
fn a_command_gets_no_stdin_from_the_test() {
    let mut command = Command::new("/bin/cat");
    command.env_clear();
    let seen = capture(command, &Tty::Stdout);
    assert_eq!(seen.code, 0);
    assert_eq!(seen.terminal, "");
}

#[test]
fn a_failed_stdout_write_is_reported_in_the_view_of_a_terminal_stderr() {
    let mut command = Command::new(binary());
    command.env_clear().envs(ENV).arg("--help");
    let unwritable = Stdio::from(File::open("/dev/null").expect("/dev/null"));
    let seen = capture_within(command, &Tty::Stderr, unwritable, DEADLINE);
    assert_eq!(seen.code, 1);
    assert_eq!(seen.piped, "");
    assert!(
        seen.terminal
            .starts_with("\x1b[31m■\x1b[39m  cannot write to stdout: "),
        "{}",
        seen.terminal
    );
    assert_eq!(seen.terminal.lines().count(), 1, "{}", seen.terminal);
}

const ESCAPING_RECORD: &str =
    "{\"role\":\"user\",\"message\":{\"content\":\"clear \\u001b[2J the screen \\u202eback\"}}\n";

fn scratch_with_an_escape(test: &str) -> super::scratch::Scratch {
    let scratch = super::scratch::Scratch::new(test);
    let session = scratch
        .dir
        .join("home/.claude/projects/p/0e1d2c3b-4a59-4687-b6a5-a4b3c2d1e0f9.jsonl");
    std::fs::create_dir_all(session.parent().expect("a parent")).expect("folders");
    std::fs::write(&session, ESCAPING_RECORD).expect("a session");
    let remembered = scratch.run(&["remember", session.to_str().expect("UTF-8")]);
    assert_eq!(remembered.code, 0, "{}", remembered.stderr);
    scratch
}

fn on_a_terminal(scratch: &super::scratch::Scratch, args: &[&str], agent: bool) -> Seen {
    let mut command = Command::new(binary());
    command
        .env_clear()
        .envs(ENV)
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .args(args);
    if agent {
        command.env("AI_AGENT", "1");
    }
    capture(command, &Tty::Stdout)
}

#[test]
fn read_on_an_agents_terminal_escapes_a_records_control_characters_and_a_pipe_gets_them() {
    let scratch = scratch_with_an_escape("tty_read");
    let piped = scratch.run(&["read", "0e1d2c3b#r1"]);
    assert_eq!(
        piped.stdout,
        "#r1 user: clear \u{1b}[2J the screen \u{202e}back\nend: #r1 of 1 record\n"
    );
    for agent in [false, true] {
        let seen = on_a_terminal(&scratch, &["read", "0e1d2c3b#r1"], agent);
        assert_eq!((seen.code, seen.piped.as_str()), (0, ""), "agent {agent}");
        assert!(
            seen.terminal.contains("clear \\u{1b}[2J the screen"),
            "agent {agent}: {:?}",
            seen.terminal
        );
        assert!(
            seen.terminal.contains("screen \\u{202e}back") && !seen.terminal.contains('\u{202e}'),
            "agent {agent}: {:?}",
            seen.terminal
        );
        assert!(
            !seen.terminal.contains("\u{1b}[2J"),
            "agent {agent}: {:?}",
            seen.terminal
        );
        assert_eq!(
            seen.terminal.contains('\u{1b}'),
            !agent,
            "only a person's terminal is painted"
        );
    }
}

#[test]
fn recall_shows_its_human_view_on_an_agents_terminal() {
    let scratch = scratch_with_an_escape("tty_recall");
    let piped = scratch.run(&["recall", "clear", "screen"]);
    assert_eq!(piped.code, 0, "{}", piped.stderr);
    assert!(piped.stdout.starts_with("=== "), "{}", piped.stdout);
    assert!(
        piped
            .stdout
            .contains("clear \u{1b}[2J the screen \u{202e}back"),
        "{:?}",
        piped.stdout
    );
    for agent in [false, true] {
        let seen = on_a_terminal(&scratch, &["recall", "clear", "screen"], agent);
        assert_eq!(seen.code, 0, "agent {agent}: {}", seen.piped);
        assert!(
            seen.terminal.contains("clear \\u{1b}[2J the screen"),
            "agent {agent}: {:?}",
            seen.terminal
        );
        assert!(
            seen.terminal.contains("screen \\u{202e}back") && !seen.terminal.contains('\u{202e}'),
            "agent {agent}: {:?}",
            seen.terminal
        );
        assert!(
            !seen.terminal.contains("\u{1b}[2J"),
            "agent {agent}: {:?}",
            seen.terminal
        );
        assert_eq!(
            seen.terminal.starts_with("\u{1b}[2m===\u{1b}[22m "),
            !agent,
            "only a person's terminal gets the painted header: {:?}",
            seen.terminal
        );
        assert!(
            seen.terminal.contains("=== ") || !agent,
            "an agent's terminal gets the plain header: {:?}",
            seen.terminal
        );
    }
}

#[test]
fn a_bare_remember_whose_standard_input_is_no_terminal_is_the_usage_error() {
    let seen = run(&["remember"], &Tty::Stderr);
    assert_eq!(seen.code, 2);
    assert_eq!(seen.piped, "");
    assert_eq!(
        seen.terminal,
        "\x1b[31m■\x1b[39m  missing <file|folder>, - or --edit; \x1b[36mbilbo refresh\x1b[39m keeps every follow\n   \x1b[2musage: bilbo remember <file|folder> | <url> | <file> --origin <origin>\x1b[22m\n   \x1b[2m       bilbo remember [<capture> --lines <ranges> | - | --edit]\x1b[22m\n   \x1b[2msee\x1b[22m \x1b[36mbilbo remember --help\x1b[39m\n"
    );
}

#[test]
fn a_setup_whose_standard_input_is_no_terminal_asks_nothing() {
    let scratch = super::scratch::Scratch::new("tty_setup");
    let mut command = Command::new(binary());
    command
        .env_clear()
        .envs(ENV)
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .arg("setup");
    let seen = capture(command, &Tty::Stderr);
    let (code, scheduler, status, terminal) = if cfg!(target_os = "macos") {
        (
            1,
            "launchctl",
            "failed",
            "\x1b[31m\u{25a0}\x1b[39m  2 steps failed: refresh-timer, derive-timer; \x1b[36mbilbo setup\x1b[39m tries them again\n",
        )
    } else {
        (0, "systemctl", "skipped", "")
    };
    let rows = format!(
        "notes\tinstalled\tmade {notes} and followed it in {config}, after the default follows it would replace\nclaude\tskipped\tclaude is not on PATH\ncodex\tskipped\tcodex is not on PATH\ncodex-hooks\tskipped\tthe codex step was skipped\nagy\tskipped\tagy is not on PATH\nrefresh-timer\t{status}\t{scheduler} is not on PATH\nderive-timer\t{status}\t{scheduler} is not on PATH\n",
        notes = scratch.path("home/.local/share/bilbo/notes"),
        config = scratch.path("config/config.toml"),
    );
    assert_eq!(seen.code, code);
    assert_eq!(seen.piped, rows);
    assert_eq!(seen.terminal, terminal);
}

#[test]
fn a_setup_with_no_terminal_at_standard_input_prints_todays_bytes_on_a_terminal() {
    let scratch = super::scratch::Scratch::new("tty_setup_out");
    let mut command = Command::new(binary());
    command
        .env_clear()
        .envs(ENV)
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .arg("setup");
    let seen = capture(command, &Tty::Stdout);
    let (code, scheduler, status, line) = if cfg!(target_os = "macos") {
        (
            1,
            "launchctl",
            "failed",
            "bilbo: 2 steps failed: refresh-timer, derive-timer; bilbo setup tries them again\n",
        )
    } else {
        (0, "systemctl", "skipped", "")
    };
    let rows = format!(
        "notes\tinstalled\tmade {notes} and followed it in {config}, after the default follows it would replace\nclaude\tskipped\tclaude is not on PATH\ncodex\tskipped\tcodex is not on PATH\ncodex-hooks\tskipped\tthe codex step was skipped\nagy\tskipped\tagy is not on PATH\nrefresh-timer\t{status}\t{scheduler} is not on PATH\nderive-timer\t{status}\t{scheduler} is not on PATH\n",
        notes = scratch.path("home/.local/share/bilbo/notes"),
        config = scratch.path("config/config.toml"),
    );
    assert_eq!(seen.code, code);
    assert_eq!(seen.terminal, rows);
    assert_eq!(seen.piped, line);
}

pub(crate) enum Step<'a> {
    Wait(&'a str),
    Type(&'a str),
    Bytes(&'a [u8]),
    Screen(&'a [&'a str]),
    Look(Look<'a>),
    Do(&'a dyn Fn()),
    End,
    Interrupt,
    HangUp,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Look<'a> {
    pub(crate) shows: &'a [&'a str],
    pub(crate) lacks: &'a [&'a str],
    pub(crate) picked: Option<&'a str>,
    pub(crate) cursor: Option<(&'a str, usize)>,
}

impl<'a> From<&'a [&'a str]> for Look<'a> {
    fn from(shows: &'a [&'a str]) -> Look<'a> {
        Look {
            shows,
            ..Look::default()
        }
    }
}

impl Look<'_> {
    fn met(&self, shown: &Shown) -> bool {
        let row_of = |text: &str| shown.rows.iter().position(|row| row.contains(text));
        self.shows
            .iter()
            .all(|text| shown.rows.iter().any(|row| row.contains(text)))
            && self
                .lacks
                .iter()
                .all(|text| !shown.rows.iter().any(|row| row.contains(text)))
            && self.picked.is_none_or(|text| {
                row_of(text).is_some_and(|at| !shown.painted[at].contains("\x1b[2m"))
            })
            && self
                .cursor
                .is_none_or(|(text, col)| row_of(text).is_some_and(|at| shown.cursor == (at, col)))
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Window {
    pub(crate) rows: u16,
    pub(crate) cols: u16,
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Options {
    pub(crate) window: Option<Window>,
    pub(crate) all_on_the_pty: bool,
    pub(crate) stderr_to_a_pipe: bool,
    pub(crate) mode: Option<fn(&mut Termios)>,
}

#[derive(Debug)]
pub(crate) struct Talk {
    pub(crate) code: Option<i32>,
    pub(crate) signal: Option<i32>,
    pub(crate) piped: String,
    pub(crate) piped_err: String,
    pub(crate) terminal: String,
    pub(crate) raw: Vec<u8>,
    pub(crate) window: Option<Window>,
    pub(crate) before: Option<String>,
    pub(crate) after: Option<String>,
    pub(crate) stamps: Vec<(Instant, usize)>,
}

pub(crate) struct Shown {
    pub(crate) rows: Vec<String>,
    pub(crate) scrolled: Vec<String>,
    pub(crate) painted: Vec<String>,
    pub(crate) cursor: (usize, usize),
}

impl Talk {
    pub(crate) fn screen(&self) -> Shown {
        replay(&self.raw, self.window, true).expect("the terminal's bytes are all known sequences")
    }
}

fn replay(raw: &[u8], window: Option<Window>, whole: bool) -> Result<Shown, String> {
    let window = window.unwrap_or(Window { rows: 24, cols: 80 });
    let mut screen = bilbo_screen::Screen::new(usize::from(window.rows), usize::from(window.cols));
    screen
        .feed(raw)
        .map_err(|unknown| format!("an unknown sequence: {unknown:?}"))?;
    if whole {
        screen
            .finish()
            .map_err(|unknown| format!("an unfinished sequence: {unknown:?}"))?;
    }
    let rows = screen.rows();
    Ok(Shown {
        painted: (0..rows.len()).map(|at| screen.painted(at)).collect(),
        rows,
        scrolled: screen.scrolled(),
        cursor: screen.cursor(),
    })
}

fn attributes(slave: &File) -> String {
    let mut found = rustix::termios::tcgetattr(slave).expect("attributes");
    found
        .local_modes
        .remove(rustix::termios::LocalModes::PENDIN);
    format!("{found:?}")
}

fn unpainted(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    let mut plain = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find('\x1b') {
        plain.push_str(&rest[..at]);
        rest = &rest[at..];
        let paint = rest.strip_prefix("\x1b[").and_then(|tail| {
            let digits = tail.find(|c: char| !c.is_ascii_digit() && c != ';')?;
            tail[digits..].starts_with('m').then_some(digits + 3)
        });
        match paint {
            Some(length) => rest = &rest[length..],
            None => {
                plain.push('\x1b');
                rest = &rest[1..];
            }
        }
    }
    plain.push_str(rest);
    plain
}

fn ended(child: &Child) -> bool {
    use rustix::process::{WaitId, WaitIdOptions, waitid};
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG;
    waitid(
        WaitId::Pid(rustix::process::Pid::from_child(child)),
        options,
    )
    .expect("waitid")
    .is_some()
}

fn stop(child: &mut Child) -> Option<ExitStatus> {
    let _ = rustix::process::kill_process_group(
        rustix::process::Pid::from_child(child),
        rustix::process::Signal::KILL,
    );
    let _ = child.kill();
    child.wait().ok()
}

fn give_up(child: &mut Child, terminal: &[u8], why: &str) -> ! {
    stop(child);
    panic!("{why}; the terminal had {:?}", unpainted(terminal));
}

fn typed(master: &rustix::fd::OwnedFd, bytes: &[u8]) {
    let mut rest = bytes;
    while !rest.is_empty() {
        let count = rustix::io::write(master, rest).expect("a write to the pty");
        rest = &rest[count..];
    }
}

fn look(
    child: &mut Child,
    open: &rustix::fd::OwnedFd,
    terminal: &mut Vec<u8>,
    wanted: &Look<'_>,
    window: Option<Window>,
    started: Instant,
    bound: Duration,
) {
    loop {
        drain(open, terminal, Duration::from_millis(20));
        let shown =
            replay(terminal, window, false).unwrap_or_else(|why| give_up(child, terminal, &why));
        if wanted.met(&shown) {
            return;
        }
        if started.elapsed() >= bound {
            give_up(
                child,
                terminal,
                &format!(
                    "no screen held {:?} together within {bound:?}; the cursor was at {:?} and the rows {:?}",
                    wanted.shows, shown.cursor, shown.painted
                ),
            );
        }
    }
}

pub(crate) fn converse(command: Command, steps: Vec<Step<'_>>, bound: Duration) -> Talk {
    converse_in(command, steps, bound, Options::default())
}

pub(crate) fn converse_in(
    mut command: Command,
    steps: Vec<Step<'_>>,
    bound: Duration,
    options: Options,
) -> Talk {
    let (master, slave) = open_pty();
    if let Some(window) = options.window {
        rustix::termios::tcsetwinsize(
            &master,
            rustix::termios::Winsize {
                ws_row: window.rows,
                ws_col: window.cols,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .expect("the window's size");
    }
    if let Some(mode) = options.mode {
        let mut found = rustix::termios::tcgetattr(&slave).expect("attributes");
        mode(&mut found);
        rustix::termios::tcsetattr(&slave, rustix::termios::OptionalActions::Now, &found)
            .expect("the mode");
    }
    let before = attributes(&slave);
    let on_terminal = || Stdio::from(slave.try_clone().expect("a slave handle"));
    command.stdin(on_terminal()).process_group(0);
    if options.stderr_to_a_pipe {
        command.stderr(Stdio::piped());
    } else {
        command.stderr(on_terminal());
    }
    if options.all_on_the_pty {
        command.stdout(on_terminal());
    } else {
        command.stdout(Stdio::piped());
    }
    let mut child = command.spawn().expect("the command starts");
    drop(command);
    let pipe = child.stdout.take();
    let pipe_err = child.stderr.take();
    let errors = thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut pipe) = pipe_err {
            pipe.read_to_end(&mut text).expect("reads the pipe");
        }
        text
    });
    let (sender, piped) = mpsc::channel();
    thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut pipe) = pipe {
            pipe.read_to_end(&mut text).expect("reads the pipe");
        }
        let _ = sender.send(text);
    });
    let flags = fcntl_getfl(&master).expect("flags");
    fcntl_setfl(&master, flags | OFlags::NONBLOCK).expect("nonblocking");
    let started = Instant::now();
    let mut terminal = Vec::new();
    let mut from = 0;
    let mut stamps: Vec<(Instant, usize)> = Vec::new();
    let mut master = Some(master);
    let mut slave = Some(slave);
    for step in steps {
        let Some(open) = master.as_ref() else {
            panic!("a step after the hang up");
        };
        match step {
            Step::Wait(text) => loop {
                drain(open, &mut terminal, Duration::from_millis(20));
                let view = unpainted(&terminal);
                if let Some(at) = view.get(from..).and_then(|rest| rest.find(text)) {
                    from += at + text.len();
                    break;
                }
                if ended(&child) {
                    drain(open, &mut terminal, Duration::from_millis(20));
                    if !unpainted(&terminal)
                        .get(from..)
                        .is_some_and(|rest| rest.contains(text))
                    {
                        give_up(
                            &mut child,
                            &terminal,
                            &format!("the command ended while it waited for {text:?}"),
                        );
                    }
                } else if started.elapsed() >= bound {
                    give_up(
                        &mut child,
                        &terminal,
                        &format!("no {text:?} came within {bound:?}"),
                    );
                }
            },
            Step::Screen(texts) => {
                look(
                    &mut child,
                    open,
                    &mut terminal,
                    &Look::from(texts),
                    options.window,
                    started,
                    bound,
                );
            }
            Step::Look(wanted) => {
                look(
                    &mut child,
                    open,
                    &mut terminal,
                    &wanted,
                    options.window,
                    started,
                    bound,
                );
            }
            Step::Type(line) => typed(open, format!("{line}\n").as_bytes()),
            Step::Bytes(bytes) => typed(open, bytes),
            Step::Do(act) => {
                act();
                stamps.push((Instant::now(), terminal.len()));
            }
            Step::End => typed(open, &[4]),
            Step::Interrupt => {
                rustix::process::kill_process(
                    rustix::process::Pid::from_child(&child),
                    rustix::process::Signal::INT,
                )
                .expect("the interrupt is sent");
            }
            Step::HangUp => {
                master = None;
                slave = None;
            }
        }
    }
    loop {
        if let Some(open) = &master {
            drain(open, &mut terminal, Duration::from_millis(20));
        } else {
            thread::sleep(Duration::from_millis(20));
        }
        if ended(&child) {
            break;
        }
        if started.elapsed() >= bound {
            give_up(
                &mut child,
                &terminal,
                &format!("still running after {bound:?}"),
            );
        }
    }
    if let Some(open) = &master {
        drain(open, &mut terminal, Duration::from_millis(20));
    }
    let after = slave.as_ref().map(attributes);
    drop(slave);
    let piped = piped
        .recv_timeout(bound.saturating_sub(started.elapsed()))
        .unwrap_or_else(|_| {
            give_up(
                &mut child,
                &terminal,
                &format!("standard output was still open after {bound:?}"),
            )
        });
    let status = stop(&mut child).expect("an exit status");
    Talk {
        code: status.code(),
        signal: status.signal(),
        piped: String::from_utf8(piped).expect("UTF-8"),
        piped_err: String::from_utf8(errors.join().expect("the stderr reader")).expect("UTF-8"),
        terminal: unpainted(&terminal),
        raw: terminal,
        window: options.window,
        before: Some(before),
        after,
        stamps,
    }
}

#[test]
fn an_answer_typed_at_the_pty_reaches_a_command_whose_standard_input_is_that_terminal() {
    let mut command = Command::new("/bin/sh");
    command.env_clear().args([
        "-c",
        "[ -t 0 ] || exit 3; printf '\\033[1m\\033[2Kname?\\033[0m\\n' >&2; read line; echo \"got $line\" >&2",
    ]);
    let talk = converse(
        command,
        vec![
            Step::Wait("name?\n"),
            Step::Type("hello"),
            Step::Wait("got hello\n"),
        ],
        Duration::from_secs(20),
    );
    assert_eq!((talk.code, talk.signal), (Some(0), None), "{talk:?}");
    let echo = talk.terminal.find("hello\n").expect("the echo");
    let line = talk
        .terminal
        .find("got hello\n")
        .expect("the line it printed");
    assert!(echo < line, "{:?}", talk.terminal);
    assert!(
        talk.terminal.starts_with("\x1b[2Kname?\n"),
        "{:?}",
        talk.terminal
    );
}

#[test]
fn the_end_of_input_and_an_interrupt_each_end_a_command_that_waits_at_the_pty() {
    let mut cat = Command::new("/bin/cat");
    cat.env_clear();
    let talk = converse(cat, vec![Step::End], Duration::from_secs(20));
    assert_eq!((talk.code, talk.signal), (Some(0), None), "{talk:?}");
    let mut sleep = Command::new("/bin/sleep");
    sleep.env_clear().arg("37");
    let talk = converse(sleep, vec![Step::Interrupt], Duration::from_secs(20));
    assert_eq!((talk.code, talk.signal), (None, Some(2)), "{talk:?}");
}

#[test]
fn a_text_that_never_comes_ends_the_command_and_fails_the_test() {
    let mut command = Command::new("/bin/sh");
    command
        .env_clear()
        .args(["-c", "echo pid=$$ >&2; exec /bin/sleep 37"]);
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        converse(
            command,
            vec![Step::Wait("never\n")],
            Duration::from_millis(500),
        )
    }))
    .expect_err("a wait that is not met fails the test");
    let message = failure
        .downcast_ref::<String>()
        .expect("a formatted panic message");
    assert!(
        message.contains("no \"never\\n\" came within 500ms"),
        "{message}"
    );
    let gone = |message: &str| {
        let pid = message
            .split("pid=")
            .nth(1)
            .and_then(|rest| rest.split("\\n").next())
            .expect("the terminal held the command's pid");
        for _ in 0..50 {
            let alive = Command::new("/bin/kill")
                .args(["-0", pid])
                .stderr(Stdio::null())
                .status()
                .expect("kill runs");
            if !alive.success() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        panic!("process {pid} is still running");
    };
    gone(message);

    let scratch = super::scratch::Scratch::new("tty_fifo");
    let fifo = scratch.dir.join("held");
    let made = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo");
    let mut watcher = OpenOptions::new()
        .read(true)
        .custom_flags(OFlags::NONBLOCK.bits() as i32)
        .open(&fifo)
        .expect("the reading end");
    let mut holder = Command::new("/bin/sh");
    holder.env_clear().args([
        "-c",
        "exec 3>\"$1\"; /bin/sleep 37 & echo pid=$! >&2",
        "sh",
        fifo.to_str().expect("UTF-8"),
    ]);
    let started = Instant::now();
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        converse(holder, vec![], Duration::from_millis(500))
    }))
    .expect_err("a descendant that holds standard output fails the test");
    let message = failure
        .downcast_ref::<String>()
        .expect("a formatted panic message");
    assert!(
        message.contains("standard output was still open after 500ms"),
        "{message}"
    );
    assert!(started.elapsed() < Duration::from_secs(10), "{message}");
    assert!(
        message.contains("pid="),
        "the holder had opened the fifo: {message}"
    );
    for _ in 0..50 {
        match watcher.read(&mut [0u8; 1]) {
            Ok(0) => return,
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("reading the fifo: {error}"),
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("the descendant still holds the fifo: {message}");
}

fn stty() -> std::path::PathBuf {
    bilbo_programs::find_on_test_path("stty").expect("stty is on the test's PATH")
}

fn shell(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.env_clear().args(["-c", script]);
    command
}

fn with_stty(script: &str) -> Command {
    let mut command = shell(script);
    command.args(["sh"]).arg(stty());
    command
}

#[test]
fn the_raw_bytes_and_the_plain_view_are_both_kept() {
    let talk = converse(
        shell("printf '\\033[1mbold\\033[0m\\n' >&2"),
        vec![Step::Wait("bold\n")],
        Duration::from_secs(20),
    );
    assert_eq!(talk.raw, b"\x1b[1mbold\x1b[0m\r\n");
    assert_eq!(talk.terminal, "bold\n");
}

#[test]
fn bytes_typed_as_they_are_reach_a_command_with_no_echo() {
    let talk = converse(
        with_stty(
            "\"$1\" -echo; echo ready >&2; IFS= read -r a; IFS= read -r b; printf '%s|%s' \"$a\" \"$b\"",
        ),
        vec![
            Step::Wait("ready\n"),
            Step::Bytes(b"ab\r"),
            Step::Bytes(b"cd\r"),
        ],
        Duration::from_secs(20),
    );
    assert_eq!((talk.code, talk.signal), (Some(0), None), "{talk:?}");
    assert_eq!(talk.piped, "ab|cd");
    assert!(
        !talk.terminal.contains("ab") && !talk.terminal.contains("cd"),
        "{:?}",
        talk.terminal
    );
}

#[test]
fn a_window_size_given_by_the_test_is_the_commands() {
    let talk = converse_in(
        with_stty("\"$1\" size >&2"),
        vec![],
        Duration::from_secs(20),
        Options {
            window: Some(Window { rows: 12, cols: 41 }),
            ..Options::default()
        },
    );
    assert_eq!(talk.terminal, "12 41\n");
}

#[test]
fn a_wait_for_a_screen_is_not_met_by_rows_of_two_frames() {
    let script = "printf 'aaa' >&2; /bin/sleep 0.4; printf '\\r\\033[2Kbbb\\n' >&2; /bin/sleep 3";
    let talk = converse(
        shell(script),
        vec![Step::Screen(&["bbb"])],
        Duration::from_secs(20),
    );
    assert_eq!(talk.screen().rows[0], "bbb");
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        converse(
            shell(script),
            vec![Step::Screen(&["aaa", "bbb"])],
            Duration::from_millis(1500),
        )
    }))
    .expect_err("rows of two frames never meet one wait");
    let message = failure
        .downcast_ref::<String>()
        .expect("a formatted panic message");
    assert!(
        message.contains("no screen held [\"aaa\", \"bbb\"] together within 1.5s"),
        "{message}"
    );
}

#[test]
fn a_hang_up_ends_a_command_that_reads_the_terminal() {
    let talk = converse(
        shell("echo asking >&2; IFS= read -r line; echo ended"),
        vec![Step::Wait("asking\n"), Step::HangUp],
        Duration::from_secs(20),
    );
    assert_eq!((talk.code, talk.signal), (Some(0), None), "{talk:?}");
    assert_eq!(talk.piped, "ended\n");
    assert_eq!(talk.after, None);
}

#[test]
fn the_attributes_are_read_before_and_after() {
    let talk = converse(shell("echo hi >&2"), vec![], Duration::from_secs(20));
    assert!(talk.before.is_some());
    assert_eq!(talk.before, talk.after);
    let changed = converse(with_stty("\"$1\" -echo"), vec![], Duration::from_secs(20));
    assert_ne!(changed.before, changed.after);
}

const FIRST_NOTE: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE";
const SECOND_NOTE: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DF";

#[test]
fn forget_tag_and_the_dry_run_print_their_plain_bytes_on_an_agents_terminal() {
    let scratch = super::scratch::Scratch::new("tty_agent_plain");
    for (file, id) in [("a.md", FIRST_NOTE), ("b.md", SECOND_NOTE)] {
        scratch.write(
            file,
            &format!("---\nid: {id}\n---\n# {file}\n\nSeville marmalade ripens.\n"),
        );
    }
    let kept = scratch.run(&["remember", &scratch.path("notes")]);
    assert_eq!(kept.code, 0, "{}", kept.stderr);
    let tagged = scratch.run(&["tag", FIRST_NOTE, "--add", "garden"]);
    assert_eq!(tagged.code, 0, "{}", tagged.stderr);

    let plain = |args: &[&str]| {
        let seen = on_a_terminal(&scratch, args, true);
        assert!(
            !seen.terminal.contains('\u{1b}') && !seen.terminal.contains(['◆', '◇', '○', '▲']),
            "{args:?}: {:?}",
            seen.terminal
        );
        seen
    };
    let list = plain(&["tag"]);
    assert_eq!(list.terminal, "tag:garden\t1 entries\tmarkdown 1\n");
    let entries = plain(&["tag", "tag:garden"]);
    assert!(
        entries
            .terminal
            .starts_with(&format!("{FIRST_NOTE}\tmarkdown\tfile:")),
        "{:?}",
        entries.terminal
    );
    assert!(
        entries.terminal.ends_with("\tperson\n"),
        "{:?}",
        entries.terminal
    );
    let changed = plain(&["tag", SECOND_NOTE, "--add", "garden"]);
    assert_eq!(changed.terminal, "changed 1, unchanged 0\n");
    let forgotten = plain(&["forget", FIRST_NOTE]);
    assert_eq!(
        forgotten.terminal,
        "forgotten 1, belonging 0, unchanged 0\n"
    );

    let program = "/bin/c\u{1b}[2Jlaude";
    scratch.config(&super::scratch::closed(
        "derive.enabled = true\nllm.provider = \"anthropic\"\nderive.in = [\"notes\"]\nllm.anthropic.model = \"claude-test-1\"\nllm.anthropic.via = \"tool\"\nllm.anthropic.tool.program = \"/bin/c\\u001b[2Jlaude\"\n",
    ));
    let piped = scratch.run(&["derive", "--dry-run"]);
    assert_eq!(piped.code, 0, "{}", piped.stderr);
    assert!(piped.stdout.contains(program), "{:?}", piped.stdout);
    let dry = plain(&["derive", "--dry-run"]);
    assert!(
        dry.terminal.contains("c\\u{1b}[2Jlaude"),
        "{:?}",
        dry.terminal
    );
    assert_eq!(dry.code, 0);
    assert_eq!(
        dry.terminal,
        piped.stdout.replace('\u{1b}', "\\u{1b}"),
        "an agent's terminal gets the piped lines with the escape written out"
    );
    let person = on_a_terminal(&scratch, &["derive", "--dry-run"], false);
    assert!(
        !person.terminal.contains("\u{1b}[2J"),
        "{:?}",
        person.terminal
    );
    assert!(
        person.terminal.contains("c\\u{1b}[2Jlaude"),
        "{:?}",
        person.terminal
    );
    assert!(
        person.terminal.contains('\u{1b}'),
        "a person's view is painted"
    );
}

#[test]
fn a_reindex_of_a_store_never_written_says_nothing_is_kept_yet_each_time() {
    let scratch = super::scratch::Scratch::new("tty_reindex_empty");
    for _ in 0..2 {
        let seen = on_a_terminal(&scratch, &["reindex"], false);
        assert_eq!(seen.code, 0, "{}", seen.piped);
        assert!(
            seen.terminal
                .starts_with("\x1b[2m○\x1b[22m  nothing to index: nothing is kept yet\n"),
            "{:?}",
            seen.terminal
        );
    }
}

const TO_THE_PATH: &[u8] = b"\x1b[B\x1b[B\r";
const TO_THE_EDITOR: &[u8] = b"\x1b[B\r";
const ENTER: &[u8] = b"\r";
const ESCAPE_KEY: &[u8] = b"\x1b";
const WHAT: &str = "What should bilbo keep?";
const WHICH: &str = "Which file or folder?";

fn at_the_prompt(
    scratch: &super::scratch::Scratch,
    extra: &[(&str, &str)],
    steps: Vec<Step<'_>>,
) -> Talk {
    let mut command = Command::new(binary());
    command
        .env_clear()
        .envs(ENV)
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .envs(extra.iter().copied())
        .arg("remember");
    converse(command, steps, Duration::from_secs(60))
}

fn nothing_is_kept(scratch: &super::scratch::Scratch) {
    assert!(
        !std::path::Path::new(&scratch.path("store")).exists(),
        "a store was made"
    );
    assert!(
        !std::path::Path::new(&scratch.path("state/bilbo/open.seg")).exists(),
        "a record was kept"
    );
}

fn read_entry(scratch: &super::scratch::Scratch, entry: &str, records: usize) -> (String, String) {
    let read = scratch.run(&["read", entry]);
    assert_eq!(read.code, 0, "{}", read.stderr);
    assert!(
        read.stdout
            .lines()
            .any(|line| line == format!("records: {records}")),
        "{}",
        read.stdout
    );
    let text = scratch.run(&["read", &format!("{entry}#r1-{records}")]);
    assert_eq!(text.code, 0, "{}", text.stderr);
    let (header, rest) = text.stdout.split_once('\n').expect("a header line");
    let trailer = rest.rfind("end: ").expect("a trailer");
    (header.to_owned(), rest[..trailer].to_owned())
}

fn kept(scratch: &super::scratch::Scratch, word: &str, records: usize) -> (String, String) {
    let found = scratch.run(&["recall", "--", word]);
    assert_eq!(found.code, 0, "{}", found.stderr);
    let entry = super::recall::hit_refs(&found.stdout)
        .first()
        .and_then(|reference| reference.split('#').next())
        .expect("a hit")
        .to_owned();
    read_entry(scratch, &entry, records)
}

fn reported_id(talk: &Talk) -> String {
    one_line(&talk.terminal)
        .split("kept the note as ")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .expect("the id the keep reported")
        .to_owned()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn a_bare_remember_at_a_terminal_asks_on_the_rail() {
    let scratch = super::scratch::Scratch::new("prompt-rail");
    std::fs::create_dir_all(scratch.dir.join("home")).expect("home");
    std::fs::write(
        scratch.dir.join("home/garden.md"),
        "# Garden\n\nThe beet seeds are in the drawer.\n",
    )
    .expect("a file");
    let talk = at_the_prompt(
        &scratch,
        &[],
        vec![
            Step::Look(Look {
                shows: &[
                    "┌  bilbo remember",
                    WHAT,
                    "◉ A note typed here",
                    "○ A file or folder",
                    "↑↓ move · Enter choose · Esc cancel",
                ],
                ..Look::default()
            }),
            Step::Bytes(TO_THE_PATH),
            Step::Look(Look {
                shows: &[WHICH, "Enter keep · Esc cancel"],
                lacks: &["↑↓ move"],
                ..Look::default()
            }),
            Step::Bytes(b"~/garden.md"),
            Step::Look(Look {
                shows: &["│  ~/garden.md", "Enter keep · Esc clear"],
                ..Look::default()
            }),
            Step::Bytes(ENTER),
        ],
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let screen = talk.screen();
    let rows: Vec<&str> = screen
        .rows
        .iter()
        .map(|row| row.trim_end())
        .filter(|row| !row.is_empty())
        .collect();
    assert_eq!(
        rows[rows.len().saturating_sub(10)..]
            .iter()
            .copied()
            .filter(|row| row.starts_with(['┌', '│', '◇', '└']))
            .collect::<Vec<_>>(),
        [
            "┌  bilbo remember",
            "│",
            "◇  What should bilbo keep?",
            "│  A file or folder",
            "│",
            "◇  Which file or folder?",
            "│  ~/garden.md",
            "│",
            "└  Keeping ~/garden.md.",
        ],
        "{rows:?}"
    );
    assert!(
        talk.piped.starts_with("new 1, appended 0, "),
        "{}",
        talk.piped
    );
    let (header, body) = kept(&scratch, "beet", 3);
    assert!(header.starts_with("#r1-3 "), "{header}");
    assert_eq!(body, "\nThe beet seeds are in the drawer.\n");
}

#[test]
fn a_forgotten_file_named_at_the_prompt_is_brought_back() {
    let scratch = super::scratch::Scratch::new("prompt-way-back");
    std::fs::create_dir_all(scratch.dir.join("home")).expect("home");
    let file = scratch.dir.join("home/garden.md");
    std::fs::write(&file, "# Garden\n\nThe beet seeds are in the drawer.\n").expect("a file");
    let path = file.to_str().expect("UTF-8");
    let kept = scratch.run(&["remember", path]);
    assert_eq!(kept.code, 0, "{}", kept.stderr);
    let found = scratch.run(&["recall", "--", "beet"]);
    let entry = super::recall::hit_refs(&found.stdout)
        .first()
        .and_then(|reference| reference.split('#').next())
        .expect("a hit")
        .to_owned();
    let id = scratch
        .run(&["read", &entry])
        .stdout
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("bilbo:"))
        .expect("an id line")
        .to_owned();
    assert_eq!(scratch.run(&["forget", &id]).code, 0);

    let talk = at_the_prompt(
        &scratch,
        &[],
        vec![
            Step::Wait(WHAT),
            Step::Bytes(TO_THE_PATH),
            Step::Wait(WHICH),
            Step::Bytes(b"~/garden.md"),
            Step::Bytes(ENTER),
        ],
    );

    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let said = one_line(&talk.terminal);
    assert!(
        said.contains(&format!(
            "kept ~/garden.md again: its entry {id} was forgotten"
        )),
        "{said}"
    );
    let later = scratch.run(&["remember", path]);
    assert_eq!(later.code, 0, "{}", later.stderr);
    assert!(later.stdout.contains("unchanged 1"), "{}", later.stdout);
    assert!(!later.stderr.contains("again"), "{}", later.stderr);
}

#[test]
fn a_held_file_typed_at_the_prompt_is_refused_as_on_the_command_line() {
    let scratch = super::scratch::Scratch::new("prompt-held");
    std::fs::create_dir_all(scratch.dir.join("home")).expect("home");
    let page = scratch.dir.join("home/page.html");
    std::fs::write(&page, "<h1>Beds</h1><p>Soil.</p>").expect("a page");
    let looked = scratch.run(&[
        "remember",
        page.to_str().expect("UTF-8"),
        "--origin",
        "https://example.org/beds",
        "--look",
    ]);
    assert_eq!(looked.code, 0, "{}", looked.stderr);
    let capture = looked
        .stdout
        .lines()
        .find_map(|line| line.strip_prefix("capture: "))
        .expect("a capture line")
        .to_owned();
    let folder = std::path::Path::new(&capture)
        .parent()
        .expect("a folder")
        .to_owned();
    let outside = scratch.dir.join("home/outside.md");
    std::fs::write(&outside, "# Outside\n\nKept nowhere.\n").expect("a file");
    let link = folder.join("outside.md");
    std::os::unix::fs::symlink(&outside, &link).expect("a link");

    let walk = |typed: &str| {
        at_the_prompt(
            &scratch,
            &[],
            vec![
                Step::Wait(WHAT),
                Step::Bytes(TO_THE_PATH),
                Step::Wait(WHICH),
                Step::Bytes(typed.as_bytes()),
                Step::Bytes(ENTER),
            ],
        )
    };
    let talk = walk(link.to_str().expect("UTF-8"));
    assert_eq!(
        (talk.code, talk.signal),
        (Some(1), None),
        "{}",
        talk.terminal
    );
    let said = one_line(&talk.terminal);
    assert!(
        said.contains("is no capture of a look: --lines takes the path a look printed"),
        "{said}"
    );
    let later = scratch.run(&["remember", outside.to_str().expect("UTF-8")]);
    assert_eq!(later.code, 0, "{}", later.stderr);
    assert!(later.stdout.contains("new 1"), "{}", later.stdout);

    let talk = walk(&capture);
    assert_eq!(
        (talk.code, talk.signal),
        (Some(1), None),
        "{}",
        talk.terminal
    );
    let said = one_line(&talk.terminal);
    assert!(
        said.contains("is a capture a look holds: --lines <ranges> keeps its lines"),
        "{said}"
    );
}

#[test]
fn a_bare_remember_cancelled_keeps_nothing() {
    for answered in [false, true] {
        let scratch = super::scratch::Scratch::new("prompt-cancel");
        let mut steps = vec![Step::Wait(WHAT)];
        if answered {
            steps.push(Step::Bytes(TO_THE_PATH));
            steps.push(Step::Wait(WHICH));
            steps.push(Step::Bytes(b"ab"));
            steps.push(Step::Look(Look {
                shows: &["│  ab", "Esc clear"],
                ..Look::default()
            }));
            steps.push(Step::Bytes(ESCAPE_KEY));
            steps.push(Step::Look(Look {
                shows: &["Esc cancel"],
                ..Look::default()
            }));
        }
        steps.push(Step::Bytes(ESCAPE_KEY));
        let talk = at_the_prompt(&scratch, &[], steps);
        assert_eq!(
            (talk.code, talk.signal),
            (Some(0), None),
            "{}",
            talk.terminal
        );
        assert!(
            talk.terminal.contains("└  Nothing kept."),
            "{}",
            talk.terminal
        );
        assert_eq!(talk.piped, "");
        nothing_is_kept(&scratch);
    }
}

#[test]
fn a_hang_up_at_the_question_keeps_nothing() {
    let scratch = super::scratch::Scratch::new("prompt-hang-up");
    let talk = at_the_prompt(&scratch, &[], vec![Step::Wait(WHAT), Step::HangUp]);
    assert_eq!(talk.code, Some(0));
    assert_eq!(talk.piped, "");
    nothing_is_kept(&scratch);
    let scratch = super::scratch::Scratch::new("prompt-hang-up-path");
    let talk = at_the_prompt(
        &scratch,
        &[],
        vec![
            Step::Wait(WHAT),
            Step::Bytes(TO_THE_PATH),
            Step::Wait(WHICH),
            Step::HangUp,
        ],
    );
    assert_eq!(talk.code, Some(0));
    assert_eq!(talk.piped, "");
    nothing_is_kept(&scratch);
}

#[test]
fn a_typed_note_through_the_prompt_is_kept() {
    let scratch = super::scratch::Scratch::new("prompt-typed");
    let talk = at_the_prompt(
        &scratch,
        &[],
        vec![
            Step::Wait(WHAT),
            Step::Bytes(ENTER),
            Step::Wait("Type the note, then Ctrl-D on a line of its own."),
            Step::Bytes(b"The beet seeds are in the drawer.\nA second line.\n"),
            Step::End,
        ],
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    assert!(talk.piped.starts_with("new 1, "), "{}", talk.piped);
    assert_eq!(
        kept(&scratch, "beet", 1).1,
        "The beet seeds are in the drawer.\nA second line.\n"
    );
}

#[test]
fn letters_typed_with_the_accepting_enter_are_never_shown_and_the_note_is_what_follows() {
    let scratch = super::scratch::Scratch::new("prompt-tail");
    let talk = at_the_prompt(
        &scratch,
        &[],
        vec![
            Step::Wait(WHAT),
            Step::Bytes(b"\rbeet"),
            Step::Wait("Type the note, then Ctrl-D on a line of its own."),
            Step::Bytes(b"seeds\n"),
            Step::End,
        ],
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    assert!(
        !String::from_utf8_lossy(&talk.raw).contains("beet"),
        "{}",
        talk.terminal
    );
    let id = reported_id(&talk);
    let (_, body) = read_entry(&scratch, &id, 1);
    let allowed: Vec<String> = ["beet", "eet", "et", "t", ""]
        .iter()
        .map(|suffix| format!("{suffix}seeds\n"))
        .collect();
    assert!(
        allowed.contains(&body),
        "the note is what followed the line, after any suffix of `beet` the terminal had not yet handed over: {body:?}"
    );
}

#[test]
fn the_editor_gets_the_terminal_as_it_was_found() {
    let scratch = super::scratch::Scratch::new("prompt-editor");
    let script = scratch.dir.join("editor.sh");
    let marker = scratch.dir.join("editor-saw");
    std::fs::write(
        &script,
        "#!/bin/sh\nif stty -a > \"$MARKER\"; then echo ok > \"$MARKER.status\"; else echo failed > \"$MARKER.status\"; fi\nprintf 'The beet seeds were written in the editor.\\n' > \"$1\"\n",
    )
    .expect("a script");
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("a mode");
    }
    let before_marker = scratch.dir.join("terminal-before");
    let mut command = Command::new("/bin/sh");
    command
        .env_clear()
        .envs(ENV)
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .env("EDITOR", &script)
        .env("MARKER", &marker)
        .env("BEFORE", &before_marker)
        .args(["-c", "stty -a > \"$BEFORE\" || exit 7; exec \"$0\" \"$@\""])
        .arg(binary())
        .arg("remember");
    let talk = converse(
        command,
        vec![Step::Wait(WHAT), Step::Bytes(TO_THE_EDITOR)],
        Duration::from_secs(60),
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    assert!(
        talk.terminal.contains("└  Opening the editor."),
        "{}",
        talk.terminal
    );
    assert_eq!(
        std::fs::read_to_string(format!("{}.status", marker.display()))
            .expect("the script ran")
            .trim(),
        "ok",
        "the probe read the terminal it inherited"
    );
    let seen = std::fs::read_to_string(&marker).expect("the attributes the editor saw");
    let found = std::fs::read_to_string(&before_marker).expect("the attributes before the launch");
    assert!(
        !found.trim().is_empty(),
        "the probe before the launch read the pty"
    );
    let settled = |text: &str| text.replace(" -pendin", "").replace(" pendin", "");
    assert_eq!(
        settled(&seen),
        settled(&found),
        "the editor saw the pty's whole settings as they were before the launch, but for the transient retype flag"
    );
    assert_eq!(
        kept(&scratch, "beet", 1).1,
        "The beet seeds were written in the editor.\n"
    );
}

#[test]
fn the_editor_answer_with_no_editor_is_the_editors_error() {
    let scratch = super::scratch::Scratch::new("prompt-no-editor");
    let talk = at_the_prompt(
        &scratch,
        &[],
        vec![Step::Wait(WHAT), Step::Bytes(TO_THE_EDITOR)],
    );
    assert_eq!(talk.code, Some(2), "{}", talk.terminal);
    assert!(
        one_line(&talk.terminal)
            .contains("--edit needs an editor: set remember.editor, VISUAL or EDITOR"),
        "{}",
        talk.terminal
    );
    nothing_is_kept(&scratch);
}

fn remembered_note(scratch: &super::scratch::Scratch) {
    scratch.write("a.md", "# Garden\n\nThe beet seeds are in the drawer.\n");
    let kept = scratch.run(&["remember", &scratch.path("notes")]);
    assert_eq!(kept.code, 0, "{}", kept.stderr);
}

#[test]
fn a_long_run_spins_and_leaves_no_line() {
    let scratch = super::scratch::Scratch::new("spin-reindex");
    remembered_note(&scratch);
    let mut command = Command::new(binary());
    command
        .env_clear()
        .envs(ENV)
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .env("BILBO_TERMINAL_SPIN_AFTER", "0ms")
        .arg("reindex");
    let state = scratch.path("state/bilbo");
    let lock = File::open(format!("{state}/store.lock")).expect("the lock file");
    lock.lock().expect("hold the store");
    let writer = File::open(format!("{state}/store.writer")).expect("the writer's lock file");
    writer.lock().expect("as a writer does");
    let release = || {
        writer.unlock().expect("release");
        lock.unlock().expect("release");
    };
    let talk = converse_in(
        command,
        vec![
            Step::Screen(&["rebuilding the catalog"]),
            Step::Do(&release),
        ],
        Duration::from_secs(60),
        Options {
            all_on_the_pty: true,
            ..Options::default()
        },
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let raw = String::from_utf8_lossy(&talk.raw).into_owned();
    let phase = raw
        .find("  rebuilding the catalog")
        .expect("the live frame of the held run");
    assert!(
        ['◒', '◐', '◓', '◑']
            .iter()
            .any(|glyph| raw[..phase].ends_with(&format!("{glyph}\x1b[39m"))),
        "a frame is a turning mark and the phase: {raw:?}"
    );
    assert!(
        raw[phase..].contains("\x1b[2K"),
        "the line is erased after the frame: {raw:?}"
    );
    let rows = talk.screen().rows;
    let shown: Vec<&String> = rows.iter().filter(|row| !row.trim().is_empty()).collect();
    assert!(
        shown.iter().any(|row| row.contains("indexed 1 entry")),
        "the summary's headline stands on the screen: {shown:?}"
    );
    assert!(
        shown
            .iter()
            .all(|row| !row.contains("rebuilding") && !row.contains("indexing")),
        "{shown:?}"
    );
}

#[test]
fn a_run_with_a_piped_standard_error_spins_nothing() {
    let scratch = super::scratch::Scratch::new("spin-piped");
    remembered_note(&scratch);
    let mut command = Command::new(binary());
    command
        .env_clear()
        .envs(ENV)
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .env("BILBO_TERMINAL_SPIN_AFTER", "0ms")
        .arg("reindex");
    let talk = converse_in(
        command,
        Vec::new(),
        Duration::from_secs(60),
        Options {
            all_on_the_pty: true,
            stderr_to_a_pipe: true,
            ..Options::default()
        },
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.piped_err
    );
    assert_eq!(talk.piped_err, "", "standard error, byte for byte");
    assert_eq!(talk.piped, "", "standard output is the terminal");
    assert!(
        !talk.terminal.contains('\x1b') || !talk.terminal.contains("rebuilding"),
        "no frame of progress: {:?}",
        talk.terminal
    );
    let rows = talk.screen().rows;
    let shown: Vec<&str> = rows
        .iter()
        .map(|row| row.trim_end())
        .filter(|row| !row.is_empty())
        .collect();
    assert_eq!(shown.len(), 3, "{shown:?}");
    assert_eq!(&shown[..2], ["◆  indexed 1 entry", "   1 chunk"]);
    assert!(
        shown[2].starts_with("   ") && shown[2].contains(" index in "),
        "{shown:?}"
    );
}

const GLYPHS: [char; 4] = ['◒', '◐', '◓', '◑'];

struct Held<'a> {
    envs: &'a [(&'a str, &'a str)],
    args: &'a [&'a str],
    note: bool,
    live: Option<&'a str>,
    pause: Duration,
}

fn held_at_the_store_lock(scratch: &super::scratch::Scratch, held: &Held<'_>) -> (Talk, Instant) {
    let mut command = Command::new(binary());
    command
        .env_clear()
        .envs(ENV)
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .envs(held.envs.iter().copied())
        .args(held.args);
    let state = scratch.path("state/bilbo");
    let lock = File::open(format!("{state}/store.lock")).expect("the lock file");
    lock.lock().expect("hold the store");
    let writer = File::open(format!("{state}/store.writer")).expect("the writer's lock file");
    writer.lock().expect("as a writer does");
    let release = || {
        writer.unlock().expect("release");
        lock.unlock().expect("release");
    };
    let pause = || thread::sleep(held.pause);
    let live: Vec<&str> = held.live.into_iter().collect();
    let mut steps: Vec<Step<'_>> = Vec::new();
    if held.note {
        steps.push(Step::Type("a note typed at the terminal"));
        steps.push(Step::End);
    }
    steps.push(Step::Wait(
        "waiting for another bilbo to finish writing the store",
    ));
    if !live.is_empty() {
        steps.push(Step::Screen(&live));
    }
    steps.push(Step::Do(&pause));
    steps.push(Step::Do(&release));
    let spawned = Instant::now();
    let talk = converse_in(
        command,
        steps,
        Duration::from_secs(60),
        Options {
            all_on_the_pty: true,
            ..Options::default()
        },
    );
    (talk, spawned)
}

fn frames_of(raw: &str, phase: &str) -> usize {
    GLYPHS
        .iter()
        .map(|glyph| raw.matches(&format!("{glyph}\x1b[39m  {phase}")).count())
        .sum()
}

#[test]
fn remember_of_a_folder_held_at_the_lock_shows_a_live_frame_and_a_note_shows_none() {
    let scratch = super::scratch::Scratch::new("spin-remember-folder");
    remembered_note(&scratch);
    scratch.write("b.md", "# Beds\n\nThe leeks are in the north bed.\n");
    let folder = scratch.path("notes");
    let (talk, _) = held_at_the_store_lock(
        &scratch,
        &Held {
            envs: &[("BILBO_TERMINAL_SPIN_AFTER", "0ms")],
            args: &["remember", &folder],
            note: false,
            live: Some("keeping 2 files"),
            pause: Duration::ZERO,
        },
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let raw = String::from_utf8_lossy(&talk.raw).into_owned();
    assert!(
        frames_of(&raw, "keeping 2 files") >= 1,
        "a frame of the held run: {raw:?}"
    );

    let noted = super::scratch::Scratch::new("spin-remember-note");
    remembered_note(&noted);
    let (talk, _) = held_at_the_store_lock(
        &noted,
        &Held {
            envs: &[("BILBO_TERMINAL_SPIN_AFTER", "0ms")],
            args: &["remember", "-"],
            note: true,
            live: None,
            pause: Duration::from_millis(1500),
        },
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let raw = String::from_utf8_lossy(&talk.raw).into_owned();
    assert!(
        GLYPHS
            .iter()
            .all(|glyph| !raw.contains(&format!("{glyph}\x1b[39m  "))),
        "a note shows no frame: {raw:?}"
    );
}

#[test]
fn a_frame_shows_with_the_wait_at_0ms_and_none_with_it_at_1m_while_held() {
    let late = super::scratch::Scratch::new("spin-after");
    remembered_note(&late);
    let (talk, spawned) = held_at_the_store_lock(
        &late,
        &Held {
            envs: &[("BILBO_TERMINAL_SPIN_AFTER", "1m")],
            args: &["reindex"],
            note: false,
            live: None,
            pause: Duration::from_millis(1500),
        },
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let (watched, seen) = talk.stamps[0];
    if watched < spawned + Duration::from_secs(60) {
        let before_the_wait = String::from_utf8_lossy(&talk.raw[..seen]).into_owned();
        assert_eq!(
            frames_of(&before_the_wait, "rebuilding the catalog"),
            0,
            "no frame in what the held run had drawn before a minute: {before_the_wait:?}"
        );
    }

    let prompt = super::scratch::Scratch::new("spin-after-zero");
    remembered_note(&prompt);
    let (talk, _) = held_at_the_store_lock(
        &prompt,
        &Held {
            envs: &[("BILBO_TERMINAL_SPIN_AFTER", "0ms")],
            args: &["reindex"],
            note: false,
            live: Some("rebuilding the catalog"),
            pause: Duration::ZERO,
        },
    );
    assert_eq!(
        (talk.code, talk.signal),
        (Some(0), None),
        "{}",
        talk.terminal
    );
    let raw = String::from_utf8_lossy(&talk.raw).into_owned();
    assert!(
        frames_of(&raw, "rebuilding the catalog") >= 1,
        "a frame at once with the wait at 0ms: {raw:?}"
    );
}

#[test]
fn a_bare_cite_at_a_terminal_is_a_usage_error_at_once() {
    let scratch = super::scratch::Scratch::new("tty_cite_bare");
    let mut command = Command::new(binary());
    command
        .env_clear()
        .envs(ENV)
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .arg("cite");

    let talk = converse(command, Vec::new(), Duration::from_secs(20));

    assert_eq!((talk.code, talk.signal), (Some(2), None), "{talk:?}");
    assert_eq!(talk.piped, "");
    let rows = talk.screen().rows;
    assert_eq!(
        rows.first().map(|row| row.trim_end()),
        Some("\u{25a0}  missing <file> or -"),
        "{rows:?}"
    );
}

#[test]
fn cite_dash_at_a_terminal_reads_what_is_typed_to_the_end_of_input() {
    let scratch = super::scratch::remembered("tty_cite_dash");
    let mut command = Command::new(binary());
    command
        .env_clear()
        .envs(ENV)
        .envs(
            scratch
                .env()
                .iter()
                .map(|(name, value)| (*name, value.as_str())),
        )
        .args(["cite", "-"]);
    let id = "01JC5Q3V7XKM4P8R2T6W9YB0DG";
    let line = "A note with every kind of section a reader meets.";
    let cited = format!("bilbo:{id}#r8-11 \"{line}\"");

    let talk = converse(
        command,
        vec![
            Step::Type("Nothing is cited here."),
            Step::Type(&cited),
            Step::End,
        ],
        Duration::from_secs(20),
    );

    assert_eq!((talk.code, talk.signal), (Some(0), None), "{talk:?}");
    assert_eq!(
        talk.piped,
        format!("2\tok\t{id}#r8-11\t#r10\nchecked 1, ok 1, elsewhere 0, failed 0\n")
    );
}
