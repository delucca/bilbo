use crate::console::frame::{self, Block};
use crate::console::message::{Detail, Kind, Message, Piece, Run, sanitize};
use crate::console::theme::{Glyph, Mark};
use crate::console::view::View;

pub const TITLE: &str = "bilbo setup";
pub const TOOLS: [&str; 3] = ["claude", "codex", "agy"];
pub const CANCELLED: &str = "Cancelled. Nothing changed.";
pub const ASK_TOOLS: &str = "Which tools should bilbo work with?";
pub const ASK_NOTES: &str = "Search your own notes too?";
pub const ASK_FOLDERS: &str = "Which folders should bilbo search?";
pub const ASK_MODEL: &str = "Should a model write notes about your sessions?";
pub const ASK_WAY: &str = "Which account should bilbo use for the model?";
pub const ASK_APPLY: &str = "Apply these changes?";
pub const YES: &str = "Yes";
pub const NO: &str = "No";
pub const NO_TOOLS: &str = "No tools";
pub const NO_FOLDERS_FOLD: &str = "No folders";
pub const KEY_ENTERED: &str = "Key entered";
pub const NO_KEY_ENTERED: &str = "No key entered";
pub const KEY_KEPT: &str = "Kept the current key";
pub const KEY_COMMAND_KEPT: &str = "Kept the current key command";
pub const KEY_SETTINGS_KEPT: &str = "Kept your key settings";
pub const NOTES_INFO: [&str; 2] = [
    "Your agents can search Markdown notes you already keep, such as an Obsidian",
    "vault. bilbo reads the folders you choose and never writes there.",
];
pub const NO_FOLDERS: &str =
    "bilbo looked for an Obsidian vault and a ~/Notes folder, and found neither.";
pub const NO_SESSIONS: &str =
    "Neither Claude Code nor Codex is checked, so setup skips the AI notes part.";
pub const NO_SESSIONS_KEPT: &str =
    "bilbo isn't set to keep any sessions, so setup skips the AI notes part.";
pub const NO_FOLDERS_SUGGESTED: [&str; 2] = [
    "bilbo found no notes folders to suggest.",
    "You can still add a folder below.",
];
pub const PLACEHOLDER: &str = "type or paste a folder's path";
pub const ADD_A_FOLDER: &str = "+ Add a folder";
pub const KEY_REFUSED: &str = "The key contains a space. Use Backspace to correct it.";
pub const MANY: &str = "the list may be incomplete · type the full path and press Enter";

pub const ACCOUNTS: [&str; 3] = [
    "Your Claude Code login (uses your Claude plan)",
    "Anthropic API key (billed to your Anthropic account)",
    "OpenAI API key (billed to your OpenAI account)",
];
pub const PROVIDERS: [&str; 3] = ["Anthropic", "Anthropic", "OpenAI"];
pub const ACCOUNT_NOW_CLAUDE: &str = "Your Claude Code login (your current setting)";
pub const ACCOUNT_NOW_CODEX: &str = "Your Codex login (your current setting)";
pub const USING_CODEX: &str = "your Codex login";
pub const USING: [&str; 3] = [
    "your Claude Code login",
    "your Anthropic API key",
    "your OpenAI API key",
];

pub fn name_of(word: &str) -> &str {
    match word {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "agy" => "Antigravity",
        other => other,
    }
}

