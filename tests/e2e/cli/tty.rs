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

fn capture_within(mut command: Command, tty: &Tty, other: Stdio, deadline: Duration) -> Seen {
    command.stdin(Stdio::null());
    let (master, slave) = open_pty();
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
        "\x1b[31m■\x1b[39m  unknown verb 'frob'; the verbs are remember, refresh, recall, digest, read, tag, forget, reindex, derive, config, setup\n   \x1b[2msee\x1b[22m \x1b[36mbilbo --help\x1b[39m\n"
    );
}

#[test]
fn an_error_on_a_piped_stderr_is_plain_while_a_terminal_stdout_is_untouched() {
    let seen = run(&["frob"], &Tty::Stdout);
    assert_eq!(seen.code, 2);
    assert_eq!(seen.terminal, "");
    assert_eq!(
        seen.piped,
        "bilbo: unknown verb 'frob'; the verbs are remember, refresh, recall, digest, read, tag, forget, reindex, derive, config, setup\nbilbo: see 'bilbo --help'\n"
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
        "\x1b[31m■\x1b[39m  missing <file|folder>, - or --edit; bilbo refresh keeps every follow\n   \x1b[2musage: bilbo remember <file|folder> [--kind <kind>] [--tag <tag>]...\x1b[22m\n   \x1b[2m       [--follow]\x1b[22m\n   \x1b[2m       bilbo remember - [--tag <tag>]...\x1b[22m\n   \x1b[2m       bilbo remember --edit [--tag <tag>]...\x1b[22m\n   \x1b[2m       bilbo remember\x1b[22m\n   \x1b[2msee\x1b[22m \x1b[36mbilbo remember --help\x1b[39m\n"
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
            "\x1b[31m\u{25a0}\x1b[39m  2 steps failed: refresh-timer, derive-timer; bilbo setup tries them again\n",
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

pub(crate) enum Step<'a> {
    Wait(&'a str),
    Type(&'a str),
    End,
    Interrupt,
    Do(&'a mut dyn FnMut()),
}

#[derive(Debug)]
pub(crate) struct Talk {
    pub(crate) code: Option<i32>,
    pub(crate) signal: Option<i32>,
    pub(crate) piped: String,
    pub(crate) terminal: String,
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

pub(crate) fn converse(mut command: Command, steps: Vec<Step<'_>>, bound: Duration) -> Talk {
    let (master, slave) = open_pty();
    let on_terminal = || Stdio::from(slave.try_clone().expect("a slave handle"));
    command
        .stdin(on_terminal())
        .stderr(on_terminal())
        .stdout(Stdio::piped())
        .process_group(0);
    let mut child = command.spawn().expect("the command starts");
    drop(command);
    let pipe = child.stdout.take();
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
    for step in steps {
        match step {
            Step::Wait(text) => loop {
                drain(&master, &mut terminal, Duration::from_millis(20));
                let view = unpainted(&terminal);
                if let Some(at) = view.get(from..).and_then(|rest| rest.find(text)) {
                    from += at + text.len();
                    break;
                }
                if ended(&child) {
                    drain(&master, &mut terminal, Duration::from_millis(20));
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
            Step::Type(line) => typed(&master, format!("{line}\n").as_bytes()),
            Step::End => typed(&master, &[4]),
            Step::Interrupt => {
                rustix::process::kill_process(
                    rustix::process::Pid::from_child(&child),
                    rustix::process::Signal::INT,
                )
                .expect("the interrupt is sent");
            }
            Step::Do(act) => act(),
        }
    }
    loop {
        drain(&master, &mut terminal, Duration::from_millis(20));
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
    drain(&master, &mut terminal, Duration::from_millis(20));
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
        terminal: unpainted(&terminal),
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
