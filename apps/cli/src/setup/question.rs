use std::path::Path;

use crate::console::message::{Detail, Message, group, not_a_tag, sanitize};
use crate::console::theme::Mark;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Count {
    Files { files: u64, unread: u64 },
    Unreadable,
}

pub const NONE: &str = "none";
pub const SESSIONS_ROLE: &str = "a folder of sessions";
pub const NOTES_ROLE: &str = "a folder of notes";

pub fn provider_by_way(provider: &str, way: Option<&str>) -> String {
    match (provider.is_empty(), way) {
        (true, _) => "no provider".to_owned(),
        (false, Some(way)) => format!("{provider} by {way}"),
        (false, None) => provider.to_owned(),
    }
}

pub fn tool_name(word: &str) -> &str {
    match word {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "agy" => "AGY",
        other => other,
    }
}

pub fn or_list(numbers: &[usize]) -> String {
    joined(numbers, "or")
}

pub fn and_list(numbers: &[usize]) -> String {
    if numbers.is_empty() {
        NONE.to_owned()
    } else {
        joined(numbers, "and")
    }
}

fn joined(numbers: &[usize], word: &str) -> String {
    let texts: Vec<String> = numbers.iter().map(ToString::to_string).collect();
    match texts.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} {word} {last}", rest.join(", ")),
    }
}

fn shown(path: &Path) -> String {
    sanitize(&path.to_string_lossy())
}

fn asking(first: &str, lines: &[String], details: Vec<String>) -> Message {
    let mut text = first.to_owned();
    for (index, line) in lines.iter().enumerate() {
        text.push_str(&format!("\n{}  {line}", index + 1));
    }
    Message {
        mark: Mark::Info,
        text,
        details: details.into_iter().map(Detail::Text).collect(),
    }
}

fn ending(takes: &str, keeps: Option<&str>) -> String {
    match keeps {
        None => format!("An empty answer {takes}."),
        Some(now) => format!("An empty answer keeps what is set now: {now}."),
    }
}

pub fn tools(listed: &[&str], keeps: Option<&str>) -> Message {
    let lines: Vec<String> = listed
        .iter()
        .map(|word| match *word {
            "codex" => format!(
                "{}, where bilbo also trusts the plugin's hooks",
                tool_name("codex")
            ),
            other => tool_name(other).to_owned(),
        })
        .collect();
    asking(
        "Which tools should get bilbo's plugin?",
        &lines,
        vec![format!(
            "Type the numbers, then Enter; 0 for none. {}",
            ending("takes every tool listed", keeps)
        )],
    )
}

pub fn count(count: &Count) -> String {
    match count {
        Count::Unreadable => "cannot be read".to_owned(),
        Count::Files { files, unread } => {
            let base = match files {
                0 => "no session file yet".to_owned(),
                1 => "1 session file".to_owned(),
                many => format!("{} session files", group(*many)),
            };
            if *unread > 0 {
                format!("{base}, {} not read", group(*unread))
            } else {
                base
            }
        }
    }
}

pub fn sessions(folders: &[(&str, &Path, Count)], keeps: Option<&str>) -> Message {
    let lines: Vec<String> = folders
        .iter()
        .map(|(word, path, found)| {
            format!(
                "{}'s, in {}: {}",
                tool_name(word),
                shown(path),
                count(found)
            )
        })
        .collect();
    asking(
        "Whose sessions should bilbo keep?",
        &lines,
        vec![
            format!(
                "Type the numbers, then Enter; 0 for none. {}",
                ending("takes every folder listed", keeps)
            ),
            "bilbo keeps them in its store, on this machine.".to_owned(),
        ],
    )
}

pub fn notes(suggested: &[(&Path, Option<&str>)]) -> Message {
    let lines: Vec<String> = suggested
        .iter()
        .map(|(path, phrase)| match phrase {
            Some(phrase) => format!("{}, {phrase}", shown(path)),
            None => shown(path),
        })
        .collect();
    let first = if suggested.is_empty() {
        "Type one folder's path, then Enter. An empty answer adds none."
    } else {
        "Type the numbers, or one folder's path, then Enter. An empty answer adds none."
    };
    asking(
        "Which folders of Markdown notes should bilbo read?",
        &lines,
        vec![
            first.to_owned(),
            "bilbo reads these folders and writes no file in them; agents write in the notes folder alone."
                .to_owned(),
        ],
    )
}

