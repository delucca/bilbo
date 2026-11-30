use std::path::PathBuf;

use crate::program::{Bounds, End, run_for_key};
use crate::secret::{Held, Holder, Secret, Slot, Trouble, failed, reading, utf8};

const LINE_BOUND: usize = 4096;
const ADD: &str = "security add-generic-password";
const FIND: &str = "security find-generic-password";
const DELETE: &str = "security delete-generic-password";

#[derive(Debug)]
pub struct Keychain {
    program: PathBuf,
    bounds: Bounds,
    waited: String,
}

impl Keychain {
    pub fn new(program: PathBuf, bounds: Bounds, waited: String) -> Keychain {
        Keychain {
            program,
            bounds,
            waited,
        }
    }

    fn start(&self, words: &str, args: &[&str]) -> Result<(), Trouble> {
        let ran = run_for_key(&self.program, args, None, self.bounds);
        match ran.end {
            End::Exited(0) => Ok(()),
            end => Err(failed(words, &end, &self.program, &self.waited)),
        }
    }
}

impl Holder for Keychain {
    fn give_back(&self, slot: &Slot) -> Held {
        if let Err(trouble) = utf8(&self.program) {
            return Held::Unasked(trouble);
        }
        let ran = run_for_key(
            &self.program,
            &[
                "find-generic-password",
                "-s",
                &slot.service,
                "-a",
                &slot.account,
                "-w",
            ],
            None,
            self.bounds,
        );
        match ran.end {
            End::Exited(0) => match reading(&ran.out) {
                Some(key) => Held::Key(key),
                None => Held::Unasked(Trouble::Words(format!("{FIND} gave no key bilbo can read"))),
            },
            End::Exited(44) => Held::Nothing,
            end => Held::Unasked(failed(FIND, &end, &self.program, &self.waited)),
        }
    }

    fn keep(&self, slot: &Slot, key: &Secret) -> Result<(), Trouble> {
        utf8(&self.program)?;
        let key = String::from_utf8_lossy(key.expose());
        let mut quoted = String::with_capacity(key.len() + 2);
        for found in key.chars() {
            if found == '\\' || found == '"' {
                quoted.push('\\');
            }
            quoted.push(found);
        }
        let mut line = format!(
            "add-generic-password -U -s {} -a {} -w \"{quoted}\"",
            slot.service, slot.account
        );
        if line.len() > LINE_BOUND {
            return Err(Trouble::Words(
                "the key is too long: security takes a line of 4,096 bytes at most".to_owned(),
            ));
        }
        line.push('\n');
        let ran = run_for_key(&self.program, &["-i"], Some(line.into_bytes()), self.bounds);
        match ran.end {
            End::Exited(0) => Ok(()),
            end => Err(failed(ADD, &end, &self.program, &self.waited)),
        }
    }

    fn take_out(&self, slot: &Slot) -> Result<(), Trouble> {
        utf8(&self.program)?;
        self.start(
            DELETE,
            &[
                "delete-generic-password",
                "-s",
                &slot.service,
                "-a",
                &slot.account,
            ],
        )
    }

    fn command(&self, slot: &Slot) -> Option<Vec<String>> {
        let program = utf8(&self.program).ok()?;
        Some(
            [
                program,
                "find-generic-password",
                "-s",
                &slot.service,
                "-a",
                &slot.account,
                "-w",
            ]
            .map(str::to_owned)
            .to_vec(),
        )
    }

    fn take_words(&self) -> &'static str {
        DELETE
    }
}