pub fn join_and(items: &[String]) -> String {
    match items.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

pub fn ask_key(provider: &str) -> String {
    format!("What is your {provider} API key?")
}

pub fn will_use(model: &str) -> String {
    format!("bilbo will use {model}.")
}

pub fn no_model(provider: &str, word: &str) -> [String; 2] {
    [
        format!("No model is set for {provider}. To set one, run"),
        format!("bilbo config set llm.{word}.model <model>"),
    ]
}

pub fn no_key(provider: &str) -> [String; 2] {
    [
        format!("bilbo can't send anything to {provider} without the key. To add it later, run"),
        "bilbo setup --ask".to_owned(),
    ]
}

pub fn model_info(kept: &[String]) -> Vec<String> {
    let tail = if kept.is_empty() {
        "sessions to Anthropic or OpenAI, with the account you pick next.".to_owned()
    } else {
        format!(
            "{} sessions to Anthropic or OpenAI, with the account you pick next.",
            join_and(kept)
        )
    };
    let (first, rest) = if tail.chars().count() > 77 {
        let cut = tail[..78].rfind(' ').unwrap_or(77);
        (tail[..cut].to_owned(), tail[cut + 1..].to_owned())
    } else {
        (tail, String::new())
    };
    let mut lines = vec![
        "An AI model can read your finished sessions and write notes about them for".to_owned(),
        "later sessions. If you say yes, bilbo sends the text of all your finished".to_owned(),
        first,
    ];
    if !rest.is_empty() {
        lines.push(rest);
    }
    lines
}

pub fn skipped_folders(shown: &[String], places: &[String]) -> (String, String) {
    (
        format!("Setup skipped {}.", join_and(shown)),
        format!(
            "macOS can block background access to folders in {}.",
            join_and(places)
        ),
    )
}

pub fn saved(config: &str) -> String {
    format!("Saved your settings in {config}")
}

pub fn done(tools: &[String]) -> String {
    if tools.is_empty() {
        "Done.".to_owned()
    } else {
        format!(
            "Done. Start a new session in {} to use bilbo.",
            join_and(tools)
        )
    }
}

pub fn minutes(every: u64) -> String {
    if every == 1 {
        "minute".to_owned()
    } else {
        format!("{every} minutes")
    }
}

pub fn check_every(every: u64, rest: &str) -> String {
    if every == 1 {
        format!("Check every minute {rest}")
    } else {
        format!("Check every {every} minutes {rest}")
    }
}

pub fn glyph_pairs(view: &View, pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(key, label)| {
            let key = match *key {
                "↑↓" => Glyph::UpDown.text(view.unicode).to_owned(),
                "←→" => Glyph::LeftRight.text(view.unicode).to_owned(),
                other => other.to_owned(),
            };
            (key, (*label).to_owned())
        })
        .collect()
}

pub fn keys_line(view: &View, pairs: &[(&str, &str)]) -> String {
    let owned = glyph_pairs(view, pairs);
    let borrowed: Vec<(&str, &str)> = owned
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    frame::keys_line(view, &borrowed)
}

pub const KEYS_LIST: [(&str, &str); 3] = [
    ("↑↓", "move"),
    ("space", "check or uncheck"),
    ("enter", "continue"),
];
pub const KEYS_CHOOSE: [(&str, &str); 2] = [("↑↓", "choose"), ("enter", "continue")];
pub const KEYS_YN: [(&str, &str); 2] = [("←→", "choose"), ("enter", "continue")];
pub const KEYS_APPLY: [(&str, &str); 2] = [("←→", "choose"), ("enter", "confirm")];
pub const KEYS_KEY: [(&str, &str); 2] = [
    ("enter", "continue"),
    ("", "leave it empty to add it later"),
];
pub const KEYS_KEY_KEEP: [(&str, &str); 2] = [
    ("enter", "continue"),
    ("", "leave it empty to keep the current key"),
];
pub const KEYS_KEY_KEEP_COMMAND: [(&str, &str); 2] = [
    ("enter", "continue"),
    ("", "leave it empty to keep the current key command"),
];
pub const KEYS_KEY_KEEP_SETTINGS: [(&str, &str); 2] = [
    ("enter", "continue"),
    ("", "leave it empty to keep your key settings"),
];
pub const KEYS_ADD_ROW: [(&str, &str); 2] = [("↑↓", "move"), ("enter", "continue")];
pub const KEYS_ADD_ALONE: [(&str, &str); 1] = [("enter", "continue without a folder")];
pub const KEYS_ADD_TEXT: [(&str, &str); 2] =
    [("enter", "add typed path"), ("esc", "clear the path")];
pub const KEYS_ADD_ONE: [(&str, &str); 3] = [
    ("tab", "complete"),
    ("enter", "add typed path"),
    ("esc", "clear the path"),
];
pub const KEYS_ADD_MATCH: [(&str, &str); 4] = [
    ("tab", "complete"),
    ("↑↓", "choose"),
    ("enter", "add typed path"),
    ("esc", "clear the path"),
];