pub fn another_folder(listed: bool) -> Message {
    let detail = if listed {
        "Type its number or its path, then Enter. An empty answer goes on."
    } else {
        "Type its path, then Enter. An empty answer goes on."
    };
    asking("Another folder?", &[], vec![detail.to_owned()])
}

pub fn destination(choices: &[(&Path, bool)], keeps: Option<&str>) -> Message {
    let lines: Vec<String> = choices
        .iter()
        .map(|(path, own)| {
            if *own {
                format!("{}, bilbo's own folder", shown(path))
            } else {
                shown(path)
            }
        })
        .collect();
    let numbers: Vec<usize> = (1..=choices.len()).collect();
    asking(
        "Where should agents write new notes?",
        &lines,
        vec![
            format!(
                "Type {}, then Enter. {}",
                or_list(&numbers),
                ending("takes 1", keeps)
            ),
            "The note skill writes there and in no other folder.".to_owned(),
        ],
    )
}

pub fn model_writes(offers: &[&str], keeps: Option<&str>) -> Message {
    let mut lines = vec!["no".to_owned()];
    lines.extend(offers.iter().map(|offer| format!("yes, {offer}")));
    let numbers: Vec<usize> = (1..=lines.len()).collect();
    let empty = ending("is no: bilbo sends nothing to a model", keeps);
    let with = if keeps.is_none() {
        "With a yes, a timer can send the text of what you name next to a model of that provider, as it stops growing."
    } else {
        "With a yes you type, a timer can send the text of what you then name to a model of that provider, as it stops growing."
    };
    asking(
        "Should a model write notes about your sessions?",
        &lines,
        vec![
            format!("Type {}, then Enter. {empty}", or_list(&numbers)),
            format!(
                "{with} The model writes notes, and summaries while they are on, and bilbo keeps them."
            ),
        ],
    )
}

pub fn names(keeps: Option<&str>) -> Message {
    asking(
        "What may be sent?",
        &[],
        vec![
            format!(
                "Type words of a path, then Enter: a project's name, or a folder's. An entry's id names that one entry. {}",
                ending("names none", keeps)
            ),
            "The words name every session whose file's path, or a folder it worked in, holds them, every Markdown file whose path holds them, in a folder's name or its own, and every entry tagged with them.".to_owned(),
        ],
    )
}

pub fn another_name() -> Message {
    asking(
        "Another name?",
        &[],
        vec!["An empty answer goes on.".to_owned()],
    )
}

pub fn command(keeps: Option<&str>) -> Message {
    asking(
        "Which command prints the API key?",
        &[],
        vec![
            format!(
                "Type the command that prints the key, with its program's full path, then Enter: a timer's run has none of your shell's PATH. {}",
                ending("saves none", keeps)
            ),
            "Never put the key itself in the command: the config file keeps the command as typed, and bilbo config prints it. Have the command read the key from a keychain or a private file.".to_owned(),
        ],
    )
}

pub fn not_a_number(text: &str, numbers: &[usize]) -> Message {
    Message::warning(&format!("'{text}' is not {}", or_list(numbers)))
}

pub fn not_text() -> Message {
    Message::warning("that answer is not text")
}

pub fn not_absolute(text: &str) -> Message {
    Message::warning(&format!("'{text}' is not an absolute path"))
}

pub fn dotted(text: &str) -> Message {
    Message::warning(&format!("'{text}' has a . or .. component"))
}

pub fn control(path: &Path, found: char) -> Message {
    Message::warning(&format!(
        "{} holds a control character, U+{:04X}",
        path.to_string_lossy(),
        u32::from(found)
    ))
}

pub fn not_a_folder(path: &Path) -> Message {
    Message::warning(&format!("{} is not a folder", path.to_string_lossy()))
}

pub fn unreadable(path: &Path, error: &str) -> Message {
    Message::warning(&format!("cannot read {}: {error}", path.to_string_lossy()))
}

pub fn in_root(path: &Path, root: &Path) -> Message {
    Message::warning(&format!(
        "{} is inside the store root {}, which holds only segments",
        path.to_string_lossy(),
        root.to_string_lossy()
    ))
}

pub fn followed(path: &Path, held: Option<&str>, role: &str, kind: &str) -> Message {
    let how = match held {
        Some(held) => format!("as {held}"),
        None => "with no kind".to_owned(),
    };
    Message::warning(&format!(
        "{} is followed {how}, and {role} is followed as {kind}",
        path.to_string_lossy()
    ))
}

