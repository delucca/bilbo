pub mod read;

use std::path::{Path, PathBuf};

use crate::session::dialect::{Dialect, Evidence};
use crate::session::json::{self, Value};

pub const SCHEMA: &str = "hermes-session/v1";

pub fn dialect(line: &Value) -> Option<Evidence> {
    if line.get("schema").and_then(Value::as_str) != Some(SCHEMA) {
        return None;
    }
    match line.get("record").and_then(Value::as_str) {
        Some("session" | "message") => Some(Evidence::Sure(Dialect::Hermes)),
        _ => Some(Evidence::Maybe(Dialect::Hermes)),
    }
}

pub fn is_session_file(label: &Path) -> bool {
    label
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("hermes-"))
        .and_then(|rest| rest.strip_suffix(".jsonl"))
        .is_some_and(|stem| !stem.is_empty())
}

pub fn is_subagent_path(label: &Path) -> bool {
    is_session_file(label)
        && label
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|dir| dir == "subagents")
}

/// The exporter owns filename normalization. Only accept a safe stem, never a path.
/// Canonical IDs in v1 headers already are their filename stems.
pub fn parent_candidates(label: &Path, bytes: &[u8], wide: usize) -> Vec<PathBuf> {
    if !is_subagent_path(label) {
        return Vec::new();
    }
    let Some(end) = bytes.iter().position(|&byte| byte == b'\n') else {
        return Vec::new();
    };
    let Some(header) = json::parse(&bytes[..end], wide) else {
        return Vec::new();
    };
    let field = |key| header.get(key).and_then(Value::as_str);
    if field("schema") != Some(SCHEMA)
        || field("record") != Some("session")
        || field("lineage_kind") != Some("subagent")
        || field("session_id") == field("parent_session_id")
    {
        return Vec::new();
    }
    let Some(stem) = field("parent_file_id").or_else(|| field("parent_session_id")) else {
        return Vec::new();
    };
    if stem.is_empty()
        || stem.len() > 120
        || stem.starts_with('.')
        || stem.contains("..")
        || !stem
            .bytes()
            .all(|b| matches!(b,b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
    {
        return Vec::new();
    }
    let name = format!("hermes-{stem}.jsonl");
    let Some(folder) = label.parent() else {
        return Vec::new();
    };
    folder
        .parent()
        .into_iter()
        .chain([folder])
        .map(|p| p.join(&name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermes_filenames_and_subagent_folders_are_recognised() {
        assert!(is_session_file(Path::new("/exp/hermes-cli_001.jsonl")));
        assert!(is_subagent_path(Path::new(
            "/exp/subagents/hermes-sub_001.jsonl"
        )));
        for name in ["hermes-.jsonl", "notes.jsonl", "hermes-cli_001.json"] {
            assert!(!is_session_file(Path::new(name)));
        }
    }

    #[test]
    fn parent_lookup_accepts_exported_stems_but_not_paths_or_continuations() {
        let label = Path::new("/exp/subagents/hermes-child.jsonl");
        for (stem, lineage, linked) in [
            ("tg_chat_42--0123456789abcdef", "subagent", true),
            ("../outside", "subagent", false),
            ("parent", "compression", false),
        ] {
            let header = format!(
                "{{\"schema\":\"{SCHEMA}\",\"record\":\"session\",\"session_id\":\"child\",\"parent_session_id\":\"tg:chat/42\",\"parent_file_id\":\"{stem}\",\"lineage_kind\":\"{lineage}\"}}\n"
            );
            let paths = parent_candidates(label, header.as_bytes(), 32);
            if linked {
                assert_eq!(
                    paths,
                    [
                        PathBuf::from(format!("/exp/hermes-{stem}.jsonl")),
                        PathBuf::from(format!("/exp/subagents/hermes-{stem}.jsonl"))
                    ]
                );
            } else {
                assert!(paths.is_empty());
            }
        }
    }
}
