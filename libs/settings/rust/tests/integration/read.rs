use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use bilbo_settings::edit;

use crate::scratch::{Scratch, chmod, claim};

#[test]
fn read_regular_reads_a_file_or_a_link_to_one() {
    let scratch = Scratch::new("read-regular");
    let config = scratch.path("config.toml");
    fs::write(&config, b"[store]\n").expect("write");
    let link = scratch.path("link.toml");
    symlink(&config, &link).expect("link");
    assert_eq!(edit::read_regular(&config).expect("file"), b"[store]\n");
    assert_eq!(edit::read_regular(&link).expect("link"), b"[store]\n");
    let missing = edit::read_regular(&scratch.path("none.toml")).expect_err("missing");
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
}

#[test]
fn read_regular_refuses_a_folder_and_a_device() {
    let scratch = Scratch::new("read-regular-refuses");
    let folder = scratch.path("folder");
    fs::create_dir(&folder).expect("folder");
    for path in [folder, PathBuf::from("/dev/null")] {
        let error = edit::read_regular(&path).expect_err("refused");
        assert_eq!(
            (error.kind(), error.to_string()),
            (io::ErrorKind::InvalidInput, "not a regular file".to_owned())
        );
    }
}

#[test]
fn read_within_takes_a_file_of_the_bound_and_says_when_one_byte_more_came() {
    let scratch = Scratch::new("read-within");
    let file = scratch.path("page.txt");
    fs::write(&file, b"abcd").expect("write");
    assert_eq!(
        edit::read_within(&file, 4).expect("at the bound"),
        edit::Within::Bytes(b"abcd".to_vec())
    );
    assert_eq!(
        edit::read_within(&file, 5).expect("under the bound"),
        edit::Within::Bytes(b"abcd".to_vec())
    );
    assert_eq!(
        edit::read_within(&file, 3).expect("one byte over"),
        edit::Within::Over
    );
    let link = scratch.path("link.txt");
    symlink(&file, &link).expect("link");
    assert_eq!(
        edit::read_within(&link, 4).expect("link"),
        edit::Within::Bytes(b"abcd".to_vec())
    );
    let missing = edit::read_within(&scratch.path("none.txt"), 4).expect_err("missing");
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
}

#[test]
fn read_within_refuses_a_folder_and_a_device() {
    let scratch = Scratch::new("read-within-refuses");
    let folder = scratch.path("folder");
    fs::create_dir(&folder).expect("folder");
    for path in [folder, PathBuf::from("/dev/null")] {
        let error = edit::read_within(&path, 4).expect_err("refused");
        assert_eq!(
            (error.kind(), error.to_string()),
            (io::ErrorKind::InvalidInput, "not a regular file".to_owned())
        );
    }
}

#[test]
fn check_finds_a_writable_file_and_no_file() {
    let scratch = Scratch::new("check-finds");
    let config = scratch.path("config.toml");
    assert_eq!(edit::check(&config), Ok(false));
    assert_eq!(edit::check(&scratch.path("none/config.toml")), Ok(false));
    fs::write(&config, b"").expect("write");
    assert_eq!(edit::check(&config), Ok(true));
}

#[test]
fn check_refuses_a_link_a_folder_and_a_read_only_file_with_the_reason() {
    let scratch = Scratch::new("check-refuses");
    let target = scratch.path("target.toml");
    fs::write(&target, b"").expect("write");
    let link = scratch.path("link.toml");
    symlink(&target, &link).expect("link");
    let dangling = scratch.path("dangling.toml");
    symlink(scratch.path("gone.toml"), &dangling).expect("dangling");
    let folder = scratch.path("folder");
    fs::create_dir(&folder).expect("folder");
    let read_only = scratch.path("read-only.toml");
    fs::write(&read_only, b"").expect("write");
    chmod(&read_only, 0o444);
    for (path, reason) in [
        (link, "it is a symbolic link"),
        (dangling, "it is a symbolic link"),
        (folder, "it is not a regular file"),
        (read_only, "it is read-only"),
    ] {
        assert_eq!(edit::check(&path), Err(reason.to_owned()), "{path:?}");
    }
}

#[test]
fn read_gives_the_bytes_none_for_no_file_and_the_reason_check_gives() {
    let scratch = Scratch::new("read");
    let config = scratch.path("config.toml");
    assert_eq!(edit::read(&config), Ok(Vec::new()));
    fs::write(&config, b"# mine\n").expect("write");
    assert_eq!(edit::read(&config), Ok(b"# mine\n".to_vec()));
    let link = scratch.path("link.toml");
    symlink(&config, &link).expect("link");
    assert_eq!(edit::read(&link), Err("it is a symbolic link".to_owned()));
}

struct Restored(PathBuf, u32);

impl Drop for Restored {
    fn drop(&mut self) {
        chmod(&self.0, self.1);
    }
}

#[test]
fn a_config_that_cannot_be_looked_at_is_said_in_words() {
    let scratch = Scratch::new("looked-at");
    let under_a_file = scratch.path("a-file/config.toml");
    fs::write(scratch.path("a-file"), b"x").expect("a file");
    assert_eq!(
        edit::check(&under_a_file),
        Err("it is not a folder".to_owned())
    );
    assert_eq!(
        edit::read(&under_a_file),
        Err("it is not a folder".to_owned())
    );
    let write_only = scratch.path("config.toml");
    fs::write(&write_only, b"x").expect("a file");
    let _restored = Restored(write_only.clone(), 0o600);
    chmod(&write_only, 0o200);
    if fs::read(&write_only).is_ok() {
        return;
    }
    assert_eq!(edit::read(&write_only), Err("permission denied".to_owned()));
}

#[test]
#[should_panic(expected = "which is not there yet")]
fn a_scratch_folder_that_is_there_already_is_refused_and_so_not_removed() {
    let scratch = Scratch::new("claimed");
    let kept = scratch.path("kept");
    fs::write(&kept, b"x").expect("a file");
    claim(&scratch.path(""));
}
