use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use bilbo_programs::Programs;
use bilbo_setup::keychain::Keychain;
use bilbo_setup::keyring::Keyring;
use bilbo_setup::program::{self, End};
use bilbo_setup::secret::{Held, Holder, Saved, Secret, Slot, Trouble, save};

use super::{Folder, LIMIT, SECOND, bounds, ended, fifo, scratch, script, serial, watching};

const WAITED: &str = "15s";
const SIX: [&str; 6] = [
    "plain-key-1",
    "with a space",
    "with a \" quote",
    "with a \\ slash",
    "with a ' tick",
    "with $ and # signs",
];

struct World {
    programs: Programs,
    _keep: Vec<Folder>,
}

fn stand_ins() -> World {
    let (bin, state) = (scratch(), scratch());
    let programs = Programs::write(&bin, &state).expect("stand-ins");
    World {
        programs,
        _keep: vec![bin, state],
    }
}

impl World {
    fn keychain(&self) -> Keychain {
        Keychain::new(
            self.programs.path("security"),
            bounds(LIMIT),
            WAITED.to_owned(),
        )
    }

    fn keyring(&self) -> Keyring {
        Keyring::new(
            self.programs.path("secret-tool"),
            bounds(LIMIT),
            WAITED.to_owned(),
        )
    }
}

fn slot() -> Slot {
    Slot {
        service: "bilbo".to_owned(),
        account: "anthropic".to_owned(),
    }
}

fn secret(text: &str) -> Secret {
    Secret::new(text.as_bytes().to_vec())
}

#[test]
fn a_run_for_a_key_feeds_standard_input_and_no_argument() {
    let _serial = serial();
    let dir = scratch();
    let tool = script(
        &dir,
        "tool",
        &format!(
            "printf '%s\\n' \"$*\" > '{0}/args'\nwhile IFS= read -r l; do printf '%s\\n' \"$l\"; done > '{0}/input'",
            dir.display()
        ),
    );
    let ran = program::run_for_key(&tool, &["-i"], Some(b"PLUM\n".to_vec()), bounds(LIMIT));
    assert_eq!(ran.end, End::Exited(0));
    assert_eq!(fs::read_to_string(dir.join("args")).expect("args"), "-i\n");
    assert_eq!(
        fs::read_to_string(dir.join("input")).expect("input"),
        "PLUM\n"
    );
}

#[test]
fn a_run_for_a_key_is_bounded_while_it_still_writes() {
    let _serial = serial();
    let dir = scratch();
    let tool = script(
        &dir,
        "tool",
        "( while :; do sleep 1; done ) 3>\"$1\" &\nwhile :; do sleep 1; done",
    );
    let held = fifo(&dir);
    let watch = watching(&held);
    let ran = program::run_for_key(
        &tool,
        &[held.to_str().expect("UTF-8")],
        Some(vec![b'x'; 1 << 20]),
        bounds(Duration::from_millis(400)),
    );
    assert_eq!(ran.end, End::StillRunning);
    assert!(ran.out.is_empty());
    ended(&watch);

    let again = scratch();
    // dash gives a background job /dev/null before its redirections, so `<&0` would hand on that.
    let leaving = script(
        &again,
        "tool",
        "exec 4<&0\n( exec 4<&- >&- 2>&-; while :; do sleep 1; done ) <&4 3>\"$1\" &\nexit 0",
    );
    let held = fifo(&again);
    let watch = watching(&held);
    let ran = program::run_for_key(
        &leaving,
        &[held.to_str().expect("UTF-8")],
        Some(vec![b'x'; 1 << 20]),
        bounds(Duration::from_millis(600)),
    );
    assert_eq!(ran.end, End::StillRunning);
    ended(&watch);
}

#[test]
fn a_keep_whose_key_was_not_taken_is_no_keep() {
    let _serial = serial();
    let dir = scratch();
    let tool = script(&dir, "tool", "exec 0<&-\nexit 0");
    let ran = program::run_for_key(&tool, &[], Some(vec![b'x'; 1 << 20]), bounds(LIMIT));
    assert!(matches!(ran.end, End::InputRefused(_)), "{:?}", ran.end);
    let keyring = Keyring::new(tool, bounds(LIMIT), WAITED.to_owned());
    let Err(Trouble::Words(said)) = keyring.keep(&slot(), &Secret::new(vec![b'k'; 1 << 20])) else {
        panic!("a keep that failed");
    };
    assert_eq!(
        said,
        format!(
            "secret-tool store failed: its input could not be written: {}",
            "the reader went away"
        )
    );
}

#[test]
fn the_keychain_keeps_a_key_through_standard_input_alone() {
    let _serial = serial();
    let world = stand_ins();
    let keychain = world.keychain();
    let long = "k".repeat(300);
    let mut keys: Vec<&str> = SIX.to_vec();
    keys.push(&long);
    let mut expected = Vec::new();
    for text in &keys {
        assert_eq!(
            save(&keychain, &slot(), &secret(text)),
            Saved::Kept,
            "{text}"
        );
        assert_eq!(
            world.programs.item("security", "bilbo", "anthropic"),
            Some(text.as_bytes().to_vec()),
            "{text}"
        );
        expected.push("-i".to_owned());
        expected.push("find-generic-password -s bilbo -a anthropic -w".to_owned());
    }
    assert_eq!(world.programs.log("security"), expected);
}