pub fn title() -> Block {
    Block::Title(TITLE.to_owned())
}

pub enum Used {
    Sessions,
    Kind(String),
    Other,
}

#[derive(Clone, Copy)]
pub enum FileAt {
    Checked,
    Listed,
    Free,
}

fn pair(first: &str, second: &str) -> (String, String) {
    (first.to_owned(), second.to_owned())
}

pub fn refuse_start() -> (String, String) {
    pair(
        "Start the full path with / or ~/",
        "For example, ~/Field Notes",
    )
}

pub fn refuse_home() -> (String, String) {
    pair(
        "Choose a folder inside your home folder.",
        "Type a folder name after ~/ and press Enter.",
    )
}

pub fn refuse_outside(place: &str) -> (String, String) {
    pair(
        &format!("Choose a folder outside {place}."),
        "macOS can block background access there.",
    )
}

pub fn refuse_missing() -> (String, String) {
    pair(
        "There's no folder at that path.",
        "Check the spelling and try again.",
    )
}

pub fn refuse_unreadable() -> (String, String) {
    pair(
        "bilbo can't read that folder.",
        "Check its permissions and try again.",
    )
}

pub fn refuse_file(at: FileAt, folder: &str) -> (String, String) {
    let second = match at {
        FileAt::Checked => format!("Its folder, {folder}, is already checked."),
        FileAt::Listed => format!("Its folder, {folder}, is in the list: check it there."),
        FileAt::Free => format!("To search its folder, enter {folder}"),
    };
    ("That's a file.".to_owned(), second)
}

pub fn refuse_control() -> (String, String) {
    pair(
        "That path holds a character bilbo can't keep in its settings.",
        "Rename the part that contains it, or choose another folder.",
    )
}

pub fn refuse_root(root: &str) -> (String, String) {
    pair(
        &format!("Choose a folder outside {root}."),
        "bilbo keeps its own files there.",
    )
}

pub fn refuse_notes(notes: &str) -> (String, String) {
    pair(
        "That folder overlaps your agents' notes.",
        &format!("They are in {notes}, and bilbo searches them already."),
    )
}

pub fn refuse_kind(used: &Used) -> (String, String) {
    let first = match used {
        Used::Sessions => "bilbo already uses that folder for sessions.".to_owned(),
        Used::Kind(kind) => format!("bilbo already uses that folder for {kind} files."),
        Used::Other => "bilbo already uses that folder for other files.".to_owned(),
    };
    (
        first,
        "Choose another folder for your Markdown notes.".to_owned(),
    )
}

pub fn var_model(variable: &str) -> String {
    format!("Setup skips the AI notes questions while {variable} is set.")
}

pub fn wrapped(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .flat_map(|text| {
            crate::console::frame::spaced(&crate::console::message::line(&View::HUMAN, text), 77)
        })
        .collect()
}

pub fn key_info(place: &super::screen::Place, home: &std::path::Path) -> Vec<String> {
    use super::screen::Place;
    match place {
        Place::Keychain => {
            vec!["When you finish setup, bilbo saves the key in your macOS keychain.".to_owned()]
        }
        Place::Keyring => {
            vec!["When you finish setup, bilbo saves the key in your login keyring.".to_owned()]
        }
        Place::File { path, lacks } => vec![
            format!("bilbo can't use a {lacks} here. When you finish setup,"),
            "it saves the key in a file only you can read:".to_owned(),
            super::folders::shown(home, path),
        ],
    }
}

pub fn place_words(place: &super::screen::Place, home: &std::path::Path) -> String {
    use super::screen::Place;
    match place {
        Place::Keychain => "your macOS keychain".to_owned(),
        Place::Keyring => "your login keyring".to_owned(),
        Place::File { path, .. } => super::folders::shown(home, path),
    }
}

pub fn plan_key(provider: &str, place: &super::screen::Place, home: &std::path::Path) -> String {
    use super::screen::Place;
    match place {
        Place::File { .. } => format!(
            "Save your {provider} API key in {}, readable only by you",
            place_words(place, home)
        ),
        _ => format!(
            "Save your {provider} API key in {}",
            place_words(place, home)
        ),
    }
}

