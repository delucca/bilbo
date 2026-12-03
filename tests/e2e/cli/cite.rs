use std::fs;

use super::scratch::remembered;

const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DG";
const MISSING: &str = "01JC5Q3V7XKM4P8R2T6W9YB0ZZ";

fn counts(checked: u64, ok: u64, elsewhere: u64, failed: u64) -> String {
    format!("checked {checked}, ok {ok}, elsewhere {elsewhere}, failed {failed}\n")
}

#[test]
fn a_quote_copied_from_read_is_ok_and_the_run_exits_0() {
    let scratch = remembered("cite_copied_from_read");
    let page = scratch.run(&["read", &format!("{ID}#r8-11")]);
    assert_eq!(page.code, 0, "{}", page.stderr);
    let line = page
        .stdout
        .lines()
        .find(|line| line.starts_with("A note with every kind"))
        .expect("a line of the page");

    let run = scratch.run_with_input(
        &["cite"],
        format!("bilbo:{ID}#r8-11 \"{line}\"\n").as_bytes(),
    );

    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        format!("1\tok\t{ID}#r8-11\t#r10\n{}", counts(1, 1, 0, 0))
    );
}

#[test]
fn a_changed_word_a_short_quote_and_an_unknown_id_each_fail_the_run() {
    let scratch = remembered("cite_each_failure");
    let line = "A note with every kind of section a reader meets.";
    let drafts = [
        (
            format!("bilbo:{ID}#r8-11 \"A note with every sort of section a reader meets.\"\n"),
            format!("1\tquote_missing\t{ID}#r8-11\tnearest: #r10 {line}\n"),
        ),
        (
            format!("bilbo:{ID}#r28-31 \"A hoe and a rake.\"\n"),
            format!("1\ttoo_short\t{ID}#r28-31\t5 words; quote at least 6\n"),
        ),
        (
            format!("bilbo:{MISSING} \"A note with every kind of section\"\n"),
            format!("1\tid_missing\t{MISSING}\tno entry {MISSING}\n"),
        ),
    ];
    for (draft, row) in drafts {
        let run = scratch.run_with_input(&["cite"], draft.as_bytes());
        assert_eq!(run.code, 1, "{draft}: {}", run.stderr);
        assert_eq!(run.stderr, "", "{draft}");
        assert_eq!(
            run.stdout,
            format!("{row}{}", counts(1, 0, 0, 1)),
            "{draft}"
        );
    }
}

#[test]
fn a_draft_file_with_no_citation_exits_1_and_prints_no_row() {
    let scratch = remembered("cite_no_citation");
    let draft = scratch.path("draft.md");
    fs::write(&draft, "Nothing is cited here, only prose.\n").expect("a draft");

    let run = scratch.run(&["cite", &draft]);

    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "bilbo: nothing to check: the draft holds no citation\n"
    );
}

#[test]
fn a_quote_outside_its_records_passes_with_the_records_in_its_row() {
    let scratch = remembered("cite_elsewhere");
    let line = "A note with every kind of section a reader meets.";

    let run = scratch.run_with_input(
        &["cite"],
        format!("bilbo:{ID}#r12-21 \"{line}\"\n").as_bytes(),
    );

    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        format!(
            "1\tquote_elsewhere\t{ID}#r12-21\tthe quote is in #r10\n{}",
            counts(1, 0, 1, 0)
        )
    );
}
