use crate::child::{self, Bounds, End};
use crate::extract::{Extract, Extracted, Failure, name_of};
use crate::keys::ProgramBounds;

const BANNER: &[u8] = b"pdftotext version ";
const LONGEST_VERSION: usize = 32;

#[derive(Debug, Clone)]
pub struct Pdftotext {
    bounds: ProgramBounds,
}

impl Pdftotext {
    pub fn new(bounds: ProgramBounds) -> Self {
        Self { bounds }
    }

    fn child_bounds(&self) -> Bounds {
        Bounds {
            limit: usize::try_from(self.bounds.size).unwrap_or(usize::MAX),
            timeout: self.bounds.timeout,
            poll: self.bounds.poll,
        }
    }

    fn version(&self) -> Option<String> {
        let run = child::run(&self.bounds.program, &["-v"], &[], self.child_bounds()).ok()?;
        if !matches!(run.end, End::Exited(_)) {
            return None;
        }
        let first = run.stderr.split(|byte| *byte == b'\n').next()?;
        let rest = first.strip_prefix(BANNER)?;
        let end = rest
            .iter()
            .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+' | b'_')))
            .unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        if !(1..=LONGEST_VERSION).contains(&word.len()) {
            return None;
        }
        let ends = match std::str::from_utf8(after) {
            Ok(text) => text.chars().next().is_none_or(char::is_whitespace),
            Err(error) => std::str::from_utf8(&after[..error.valid_up_to()])
                .ok()
                .and_then(|valid| valid.chars().next())
                .is_some_and(char::is_whitespace),
        };
        ends.then(|| String::from_utf8_lossy(word).into_owned())
    }
}

impl Extract for Pdftotext {
    fn extract(&self, pdf: &[u8], layout: bool) -> Result<Extracted, Failure> {
        let version = self.version();
        let mut args = Vec::new();
        if layout {
            args.push("-layout");
        }
        args.extend(["-enc", "UTF-8", "-eol", "unix", "-nopgbrk", "-", "-"]);
        let run = child::run(&self.bounds.program, &args, pdf, self.child_bounds())
            .map_err(|error| Failure::System(bilbo_settings::fault::words(&error)))?;
        match run.end {
            End::NotStarted(words) => Err(Failure::NotStarted(words)),
            End::OverLimit => Err(Failure::OverLimit),
            End::TimedOut => Err(Failure::TimedOut),
            End::NoExitCode => Err(Failure::Signal),
            End::Exited(0) => Ok(Extracted {
                output: run.stdout,
                name: name_of(&self.bounds.program).to_owned(),
                version,
            }),
            End::Exited(code) => Err(Failure::Exited(code)),
        }
    }
}