pub fn spin_key(place: &super::screen::Place) -> String {
    use super::screen::Place;
    match place {
        Place::Keychain => "Saving your API key in the keychain",
        Place::Keyring => "Saving your API key in the keyring",
        Place::File { .. } => "Saving your API key",
    }
    .to_owned()
}

pub const SEND_NOTHING: &str = "Send nothing to a model";
pub const LEAVE_OUT: &str = "Leave out anything you excluded in your settings";
pub const SKIP_PLUGIN: &str = "Skip plugin installation";
pub const ALLOW_CODEX: &str = "Allow Codex to run the plugin's two commands automatically";
pub const KEEP_MORE: &str = "Keep a copy of sessions from other places your settings name";
pub const KEEP_MAYBE: &str = "Keep a copy of any sessions found in other places your settings name";
pub const NO_NEW_SESSIONS: &str = "Collect no new sessions";
pub const LEAVE_AGY: &str = "Leave Antigravity's sessions alone: bilbo can't read them yet";
pub const NO_TIMER_SYSTEM: &str =
    "Skip scheduling background checks because bilbo can't schedule them here";
pub const SPIN_NOTES: &str = "Preparing the folder for your agents' notes";
pub const SPIN_CODEX: &str = "Allowing Codex to run the plugin's two commands automatically";
pub const SPIN_TIMERS: &str = "Scheduling the background checks";
pub const KEYRING_LOCKED: &str = "Your login keyring may be locked or not set up yet.";
pub const SETTINGS_SAME: &str = "Your AI notes settings haven't changed.";
pub const TRY_AGAIN: [&str; 2] = ["To try again, run", "bilbo setup --ask"];
pub const KEY_NOT_SAVED: &str = "bilbo couldn't save your API key.";
pub const KEY_NOT_CONFIRMED: &str = "bilbo couldn't confirm your API key was saved.";
pub const STOPPED: &str = "Setup stopped.";
pub const UNFINISHED: &str = "Setup couldn't finish.";
pub const UNSYNCED: &str = "Your settings are saved, but a crash could undo this change.";
pub const BY_HAND_NOT_SAVED: &str =
    "your API key was not saved: run bilbo setup --ask once these are set";
pub const BY_HAND_NOT_CONFIRMED: &str =
    "bilbo couldn't confirm your API key was saved: run bilbo setup --ask once these are set";
pub const NO_TOOL_FOUND: [&str; 3] = [
    "bilbo couldn't find Claude Code, Codex or Antigravity.",
    "Once one is available, run",
    "bilbo setup",
];
pub const PLAN_TITLE: &str = "Setup will";
pub const MARKDOWN: &str = "Markdown";
pub const OTHER: &str = "other";

pub fn tool_variable(variable: &str, tool: &str, on: bool) -> String {
    if on {
        format!("{variable} is set, so setup will add bilbo to {tool}.")
    } else {
        format!("{variable} is set, so setup will leave {tool} out.")
    }
}

pub fn tool_conflict(tool: &str, kind: &str) -> (String, String) {
    (
        format!("Uncheck {tool}, or change that folder in your settings."),
        format!("bilbo already uses {tool}'s sessions folder for {kind} files."),
    )
}

pub fn selection_words(names: &[String]) -> String {
    if names.len() >= 3 {
        format!("{} names", names.len())
    } else {
        join_and(names)
    }
}

pub fn send_until(provider: &str) -> String {
    format!("Send nothing to {provider} until you add your API key")
}

pub fn send_sessions(provider: &str, kept: &[String]) -> String {
    if kept.is_empty() {
        format!("Send text from your finished sessions to {provider} for AI notes")
    } else {
        format!(
            "Send text from your finished {} sessions to {provider} for AI notes",
            join_and(kept)
        )
    }
}

pub fn also_send(provider: &str, selection: &str) -> String {
    format!("Also send {provider} text selected in your settings ({selection})")
}

pub fn send_selected(provider: &str, selection: &str) -> String {
    format!("Send {provider} text selected in your settings for AI notes ({selection})")
}

