use std::fmt;
use std::io;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Fault {
    error: Arc<io::Error>,
}

impl PartialEq for Fault {
    fn eq(&self, other: &Fault) -> bool {
        self.error.kind() == other.error.kind()
            && self.error.raw_os_error() == other.error.raw_os_error()
            && self.error.to_string() == other.error.to_string()
    }
}

impl Eq for Fault {}

impl Fault {
    #[must_use]
    pub fn new(error: io::Error) -> Fault {
        Fault {
            error: Arc::new(error),
        }
    }

    #[must_use]
    pub fn kind(&self) -> io::ErrorKind {
        self.error.kind()
    }

    #[must_use]
    pub fn error(&self) -> &io::Error {
        &self.error
    }
}

impl From<io::Error> for Fault {
    fn from(error: io::Error) -> Fault {
        Fault::new(error)
    }
}

#[must_use]
pub fn words(error: &io::Error) -> String {
    if error.raw_os_error().is_none() {
        return error.to_string();
    }
    let known = match error.kind() {
        io::ErrorKind::NotFound => "no such file or folder",
        io::ErrorKind::PermissionDenied => "permission denied",
        io::ErrorKind::AlreadyExists => "it is there already",
        io::ErrorKind::IsADirectory => "it is a folder",
        io::ErrorKind::NotADirectory => "it is not a folder",
        io::ErrorKind::DirectoryNotEmpty => "the folder is not empty",
        io::ErrorKind::StorageFull => "the disk is full",
        io::ErrorKind::ReadOnlyFilesystem => "the disk is read-only",
        io::ErrorKind::TimedOut => "it timed out",
        io::ErrorKind::Interrupted => "it was interrupted",
        io::ErrorKind::BrokenPipe => "the reader went away",
        io::ErrorKind::ConnectionRefused => "the connection was refused",
        _ => return lowered(&error.to_string()),
    };
    known.to_owned()
}

fn lowered(sentence: &str) -> String {
    let bare = sentence
        .rsplit_once(" (os error ")
        .filter(|(_, number)| {
            number.ends_with(')') && number[..number.len() - 1].parse::<i32>().is_ok()
        })
        .map_or(sentence, |(reason, _)| reason);
    let mut letters = bare.chars();
    match letters.next() {
        Some(first) => first.to_lowercase().chain(letters).collect(),
        None => String::new(),
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&words(&self.error))
    }
}

impl std::error::Error for Fault {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::io;

    use rustix::io::Errno;

    use super::{Fault, words};

    fn system(errno: Errno) -> io::Error {
        io::Error::from_raw_os_error(errno.raw_os_error())
    }

    #[test]
    fn each_kind_of_the_system_has_its_words_and_no_code() {
        for (errno, said) in [
            (Errno::NOENT, "no such file or folder"),
            (Errno::ACCESS, "permission denied"),
            (Errno::EXIST, "it is there already"),
            (Errno::ISDIR, "it is a folder"),
            (Errno::NOTDIR, "it is not a folder"),
            (Errno::NOTEMPTY, "the folder is not empty"),
            (Errno::NOSPC, "the disk is full"),
            (Errno::ROFS, "the disk is read-only"),
            (Errno::TIMEDOUT, "it timed out"),
            (Errno::INTR, "it was interrupted"),
            (Errno::PIPE, "the reader went away"),
            (Errno::CONNREFUSED, "the connection was refused"),
        ] {
            let fault = Fault::new(system(errno));
            assert_eq!(fault.to_string(), said, "{errno:?}");
            assert_eq!(words(fault.error()), said);
            assert!(!fault.to_string().contains("os error"));
        }
    }

    #[test]
    fn any_other_error_of_the_system_keeps_its_sentence_in_lower_case_without_its_code() {
        let other = Fault::new(system(Errno::IO));
        let said = other.to_string();
        assert!(!said.contains("os error"), "{said}");
        assert!(!said.is_empty());
        assert!(
            said.chars().next().is_some_and(char::is_lowercase),
            "{said}"
        );
        let raw = system(Errno::IO).to_string();
        assert!(raw.contains("(os error"), "{raw}");
        assert!(raw.to_lowercase().starts_with(&said), "{raw} / {said}");
    }

    #[test]
    fn an_error_bilbo_made_itself_is_said_as_it_is() {
        for error in [
            io::Error::other("it has no folder"),
            io::Error::new(io::ErrorKind::NotFound, "the draft is gone"),
            io::Error::new(io::ErrorKind::InvalidInput, "Not a regular file"),
        ] {
            let text = error.to_string();
            assert_eq!(Fault::new(error).to_string(), text);
        }
    }

    #[test]
    fn a_fault_keeps_its_kind_and_gives_the_error_back_as_its_source() {
        let fault = Fault::from(system(Errno::NOENT));
        assert_eq!(fault.kind(), io::ErrorKind::NotFound);
        let source = fault.source().expect("a source");
        assert!(source.to_string().contains("(os error"), "{source}");
        assert_eq!(
            fault.error().raw_os_error(),
            Some(Errno::NOENT.raw_os_error())
        );
        assert_eq!(fault.clone(), fault);
    }
}
