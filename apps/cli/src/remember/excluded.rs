//! What a run says of the rules of `exclude`.

use std::path::Path;

use bilbo_entries::exclude::Rules;
use bilbo_entries::exclude::sweep::Left;
use bilbo_entries::remember::{self, Output};
use bilbo_store::entries::StoreError;
use bilbo_store::id::Id;

use crate::console::message::{Message, renders_as_written, shell_word, then_command_escaped};
use crate::console::text::count;
use crate::console::theme::Mark;

pub fn unfound(rules: &Rules) -> Vec<Message> {
    rules
        .unfound()
        .map(|(path, why)| Message::info(&format!("exclude names {}: {why}", path.display())))
        .collect()
}

/// One line for each rule, so a large folder does not fill the screen.
pub fn excluded(outputs: &[Output]) -> Vec<Message> {
    let mut rules: Vec<(&str, &Path, u64)> = Vec::new();
    for item in outputs.iter().flat_map(|output| &output.items) {
        let remember::Outcome::Excluded(why) = &item.outcome else {
            continue;
        };
        match rules.iter_mut().find(|(said, ..)| said == why) {
            Some((.., files)) => *files += 1,
            None => rules.push((why, &item.path, 1)),
        }
    }
    rules
        .into_iter()
        .map(|(why, path, files)| {
            Message::info(&match files {
                1 => format!("excluded {}: {why}", path.display()),
                _ => format!("excluded {}: {why}", count(files, "file", "files")),
            })
        })
        .collect()
}

pub fn forgot(left: &[Left]) -> Vec<Message> {
    left.iter().map(forgot_one).collect()
}

fn forgot_one(left: &Left) -> Message {
    let with = match left.with {
        0 => String::new(),
        n => format!(" and {} belonging to it", count(n, "entry", "entries")),
    };
    let said = format!("forgot {}{with}: {}", left.path.display(), left.why);
    if left.file {
        match left.path.to_str().filter(|path| renders_as_written(path)) {
            Some(path) => then_command_escaped(
                Mark::Info,
                &format!("{said}; once no rule names it, "),
                &format!("bilbo remember {}", shell_word(path)),
                " keeps it again",
            ),
            None => Message::info(&said),
        }
    } else if let Some(generation) = left.held {
        then_command_escaped(
            Mark::Info,
            &format!("{said}; "),
            &format!("bilbo read {}#g{}", left.id, generation.0),
            " prints the outline of what it held",
        )
    } else {
        Message::info(&said)
    }
}

/// Why a pass wrote nothing. The person has no line of a default follow to take out.
pub fn stopped_by(error: &remember::Error, defaults: bool) -> String {
    match error {
        remember::Error::Contradiction { rule, follow } if defaults => format!(
            "exclude names the path {}, which is or holds the default follow {}: declare your \
             follows with a [[follow]] list in the config, which replaces the default ones",
            rule.display(),
            follow.display()
        ),
        _ => error.to_string(),
    }
}

pub fn unread(entries: &[(Id, StoreError)]) -> Vec<Message> {
    entries
        .iter()
        .map(|(id, error)| Message::warning(&format!("cannot ask exclude of entry {id}: {error}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bilbo_entries::exclude::sweep::Left;
    use bilbo_entries::remember::{Item, Outcome, Output};
    use bilbo_store::entries::Generation;
    use bilbo_store::id::Id;

    use super::{excluded, forgot};
    use crate::console::message::Message;
    use crate::console::theme::Mark;

    const ID: &str = "01JC5Q3V7XKM4P8R2T6W9YB0DE";

    fn id() -> Id {
        Id::parse(ID).expect("an id")
    }

    fn lines(messages: &[Message]) -> Vec<String> {
        messages
            .iter()
            .flat_map(|message| {
                assert_eq!(message.mark, Mark::Info);
                message.plain_lines()
            })
            .collect()
    }

    fn output(paths: &[(&str, &str)]) -> Output {
        Output {
            target: PathBuf::from("/n"),
            kind: Some("markdown".to_owned()),
            claimed: 0,
            items: paths
                .iter()
                .map(|(path, why)| Item {
                    path: PathBuf::from(path),
                    outcome: Outcome::Excluded((*why).to_owned()),
                    moved: None,
                    carried: None,
                    withdrew: None,
                    forgotten: None,
                    held_by: None,
                    tagged: false,
                    recorded: false,
                })
                .collect(),
            records: 0,
            raw_bytes: 0,
            stored_bytes: 0,
            tagged: 0,
            left_in_recall: 0,
        }
    }

    fn left(path: &str, with: u64, file: bool) -> Left {
        Left {
            path: PathBuf::from(path),
            why: "exclude names the path /n".to_owned(),
            id: id(),
            held: Some(Generation(2)),
            with,
            file,
        }
    }

    #[test]
    fn the_files_one_rule_names_take_one_line() {
        let outputs = [
            output(&[("/n/a.md", "rule one"), ("/n/b.md", "rule two")]),
            output(&[("/n/c.md", "rule one")]),
        ];
        assert_eq!(
            lines(&excluded(&outputs)),
            [
                "bilbo: excluded 2 files: rule one",
                "bilbo: excluded /n/b.md: rule two",
            ]
        );
        assert!(excluded(&[output(&[])]).is_empty());
    }

    #[test]
    fn a_forgotten_entry_says_how_to_have_it_back_or_how_to_read_what_it_held() {
        assert_eq!(
            lines(&forgot(&[
                left("/n/a b.md", 0, true),
                left("/n/gone.md", 0, false),
                left("/n/s", 1, true),
                left("/n/t", 3, false),
                left("/n/bad\u{7}.md", 0, true),
            ])),
            [
                "bilbo: forgot /n/a b.md: exclude names the path /n; once no rule names it, bilbo remember '/n/a b.md' keeps it again".to_owned(),
                format!("bilbo: forgot /n/gone.md: exclude names the path /n; bilbo read {ID}#g2 prints the outline of what it held"),
                "bilbo: forgot /n/s and 1 entry belonging to it: exclude names the path /n; once no rule names it, bilbo remember /n/s keeps it again".to_owned(),
                format!("bilbo: forgot /n/t and 3 entries belonging to it: exclude names the path /n; bilbo read {ID}#g2 prints the outline of what it held"),
                "bilbo: forgot /n/bad\\u{7}.md: exclude names the path /n".to_owned(),
            ]
        );
    }
}
