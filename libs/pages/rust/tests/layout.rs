use std::sync::OnceLock;

use bilbo_layout::{Tables, Tree, bans, complete, words};

const PLACEMENT: &[(&str, &[&str])] = &[
    ("Command", &["src/child.rs", "tests/integration/"]),
    ("htmd", &["src/htmd.rs", "tests/integration/"]),
    ("markup5ever_rcdom", &["src/htmd.rs"]),
    ("pdftotext", &["src/pdftotext.rs", "tests/integration/"]),
    ("ring", &["src/hash.rs"]),
    ("rustix", &["src/child.rs"]),
    ("ureq", &["src/ureq.rs", "tests/integration/"]),
    ("bilbo_settings", &["src/", "tests/"]),
];
const CORE: &[&str] = &[
    "capture",
    "child",
    "convert",
    "extract",
    "fetch",
    "hash",
    "held",
    "keys",
    "lines",
    "media",
    "origin",
    "ranges",
    "reference",
    "source",
    "suggest",
    "text",
];
const ADAPTERS: &[&str] = &["htmd", "pdftotext", "ureq"];
const ROOTS: &[&str] = &["crate", "bilbo_pages"];
const SUITES: &[&str] = &[
    "tests/acceptance/main.rs",
    "tests/integration/main.rs",
    "tests/layout.rs",
];

fn real_tables() -> Tables<'static> {
    Tables {
        placement: PLACEMENT,
        core: CORE,
        adapters: ADAPTERS,
        roots: ROOTS,
        suites: SUITES,
    }
}

fn real() -> &'static Tree {
    static REAL: OnceLock<Tree> = OnceLock::new();
    REAL.get_or_init(|| Tree::load(env!("CARGO_MANIFEST_DIR")))
}

fn silent(found: &[String]) {
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_word_stands_only_in_the_files_of_its_row() {
    silent(&words(real(), &real_tables()));
}

#[test]
fn every_dependency_has_a_row_and_every_top_level_module_is_classed() {
    silent(&complete(real(), &real_tables()));
}

#[test]
fn lib_rs_holds_mod_lines_only_and_nothing_hides_a_name() {
    silent(&bans(real(), &real_tables()));
}
