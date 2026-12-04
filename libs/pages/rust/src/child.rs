use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process_group};

#[derive(Debug, PartialEq, Eq)]
pub enum End {
    Exited(i32),
    NoExitCode,
    TimedOut,
    OverLimit,
    NotStarted(String),
}

#[derive(Debug)]
pub struct Run {
    pub end: End,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub limit: usize,
    pub timeout: Duration,
    pub poll: Duration,
}

fn drain(mut stream: impl Read, limit: usize, over: &AtomicBool) -> io::Result<Vec<u8>> {
    let cap = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    let mut buffer = Vec::new();
    (&mut stream).take(cap).read_to_end(&mut buffer)?;
    if buffer.len() > limit {
        over.store(true, Ordering::SeqCst);
    }
    Ok(buffer)
}

pub fn run(program: &str, args: &[&str], stdin: &[u8], bounds: Bounds) -> io::Result<Run> {
    let limit = bounds.limit;
    let mut command = Command::new(program);
    command
        .args(args)
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return Ok(Run {
                end: End::NotStarted(bilbo_settings::fault::words(&error)),
                stdout: Vec::new(),
                stderr: Vec::new(),
            });
        }
    };
    let Some(group) = i32::try_from(child.id()).ok().and_then(Pid::from_raw) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::other("a process id that is not a pid"));
    };
    let (Some(mut input), Some(output), Some(errors)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        stop(group, &mut child);
        let _ = child.wait();
        return Err(io::Error::other("a pipe of the child is missing"));
    };
    let over = AtomicBool::new(false);
    thread::scope(|scope| {
        let writer = scope.spawn(move || input.write_all(stdin));
        let out = scope.spawn(|| drain(output, limit, &over));
        let err = scope.spawn(|| drain(errors, limit, &over));
        let watched = watch(
            &mut child,
            &over,
            Instant::now() + bounds.timeout,
            bounds.poll,
        );
        // A tool that exits can leave a process that holds the pipes, so the group is stopped on every end.
        stop(group, &mut child);
        let timed_out = matches!(watched, Ok(None)) && !over.load(Ordering::SeqCst);
        let waited = child.wait();
        let written = writer.join();
        let stdout = out.join();
        let stderr = err.join();
        let status = match watched {
            Ok(Some(status)) => status,
            Ok(None) => waited?,
            Err(error) => return Err(error),
        };
        match written {
            Ok(Ok(())) => {}
            Ok(Err(error)) if error.kind() == io::ErrorKind::BrokenPipe => {}
            Ok(Err(error)) => return Err(error),
            Err(_) => return Err(io::Error::other("the writer panicked")),
        }
        let stdout = stdout.map_err(|_| io::Error::other("the reader panicked"))??;
        let stderr = stderr.map_err(|_| io::Error::other("the reader panicked"))??;
        let end = if stdout.len() > limit || stderr.len() > limit {
            End::OverLimit
        } else if timed_out {
            End::TimedOut
        } else {
            match status.code() {
                Some(code) => End::Exited(code),
                None => End::NoExitCode,
            }
        };
        Ok(Run {
            end,
            stdout,
            stderr,
        })
    })
}

fn watch(
    child: &mut Child,
    over: &AtomicBool,
    deadline: Instant,
    poll: Duration,
) -> io::Result<Option<ExitStatus>> {
    loop {
        let status = child.try_wait()?;
        let left = deadline.saturating_duration_since(Instant::now());
        if status.is_some() || over.load(Ordering::SeqCst) || left.is_zero() {
            return Ok(status);
        }
        thread::sleep(poll.min(left));
    }
}

fn stop(group: Pid, child: &mut Child) {
    if let Err(error) = kill_process_group(group, Signal::KILL)
        && error != Errno::SRCH
    {
        let _ = child.kill();
    }
}