pub fn also_allow(kind: &str, provider: &str) -> String {
    format!("Your settings also allow {kind} text to go to {provider}")
}

pub fn use_line(model: &str, using: &str) -> String {
    if model.is_empty() {
        format!("Use {using}")
    } else {
        format!("Use {model} with {using}")
    }
}

pub fn add_bilbo(names: &[String]) -> String {
    format!("Add bilbo to {}", join_and(names))
}

pub fn keep_copy(names: &[String]) -> String {
    format!(
        "Keep a copy of your {} sessions on this machine",
        join_and(names)
    )
}

pub fn search_notes(folders: &[String]) -> String {
    let named = if folders.len() < 3 {
        join_and(folders)
    } else {
        format!("{} folders", folders.len())
    };
    format!("Search your notes in {named}, and never change them")
}

pub fn save_notes(folder: &str) -> String {
    format!("Save the notes your agents write in {folder}")
}

pub fn refresh_line(every: &str, sessions: bool, folders: bool) -> String {
    match (sessions, folders) {
        (true, true) => {
            format!("Check every {every} for new sessions and changes in your notes folders")
        }
        (true, false) => format!("Check for new sessions every {every}"),
        (false, true) => format!("Check your notes folders for changes every {every}"),
        (false, false) => format!("Schedule a check for changes every {every}"),
    }
}

pub fn derive_line(every: u64, kept: &[String], sessions_in: bool) -> String {
    if !sessions_in {
        check_every(every, "for selected text that still needs AI notes")
    } else if kept.is_empty() {
        check_every(every, "for finished sessions that still need notes")
    } else {
        check_every(
            every,
            &format!(
                "for finished {} sessions that still need notes",
                join_and(kept)
            ),
        )
    }
}

pub fn no_timer_program(program: &str) -> String {
    format!("Skip scheduling background checks because bilbo couldn't find {program}")
}

pub fn spin_adding(tool: &str) -> String {
    format!("Adding bilbo to {tool}")
}

pub fn key_may_have_changed(place: &str) -> String {
    format!("The key in {place} may have changed.")
}

pub fn key_saved_in(place: &str) -> String {
    format!("your API key is saved in {place}")
}

pub fn not_changed(config: &str) -> String {
    format!("No setting changed in {config}")
}

pub fn more_matches(extra: usize) -> String {
    format!("{extra} more: type to narrow the list")
}

pub const LABEL_NOTES: &str = "Agents' notes";
pub const LABEL_HOOKS: &str = "Codex permissions";
pub const LABEL_REFRESH: &str = "Sessions and notes";
pub const LABEL_DERIVE: &str = "AI notes";
pub const UPDATED: &str = "Updated";
pub const ALREADY: &str = "Already set up";
pub const NO_NOTES_FOLDER: &str = "Left out: no folder is set for your agents' notes";
pub const ADDED: &str = "Added bilbo";
pub const LEFT_AS_CHOSEN: &str = "Left out, as you chose";
pub const NOT_FOUND: &str = "Not found on this machine";
pub const HOOKS_DONE: &str = "Can now run the plugin's two commands automatically";
pub const HOOKS_CODEX_FAILED: &str = "Left out because bilbo couldn't set up Codex";
pub const HOOKS_LEFT: &str = "Left out with Codex";
pub const NOT_SCHEDULED_SYSTEM: &str = "Not scheduled. bilbo can't schedule checks on this system.";
pub const AI_OFF: &str = "Set up and switched off: nothing is sent";
pub const AI_LATER: &str = "Set up. Nothing is sent until you add your API key.";
pub const AI_NO_PROVIDER: &str = "Set up. Nothing is sent until you choose a provider.";
pub const AI_NOTHING_NAMED: &str = "Set up. Nothing is sent until you choose what bilbo may send.";
pub const TALLY_SET_UP: &str = "set up";
pub const TALLY_UPDATED: &str = "updated";
pub const TALLY_KEPT: &str = "already set up";
pub const TALLY_FAILED_WORD: &str = "failed";
pub const TALLY_LEFT: &str = "left out";
pub const CHANGE_LATER: &str = "To change an answer later, run bilbo setup --ask";
pub const TRY_KEY: &str = "To enter your API key again, run bilbo setup --ask";
pub const TRY_ONE: &str = "To try it again, run bilbo setup";
pub const TRY_MANY: &str = "To try them again, run bilbo setup";
pub const KEY_LATER: &str = "Not added yet";
pub const LABEL_KEY: &str = "API key";

