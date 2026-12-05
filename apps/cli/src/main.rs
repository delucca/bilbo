#![expect(
    clippy::disallowed_methods,
    reason = "main.rs is the only writer of stdout and stderr and the only reader of the environment"
)]

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, IsTerminal, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::process::ExitCode;

use bilbo_cli::console::env::{Env, Who};
use bilbo_cli::console::outcome::Failure;
use bilbo_cli::console::settings;
use bilbo_cli::console::streams::{self, Emit};
use bilbo_cli::console::terminal::{Terminal, Tty, is_persons};
use bilbo_cli::console::view;
use bilbo_settings::edit;
use rustix::fs::fstat;
use rustix::termios::tcgetwinsize;

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().collect();
    let macos = cfg!(target_os = "macos");
    let home = view::home_of(&|name| std::env::var_os(name));
    let mut out = view::decide(io::stdout().is_terminal(), macos, |name| {
        std::env::var_os(name)
    });
    out.home = home;
    if out.terminal
        && let Ok(size) = tcgetwinsize(io::stdout())
        && size.ws_col > 0
    {
        out.columns = usize::from(size.ws_col);
    }
    let mut err = view::decide(io::stderr().is_terminal(), macos, |name| {
        std::env::var_os(name)
    });
    err.home = home;
    if err.terminal
        && let Ok(size) = tcgetwinsize(io::stderr())
        && size.ws_col > 0
    {
        err.columns = usize::from(size.ws_col);
    }
    let terminal = persons_terminal(&err);
    let mut env = Env {
        var: std::rc::Rc::new(|name| std::env::var_os(name)),
        stdin: Box::new(io::stdin()),
        who: if io::stdin().is_terminal() && err.human {
            Who::Person
        } else {
            Who::Nobody
        },
        program: std::env::current_exe().ok(),
        terminal,
        notice: Box::new(move |message| {
            for line in message.lines(&err) {
                let _ = writeln!(io::stderr().lock(), "{line}");
            }
        }),
    };
    let settings = settings::load(
        &*env.var,
        &edit::read_regular,
        &bilbo_cli::kind_keys(),
        &bilbo_cli::provider_keys(),
    )
    .map_err(Failure::from);
    let plan = streams::plan(&bilbo_cli::run(&args, &mut env, settings), &out, &err);
    ExitCode::from(streams::execute(&plan, &err, &mut perform))
}

fn persons_terminal(err: &view::View) -> Option<std::rc::Rc<dyn Terminal>> {
    let device = |fd: BorrowedFd<'_>| {
        if !rustix::termios::isatty(fd) {
            return None;
        }
        // dev_t is i32 on macOS and u64 on Linux: both widen to i128.
        fstat(fd)
            .ok()
            .and_then(|stat| u64::try_from(i128::from(stat.st_rdev)).ok())
    };
    let agent = view::AGENT_MARKERS
        .into_iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
    let (input, output) = (io::stdin(), io::stderr());
    let term = std::env::var_os("TERM");
    if !is_persons(
        device(input.as_fd()),
        device(output.as_fd()),
        agent,
        term.as_deref(),
    ) {
        return None;
    }
    let tty = Tty::new(
        Box::new(|| {
            Ok((
                io::stdin().as_fd().try_clone_to_owned()?,
                io::stderr().as_fd().try_clone_to_owned()?,
            ))
        }),
        *err,
    );
    Some(std::rc::Rc::new(tty))
}

fn perform(write: &Emit) -> Result<(), Failure> {
    match write {
        Emit::Stdout(text) => streams::write_result(&mut stdout()?, text),
        Emit::Stderr(line) => {
            let _ = writeln!(io::stderr().lock(), "{line}");
            Ok(())
        }
    }
}

/// `std::io::stdout()` reports a write to an unwritable descriptor (`EBADF`) as success.
fn stdout() -> Result<File, Failure> {
    io::stdout()
        .as_fd()
        .try_clone_to_owned()
        .map(File::from)
        .map_err(|error| {
            Failure::Output(format!(
                "cannot write to stdout: {}",
                bilbo_settings::fault::words(&error)
            ))
        })
}
