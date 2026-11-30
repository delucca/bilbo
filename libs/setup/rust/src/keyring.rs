use std::path::PathBuf;

use crate::program::{Bounds, End, run_for_key};
use crate::secret::{Held, Holder, Secret, Slot, Trouble, failed, reading, utf8};

const STORE: &str = "secret-tool store";
const LOOKUP: &str = "secret-tool lookup";
const CLEAR: &str = "secret-tool clear";

#[derive(Debug)]
pub struct Keyring {
    program: PathBuf,
    bounds: Bounds,
    waited: String,
}

impl Keyring {
    pub fn new(program: PathBuf, bounds: Bounds, waited: String) -> Keyring {
        Keyring {
            program,
            bounds,
            waited,
        }
    }
}

impl Holder for Keyring {
    fn give_back(&self, slot: &Slot) -> Held {
        if let Err(trouble) = utf8(&self.program) {
            return Held::Unasked(trouble);
        }
        let ran = run_for_key(
            &self.program,
            &["lookup", "service", &slot.service, "account", &slot.account],
            None,
            self.bounds,
        );
        match ran.end {
            End::Exited(0) => match reading(&ran.out) {
                Some(key) => Held::Key(key),
                None => Held::Unasked(Trouble::Words(format!(
                    "{LOOKUP} gave no key bilbo can read"
                ))),
            },
            End::Exited(1) if !ran.complained && ran.out.is_empty() => Held::Nothing,
            end => Held::Unasked(failed(LOOKUP, &end, &self.program, &self.waited)),
        }
    }

    fn keep(&self, slot: &Slot, key: &Secret) -> Result<(), Trouble> {
        utf8(&self.program)?;
        let label = format!("--label=bilbo: {} API key", slot.account);
        let ran = run_for_key(
            &self.program,
            &[
                "store",
                &label,
                "service",
                &slot.service,
                "account",
                &slot.account,
            ],
            Some(key.expose().to_vec()),
            self.bounds,
        );
        match ran.end {
            End::Exited(0) => Ok(()),
            end => Err(failed(STORE, &end, &self.program, &self.waited)),
        }
    }

    fn take_out(&self, slot: &Slot) -> Result<(), Trouble> {
        utf8(&self.program)?;
        let ran = run_for_key(
            &self.program,
            &["clear", "service", &slot.service, "account", &slot.account],
            None,
            self.bounds,
        );
        match ran.end {
            End::Exited(0) => Ok(()),
            end => Err(failed(CLEAR, &end, &self.program, &self.waited)),
        }
    }

    fn command(&self, slot: &Slot) -> Option<Vec<String>> {
        let program = utf8(&self.program).ok()?;
        Some(
            [
                program,
                "lookup",
                "service",
                &slot.service,
                "account",
                &slot.account,
            ]
            .map(str::to_owned)
            .to_vec(),
        )
    }

    fn take_words(&self) -> &'static str {
        CLEAR
    }
}
