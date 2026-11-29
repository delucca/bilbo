use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;

use bilbo_setup::obsidian::Obsidian;
use bilbo_setup::suggest::Listed;

use super::{LIMIT, fifo, scratch, serial};

const VAULTS: &str = r#"{ "vaults": { "f2c1": { "path": "/home/me/vault" }, "a9b8": { "path": "/home/me/garden" } } }"#;

fn put(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
    fs::write(file, text).expect("a file");
}

fn both() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/home/me/garden"),
        PathBuf::from("/home/me/vault"),
    ]
}

#[test]
fn a_vault_list_in_a_scratch_home_is_read_through_the_port() {
    let _serial = serial();
    let home = scratch();
    put(
        &home.join("Library/Application Support/obsidian/obsidian.json"),
        VAULTS,
    );
    let mac = |name: &str| (name == "HOME").then(|| OsString::from(home.as_os_str()));
    let app = Obsidian::new(&mac, true).expect("an app");
    assert_eq!(app.folders(), both());

    let config = scratch();
    put(&config.join("obsidian/obsidian.json"), VAULTS);
    let elsewhere = |name: &str| match name {
        "HOME" => Some(OsString::from(home.as_os_str())),
        "XDG_CONFIG_HOME" => Some(OsString::from(config.as_os_str())),
        _ => None,
    };
    let app = Obsidian::new(&elsewhere, false).expect("an app");
    assert_eq!(app.folders(), both());
}

#[test]
fn a_missing_file_a_folder_or_a_pipe_at_the_path_gives_no_folder() {
    let _serial = serial();
    let home = scratch();
    let var = |name: &str| (name == "HOME").then(|| OsString::from(home.as_os_str()));
    let app = Obsidian::new(&var, false).expect("an app");
    assert!(app.folders().is_empty());
    let folder = home.join(".config/obsidian");
    fs::create_dir_all(folder.join("obsidian.json")).expect("a folder at the path");
    assert!(app.folders().is_empty());
    fs::remove_dir(folder.join("obsidian.json")).expect("removed");
    let pipe = fifo(&folder);
    fs::rename(&pipe, folder.join("obsidian.json")).expect("a pipe at the path");
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(app.folders());
    });
    let answer = receiver
        .recv_timeout(LIMIT)
        .expect("the call returns while a pipe has no writer");
    assert!(answer.is_empty());
}