pub fn inside_destination(path: &Path, destination: &Path) -> Message {
    Message::warning(&format!(
        "{} is inside {}, the folder agents write in",
        path.to_string_lossy(),
        destination.to_string_lossy()
    ))
}

pub fn holds_destination(path: &Path, destination: &Path) -> Message {
    Message::warning(&format!(
        "{} holds {}, the folder agents write in",
        path.to_string_lossy(),
        destination.to_string_lossy()
    ))
}

pub fn inside_read_only(path: &Path, other: &Path) -> Message {
    Message::warning(&format!(
        "{} is inside {}, a folder bilbo only reads",
        path.to_string_lossy(),
        other.to_string_lossy()
    ))
}

pub fn holds_read_only(path: &Path, other: &Path) -> Message {
    Message::warning(&format!(
        "{} holds {}, a folder bilbo only reads",
        path.to_string_lossy(),
        other.to_string_lossy()
    ))
}

pub fn no_letter(text: &str) -> Message {
    Message::warning(&format!("'{text}' has no letter or digit"))
}

pub fn not_tag(text: &str) -> Message {
    Message::warning(&not_a_tag(&format!("'{text}'")))
}

pub fn kept_out(folder: &Path, place: &Path) -> Message {
    Message::info(&format!(
        "{} is not followed: macOS keeps bilbo's timer out of {}; move the folder, or follow it by hand once bilbo has access in System Settings",
        folder.to_string_lossy(),
        place.to_string_lossy()
    ))
}

pub fn agy_not_kept() -> Message {
    Message::info("AGY's sessions are not kept: bilbo has no reader for them yet")
}

pub fn notes_there(path: &Path, files: u64) -> Message {
    let (count, them) = if files == 1 {
        ("1 Markdown file".to_owned(), "it")
    } else {
        (format!("{} Markdown files", group(files)), "them")
    };
    Message::info(&format!(
        "{} holds {count}: bilbo's next refresh reads {them}",
        path.to_string_lossy()
    ))
}

fn with_command(text: &str, lead: &'static str, command: String) -> Message {
    let mut message = Message::info(text);
    message.details.push(Detail::Command { lead, command });
    message
}

pub fn model(key: &str, model: &str) -> Message {
    if model.is_empty() {
        with_command(
            &format!("no model is set: {key} is empty"),
            "set one with",
            format!("bilbo config set {key} <model>"),
        )
    } else {
        with_command(
            &format!("the model is {model}"),
            "change it with",
            format!("bilbo config set {key} <model>"),
        )
    }
}

pub fn nothing_named(key: &str) -> Message {
    with_command(
        &format!("no name was given: nothing is sent while {key} is empty"),
        "set it with",
        format!("bilbo config set {key} '[\"<a word>\"]'"),
    )
}

pub fn no_command(key: &str, shell: &str) -> Message {
    with_command(
        "no command was saved: the unit setup writes carries no key",
        "save one with",
        format!("bilbo config set {key} '[\"{shell}\", \"-c\", \"<the command>\"]'"),
    )
}

pub fn variable_wins(variable: &str, key: &str) -> Message {
    Message::info(&format!(
        "{variable} is set and wins over {key}: setup leaves it and does not ask"
    ))
}

pub fn saved(file: &Path) -> Message {
    Message::info(&format!("saved the answers in {}", file.to_string_lossy()))
}

pub fn saved_unsynced(file: &Path, error: &str) -> Message {
    Message::warning(&format!(
        "saved the answers in {}; its folder could not be synced: {error}",
        file.to_string_lossy()
    ))
}

pub fn no_change() -> Message {
    Message::info("no answer changed")
}

pub fn ended() -> Message {
    Message::info("nothing saved and no step run: the input ended before the last answer")
}

pub fn changed() -> Message {
    Message::error("the config changed while setup asked; run bilbo setup again")
}

pub fn refused(file: &Path, why: &str, by_hand: &[String]) -> Message {
    let mut message = Message::error(format!(
        "cannot save the answers in {}: {}; set them by hand:",
        sanitize(&file.to_string_lossy()),
        sanitize(why)
    ));
    message
        .details
        .extend(by_hand.iter().cloned().map(Detail::Text));
    message
}
