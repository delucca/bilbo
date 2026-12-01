pub mod read;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::session::dialect::{Dialect, Evidence};
use crate::session::is_uuid;
use crate::session::json::Value;

pub const SYSTEM: &str = ".system_generated";
pub const SUBAGENTS: &str = "subagents";
pub const LOGS: &str = "logs";
const TRANSCRIPT: &str = "transcript_full.jsonl";
pub const CREATED_AT: &str = "created_at";
const MARKER: &str = ".json";

const TYPES: [&str; 6] = [
    "USER_INPUT",
    "PLANNER_RESPONSE",
    "GENERIC",
    "SYSTEM_MESSAGE",
    "CHECKPOINT",
    "ERROR_MESSAGE",
];

pub fn dialect(line: &Value) -> Option<Evidence> {
    match (line.get("type"), line.get("step_index")) {
        (Some(Value::Str(kind)), Some(Value::Int(_))) if TYPES.contains(&kind.as_str()) => {
            Some(if read::renders(line) {
                Evidence::Sure(Dialect::Agy)
            } else {
                Evidence::Maybe(Dialect::Agy)
            })
        }
        _ => None,
    }
}

pub fn is_conversation(folder: &Path) -> bool {
    folder
        .file_name()
        .is_some_and(|name| is_uuid(name.as_encoded_bytes()))
}

pub fn transcript_of(conversation: &Path) -> PathBuf {
    conversation.join(SYSTEM).join(LOGS).join(TRANSCRIPT)
}

pub fn conversation_on_path(folder: &Path) -> Option<&Path> {
    let system = match folder.file_name()? {
        name if name == SYSTEM => folder,
        name if name == LOGS => folder
            .parent()
            .filter(|up| up.file_name() == Some(OsStr::new(SYSTEM)))?,
        _ => return None,
    };
    system
        .parent()
        .filter(|conversation| is_conversation(conversation))
}

pub fn conversation_of(transcript: &Path) -> Option<&Path> {
    if transcript.file_name() != Some(OsStr::new(TRANSCRIPT)) {
        return None;
    }
    let logs = transcript.parent()?;
    if logs.file_name() != Some(OsStr::new(LOGS)) {
        return None;
    }
    conversation_on_path(logs)
}

pub fn child(marker: &OsStr) -> Option<String> {
    let id = marker.to_str()?.strip_suffix(MARKER)?;
    is_uuid(id.as_bytes()).then(|| id.to_ascii_lowercase())
}

pub fn id_of(conversation: &Path) -> Option<String> {
    Some(conversation.file_name()?.to_str()?.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use crate::session::dialect::{Dialect, Evidence};
    use crate::session::json;

    use super::dialect;

    fn evidence(line: &str) -> Option<Evidence> {
        let value = json::parse(line.as_bytes(), 32).expect("the test writes JSON");
        dialect(&value)
    }

    #[test]
    fn a_line_is_agys_by_its_type_and_its_whole_step_index() {
        for line in [
            r#"{"type":"USER_INPUT","step_index":0,"content":"hello"}"#,
            r#"{"type":"PLANNER_RESPONSE","step_index":0,"content":"hello"}"#,
            r#"{"type":"GENERIC","step_index":0}"#,
            r#"{"type":"SYSTEM_MESSAGE","step_index":0,"source":"SYSTEM","content":"hello"}"#,
            r#"{"type":"CHECKPOINT","step_index":0,"content":"hello"}"#,
        ] {
            assert_eq!(evidence(line), Some(Evidence::Sure(Dialect::Agy)), "{line}");
        }
        assert_eq!(
            evidence(r#"{"type":"ERROR_MESSAGE","step_index":0}"#),
            Some(Evidence::Maybe(Dialect::Agy))
        );
        assert_eq!(
            evidence(
                r#"{"type":"SYSTEM_MESSAGE","step_index":0,"source":"SYSTEM_SDK","content":"hello"}"#
            ),
            Some(Evidence::Maybe(Dialect::Agy))
        );
        for line in [
            r#"{"type":"generic","step_index":0}"#,
            r#"{"type":"SOMETHING_NEW","step_index":0}"#,
            r#"{"type":"GENERIC","step_index":"0"}"#,
            r#"{"type":"GENERIC","step_index":0.5}"#,
            r#"{"type":"GENERIC","step_index":1.0}"#,
            r#"{"type":"GENERIC"}"#,
            r#"{"type":3,"step_index":0}"#,
            r#"{"step_index":0}"#,
        ] {
            assert_eq!(evidence(line), None, "{line}");
        }
    }
}