#[test]
fn the_keyring_gets_the_key_with_no_line_feed() {
    let _serial = serial();
    let world = stand_ins();
    let keyring = world.keyring();
    assert_eq!(save(&keyring, &slot(), &secret("PLUM")), Saved::Kept);
    assert_eq!(
        world.programs.item("secret-tool", "bilbo", "anthropic"),
        Some(b"PLUM".to_vec())
    );
    assert_eq!(
        world.programs.log("secret-tool"),
        [
            "store --label=bilbo: anthropic API key service bilbo account anthropic",
            "lookup service bilbo account anthropic"
        ]
    );
}

#[test]
fn each_stores_command_prints_the_key_and_nothing_else() {
    let _serial = serial();
    let world = stand_ins();
    let security = world
        .programs
        .path("security")
        .to_string_lossy()
        .into_owned();
    let secret_tool = world
        .programs
        .path("secret-tool")
        .to_string_lossy()
        .into_owned();
    let texts = |words: &[&str]| {
        words
            .iter()
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>()
    };
    for (holder, expected, printed) in [
        (
            Box::new(world.keychain()) as Box<dyn Holder>,
            [
                security.as_str(),
                "find-generic-password",
                "-s",
                "bilbo",
                "-a",
                "anthropic",
                "-w",
            ]
            .to_vec(),
            "PLUM\n",
        ),
        (
            Box::new(world.keyring()),
            [
                secret_tool.as_str(),
                "lookup",
                "service",
                "bilbo",
                "account",
                "anthropic",
            ]
            .to_vec(),
            "PLUM",
        ),
    ] {
        assert_eq!(holder.keep(&slot(), &secret("PLUM")), Ok(()));
        let command = holder.command(&slot()).expect("a command");
        assert_eq!(command, texts(&expected));
        let output = Command::new(&command[0])
            .args(&command[1..])
            .env_clear()
            .output()
            .expect("started");
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(String::from_utf8_lossy(&output.stdout), printed);
        assert_eq!(output.stderr, b"");
    }
    let unlogged = world.programs.log("security");
    assert!(unlogged.iter().all(|line| !line.contains("PLUM")));
}

#[test]
fn a_store_that_fails_says_bilbos_words_alone() {
    let _serial = serial();
    for (code, expected) in [
        (45, "exited with 45"),
        (128, "exited with 128"),
        (1, "exited with 1"),
    ] {
        let world = stand_ins();
        world
            .programs
            .echo_what_it_was_given("security")
            .expect("armed");
        world
            .programs
            .code_for("security", "add", None, false, code)
            .expect("armed");
        let Err(Trouble::Words(said)) = world.keychain().keep(&slot(), &secret("PLUM")) else {
            panic!("a refused keep");
        };
        assert_eq!(
            said,
            format!("security add-generic-password failed: it {expected}")
        );
        assert!(!said.contains("PLUM"));

        let world = stand_ins();
        world
            .programs
            .echo_what_it_was_given("secret-tool")
            .expect("armed");
        world
            .programs
            .code_for("secret-tool", "store", None, false, code)
            .expect("armed");
        let Err(Trouble::Words(said)) = world.keyring().keep(&slot(), &secret("PLUM")) else {
            panic!("a refused keep");
        };
        assert_eq!(said, format!("secret-tool store failed: it {expected}"));
        assert!(!said.contains("PLUM"));
    }
}