pub fn created(folder: &str) -> String {
    format!("Created {folder}")
}

pub fn using(folder: &str) -> String {
    format!("Using {folder}")
}

pub fn not_scheduled_program(program: &str) -> String {
    format!("Not scheduled. bilbo couldn't find {program}.")
}

pub fn not_scheduled_detail(detail: &str) -> String {
    format!("Not scheduled: {detail}")
}

pub fn scheduled(every: &str) -> String {
    format!("Scheduled a check every {every}")
}

pub fn failed_detail(detail: &str) -> String {
    format!("Failed: {detail}")
}

pub fn left_detail(detail: &str) -> String {
    format!("Left out: {detail}")
}

pub fn runs_every(every: &str) -> String {
    format!("Runs every {every}")
}

pub fn saved_in_file(place: &str) -> String {
    format!("Saved in {place}, readable only by you")
}

pub fn saved_in(place: &str) -> String {
    format!("Saved in {place}")
}

pub fn done_line(tally: &str) -> String {
    format!("Setup done: {tally}")
}

pub fn steps_failed(failed: usize, all: usize) -> String {
    format!("{failed} of {all} steps failed")
}

pub fn notes_two(variable: &str) -> String {
    format!(
        "--notes does not stand with {variable} set to another folder: the note skill reads the variable"
    )
}

pub fn tty_not_back(error: &std::io::Error) -> String {
    format!("the terminal could not be put back as it was: {error}; run stty sane")
}

pub fn control(path: &std::path::Path, found: char) -> String {
    format!(
        "{} holds a control character, U+{:04X}",
        sanitize(&path.to_string_lossy()),
        u32::from(found)
    )
}

pub fn unspellable() -> String {
    let (first, second) = refuse_control();
    format!("{first} {second}")
}

pub fn in_root(path: &std::path::Path, root: &std::path::Path) -> String {
    format!(
        "{} is inside the store root {}, which holds only segments",
        path.to_string_lossy(),
        root.to_string_lossy()
    )
}

pub fn inside_read_only(path: &std::path::Path, other: &std::path::Path) -> String {
    format!(
        "{} is inside {}, a folder bilbo only reads",
        path.to_string_lossy(),
        other.to_string_lossy()
    )
}

pub fn holds_read_only(path: &std::path::Path, other: &std::path::Path) -> String {
    format!(
        "{} holds {}, a folder bilbo only reads",
        path.to_string_lossy(),
        other.to_string_lossy()
    )
}

pub fn changed() -> Message {
    Message::made_of(
        Mark::Error,
        &[
            Piece::Words("the config changed while setup asked; run "),
            Piece::Command("bilbo setup"),
            Piece::Words(" again"),
        ],
    )
}

const ASK_AGAIN: &str = "bilbo setup --ask";

fn ask_again(line: &str) -> Detail {
    let start = line.find(ASK_AGAIN).unwrap_or(0);
    Detail::Marked {
        text: line.to_owned(),
        runs: vec![Run {
            start,
            end: start + ASK_AGAIN.len(),
            kind: Kind::Command,
        }],
    }
}

pub fn refused(file: &std::path::Path, why: &str, by_hand: &[String], toml: &[bool]) -> Message {
    let mut message = Message::error(format!(
        "cannot save the answers in {}: {}; set them by hand:",
        sanitize(&file.to_string_lossy()),
        sanitize(why)
    ));
    message
        .details
        .extend(by_hand.iter().enumerate().map(|(at, line)| {
            if toml.get(at).copied().unwrap_or(false) {
                Detail::Literal(line.clone())
            } else if line == BY_HAND_NOT_SAVED || line == BY_HAND_NOT_CONFIRMED {
                ask_again(line)
            } else {
                Detail::Text(line.clone())
            }
        }));
    message
}