#[test]
fn a_key_that_comes_back_is_a_secret_from_the_first_moment() {
    let _serial = serial();
    let world = stand_ins();
    for holder in [
        Box::new(world.keychain()) as Box<dyn Holder>,
        Box::new(world.keyring()),
    ] {
        assert_eq!(holder.keep(&slot(), &secret("PLUM")), Ok(()));
        let back = holder.give_back(&slot());
        assert!(!format!("{back:?}").contains("PLUM"));
        assert!(!format!("{back:#?}").contains("PLUM"));
        assert_eq!(back, Held::Key(secret("PLUM")));
    }

    let dir = scratch();
    let loud = script(&dir, "loud", "echo PLUM\necho PLUM >&2");
    let ran = program::run_for_key(&loud, &[], None, bounds(LIMIT));
    assert!(ran.complained);
    assert_eq!(ran.out, secret("PLUM\n"));
    for text in [format!("{ran:?}"), format!("{ran:#?}")] {
        assert!(!text.contains("PLUM"), "{text}");
        let squeezed: String = text
            .chars()
            .filter(|found| !found.is_whitespace())
            .collect();
        assert!(!squeezed.contains("80,76,85,77"), "{text}");
    }

    let world = stand_ins();
    for (name, holder) in [
        ("security", Box::new(world.keychain()) as Box<dyn Holder>),
        ("secret-tool", Box::new(world.keyring())),
    ] {
        for unreadable in ["", "   ", "a\u{7}b"] {
            world
                .programs
                .seed_item(name, "bilbo", "anthropic", unreadable.as_bytes())
                .expect("seeded");
            let Held::Unasked(Trouble::Words(said)) = holder.give_back(&slot()) else {
                panic!("{name}: {unreadable:?} is no key");
            };
            let words = if name == "security" {
                "security find-generic-password"
            } else {
                "secret-tool lookup"
            };
            assert_eq!(said, format!("{words} gave no key bilbo can read"));
        }
    }

    let loud_only = script(&dir, "loud-only", "printf PLUM\nexit 1");
    let keyring = Keyring::new(loud_only, bounds(LIMIT), WAITED.to_owned());
    let Held::Unasked(Trouble::Words(said)) = keyring.give_back(&slot()) else {
        panic!("a lookup that printed and failed could not be asked");
    };
    assert_eq!(said, "secret-tool lookup failed: it exited with 1");

    let world = stand_ins();
    let keychain = world.keychain();
    assert_eq!(keychain.give_back(&slot()), Held::Nothing);
    world
        .programs
        .code_for("security", "find", None, false, 128)
        .expect("armed");
    world
        .programs
        .echo_what_it_was_given("security")
        .expect("armed");
    let Held::Unasked(trouble) = keychain.give_back(&slot()) else {
        panic!("could not be asked");
    };
    assert!(!format!("{trouble:?}").contains("PLUM"));

    let world = stand_ins();
    let keyring = world.keyring();
    assert_eq!(keyring.give_back(&slot()), Held::Nothing);
    for mode in ["locked", "nokeyring"] {
        world
            .programs
            .set("secret-tool", "mode", mode)
            .expect("armed");
        assert_eq!(keyring.give_back(&slot()), Held::Nothing, "{mode}");
    }
    world
        .programs
        .set("secret-tool", "mode", "nobus")
        .expect("armed");
    let Held::Unasked(Trouble::Words(said)) = keyring.give_back(&slot()) else {
        panic!("no session bus is no empty slot");
    };
    assert_eq!(said, "secret-tool lookup failed: it exited with 1");
}

#[test]
fn a_line_past_4096_bytes_is_never_handed_to_security() {
    let _serial = serial();
    let world = stand_ins();
    let keychain = world.keychain();
    let prefix = "add-generic-password -U -s bilbo -a anthropic -w \"\"".len();
    let fits = "k".repeat(4096 - prefix);
    assert_eq!(save(&keychain, &slot(), &secret(&fits)), Saved::Kept);
    assert_eq!(
        world.programs.item("security", "bilbo", "anthropic"),
        Some(fits.as_bytes().to_vec())
    );
    let world = stand_ins();
    let keychain = world.keychain();
    let too_long = "k".repeat(4097 - prefix);
    let Err(refused) = keychain.keep(&slot(), &secret(&too_long)) else {
        panic!("a refused keep");
    };
    assert_eq!(
        refused,
        Trouble::Words(
            "the key is too long: security takes a line of 4,096 bytes at most".to_owned()
        )
    );
    assert_eq!(
        refused.to_string(),
        "the key is too long: security takes a line of 4,096 bytes at most"
    );
    assert!(world.programs.log("security").is_empty());

    let quoted = "\"\\".repeat(1100);
    assert!(prefix + quoted.len() < 4096);
    let world = stand_ins();
    let keychain = world.keychain();
    let Err(refused) = keychain.keep(&slot(), &secret(&quoted)) else {
        panic!("a key that fits raw and not escaped is refused");
    };
    assert_eq!(
        refused.to_string(),
        "the key is too long: security takes a line of 4,096 bytes at most"
    );
    assert!(world.programs.log("security").is_empty());
}

#[test]
fn a_path_that_is_not_utf8_gives_no_command_and_starts_nothing() {
    let _serial = serial();
    let odd = PathBuf::from(std::ffi::OsString::from_vec(
        b"/stand-in/s\xffcur\nity".to_vec(),
    ));
    for holder in [
        Box::new(Keychain::new(
            odd.clone(),
            bounds(SECOND),
            WAITED.to_owned(),
        )) as Box<dyn Holder>,
        Box::new(Keyring::new(odd.clone(), bounds(SECOND), WAITED.to_owned())),
    ] {
        assert_eq!(holder.command(&slot()), None);
        let Err(refused) = holder.keep(&slot(), &secret("PLUM")) else {
            panic!("a refused keep");
        };
        assert_eq!(refused, Trouble::NotUtf8(odd.clone()));
        assert_eq!(
            refused.to_string(),
            "/stand-in/s\u{fffd}cur\\nity is not UTF-8, so the config can't name it: bilbo keeps no key there"
        );
    }
}
