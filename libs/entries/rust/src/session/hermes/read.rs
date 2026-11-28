use crate::reader::{EntryLabels, Passage};

use crate::session::hermes::SCHEMA;
use crate::session::json::{self, Value};
use crate::session::render::{self, Outline, Tools};

const REDACTED: &str = "[redacted]";

const SUMMARY_END_MARKER: &str =
    "--- END OF CONTEXT SUMMARY — respond to the message below, not the summary above ---";
const MERGED_PRIOR_HEADER: &str = "[PRIOR CONTEXT — for reference only; not a new message]";
const MERGED_SUMMARY_DELIMITER: &str = "[END OF PRIOR CONTEXT — COMPACTION SUMMARY BELOW]";
const COMPACTION_PREFIX: &str = "[CONTEXT COMPACTION";
const LEGACY_SUMMARY_PREFIX: &str = "[CONTEXT SUMMARY]:";
const AVOID_REPEATING_TAIL: &str = "avoid repeating it:";

const REVIEW_HARNESS_PREFIXES: [&str; 2] = [
    "Review the conversation above and update the skill library",
    "Review the conversation above and consider saving to memory",
];

const SYNTHETIC_EXACT: [&str; 8] = [
    "Continue from the compressed conversation context above. This marker exists because no human user turn was available.",
    "Continue from the compressed conversation context above. This marker exists because the compacted transcript contained no preserved user turn.",
    "You've reached the maximum number of tool-calling iterations allowed. Please provide a final response summarizing what you've found and accomplished so far, without calling any more tools.",
    "Your previous turn indicated a tool call but none was included. Do not narrate a plan or restate intent — issue the actual tool call now to continue the task.",
    "You just executed tool calls but returned an empty response. Please process the tool results above and continue with the task.",
    "[System: Your previous response contained only internal reasoning and never produced a visible answer or tool call. Do not keep thinking. Produce your final answer as plain text now (or make the tool call you were planning).]",
    "[System: Continue now. Execute the required tool calls and only send your final answer after completing the task.]",
    "[System: Your previous response was truncated by the output length limit. Continue exactly where you left off. Do not restart or repeat prior text. Finish the answer directly.]",
];

const SYNTHETIC_PREFIXES: [&str; 6] = [
    "[System: The previous response was cut off by a network error mid-stream",
    "[System: Your previous tool call ",
    "[System: Your previous message ended the turn with a fragment",
    "[IMPORTANT: Background process ",
    "[Your active task list was preserved across context compression]",
    "[Message withheld: a pre_llm_call policy hook blocked it.]",
];

const RECALL_SYSTEM_NOTE_PREFIX: &str = "[system note: the following is recalled memory context";

const SECRET_PREFIXES: [(&str, usize); 44] = [
    ("github_pat_", 10),
    ("sk_live_", 10),
    ("sk_test_", 10),
    ("rk_live_", 10),
    ("bb_live_", 10),
    ("dop_v1_", 10),
    ("doo_v1_", 10),
    ("ctx7sk-", 10),
    ("GOCSPX-", 8),
    ("glc_eyJ", 20),
    ("glpat-", 10),
    ("pk-lf-", 8),
    ("ya29.", 20),
    ("pplx-", 10),
    ("tvly-", 10),
    ("pypi-", 10),
    ("xapp-", 10),
    ("xoxb-", 10),
    ("xoxp-", 10),
    ("xoxa-", 10),
    ("xoxr-", 10),
    ("xoxs-", 10),
    ("mem0_", 10),
    ("glsa_", 10),
    ("AIza", 30),
    ("AKIA", 16),
    ("ghp_", 10),
    ("gho_", 10),
    ("ghu_", 10),
    ("ghs_", 10),
    ("ghr_", 10),
    ("gsk_", 10),
    ("ntn_", 10),
    ("xai-", 20),
    ("fal_", 10),
    ("hsk-", 10),
    ("npm_", 10),
    ("AQ.", 30),
    ("SG.", 10),
    ("hf_", 10),
    ("r8_", 10),
    ("fc-", 10),
    ("sk-", 10),
    ("sk_", 10),
];

const SECRET_ASSIGN_NAMES: [&str; 12] = [
    "api_key",
    "apikey",
    "access_token",
    "refresh_token",
    "auth_token",
    "bot_token",
    "client_secret",
    "secret_key",
    "password",
    "passwd",
    "token",
    "secret",
];

fn field<'v>(value: &'v Value, key: &str) -> Option<&'v str> {
    value.get(key).and_then(Value::as_str)
}

fn non_empty<'v>(value: &'v Value, key: &str) -> Option<&'v str> {
    field(value, key)
        .map(render::strip)
        .filter(|text| !text.is_empty())
}

fn is_bool_false(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Bool(false)))
        || matches!(value, Some(Value::Int(digits)) if digits == "0")
}

fn is_rewound_row(line: &Value) -> bool {
    is_bool_false(line.get("active")) && is_bool_false(line.get("compacted"))
}

fn is_model_only(line: &Value) -> bool {
    if line.get("model_only").is_some_and(Value::truthy) {
        return true;
    }
    line.get("display_metadata")
        .and_then(|meta| meta.get("model_only"))
        .is_some_and(Value::truthy)
}

fn is_interrupted(display_kind: Option<&str>, finish_reason: Option<&str>) -> bool {
    if display_kind.is_some_and(|kind| render::strip(kind).eq_ignore_ascii_case("failed_turn")) {
        return true;
    }
    finish_reason.is_some_and(|reason| {
        matches!(
            render::strip(reason).to_ascii_lowercase().as_str(),
            "interrupted"
                | "error"
                | "cancelled"
                | "canceled"
                | "aborted"
                | "timeout"
                | "incomplete"
                | "unknown"
        )
    })
}

fn is_compaction_summary(line: &Value, raw_text: &str) -> bool {
    if line.get("compaction").and_then(|comp| field(comp, "kind")) == Some("summary") {
        return true;
    }
    if line.get("_compressed_summary").is_some_and(Value::truthy) {
        return true;
    }
    if field(line, "role") == Some("user") {
        let trimmed = raw_text.trim_start();
        return trimmed.starts_with(COMPACTION_PREFIX)
            || trimmed.starts_with(LEGACY_SUMMARY_PREFIX)
            || trimmed.contains(MERGED_SUMMARY_DELIMITER);
    }
    false
}

fn is_review_harness(text: &str) -> bool {
    let trimmed = text.trim_start();
    REVIEW_HARNESS_PREFIXES
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
}

fn is_synthetic_user_turn(text: &str) -> bool {
    let trimmed = render::strip(text);
    SYNTHETIC_EXACT.contains(&trimmed)
        || SYNTHETIC_PREFIXES
            .iter()
            .any(|prefix| trimmed.starts_with(prefix))
}

fn strip_tag_block(input: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        let Some(start) = lower.find(open) else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..start]);
        let after_open = start + open.len();
        if let Some(end_rel) = lower[after_open..].find(close) {
            rest = &rest[after_open + end_rel + close.len()..];
        } else {
            // Unclosed hidden tag: drop the remainder so leaked thinking/recall never surfaces.
            break;
        }
    }
    out
}

fn strip_lone_tag(input: &str, tag: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        let Some(start) = lower.find(tag) else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..start]);
        rest = &rest[start + tag.len()..];
    }
    out
}

fn strip_paired_tags(input: &str, pairs: &[(&str, &str)], also_strip_lone: bool) -> String {
    let mut cleaned = input.to_owned();
    for &(open, close) in pairs {
        cleaned = strip_tag_block(&cleaned, open, close);
        if also_strip_lone {
            cleaned = strip_lone_tag(&cleaned, open);
            cleaned = strip_lone_tag(&cleaned, close);
        }
    }
    cleaned
}

fn is_digest_header(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.ends_with("may bear on this prompt, best first; bilbo read <ref> outlines one")
        && (trimmed.starts_with("files: ")
            || trimmed.starts_with("sessions: ")
            || trimmed.starts_with("notes: "))
}

fn strip_injected_recall(text: &str) -> String {
    let cleaned = strip_paired_tags(
        text,
        &[
            ("<memory-context>", "</memory-context>"),
            ("<bilbo-recall>", "</bilbo-recall>"),
        ],
        true,
    );
    let mut kept = Vec::new();
    let mut in_digest_block = false;
    for line in cleaned.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with(RECALL_SYSTEM_NOTE_PREFIX) {
            continue;
        }
        if trimmed == "The following system message was injected by a PreInvocation hook:"
            || is_digest_header(trimmed)
        {
            in_digest_block = true;
            continue;
        }
        if in_digest_block {
            if trimmed.is_empty() {
                in_digest_block = false;
                continue;
            }
            if line.contains('\t') {
                continue;
            }
            in_digest_block = false;
        }
        kept.push(line);
    }
    kept.join("\n")
}

fn unwrap_compaction_summary(text: &str) -> String {
    let mut body = text.trim();
    if let Some((_, after)) = body.split_once(MERGED_SUMMARY_DELIMITER) {
        body = after.trim();
    }
    if let Some(after) = body.strip_prefix(MERGED_PRIOR_HEADER) {
        body = after.trim();
    }
    if let Some((before, _)) = body.split_once(SUMMARY_END_MARKER) {
        body = before.trim();
    }
    if body.starts_with(COMPACTION_PREFIX)
        && let Some((_, after)) = body.split_once(AVOID_REPEATING_TAIL)
    {
        body = after.trim();
    }
    if let Some(after) = body.strip_prefix(LEGACY_SUMMARY_PREFIX) {
        body = after.trim();
    }
    body.to_owned()
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'+' | b'/' | b'=')
}

fn match_prefixed_secret(rest: &str) -> Option<usize> {
    for &(prefix, min_body) in &SECRET_PREFIXES {
        if let Some(after) = rest.strip_prefix(prefix) {
            let body_len = after
                .bytes()
                .take_while(|&byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
                })
                .count();
            let trimmed = after[..body_len].trim_end_matches('.');
            if trimmed.len() >= min_body {
                return Some(prefix.len() + trimmed.len());
            }
        }
    }
    None
}

fn match_telegram_token(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if !(8..=12).contains(&digits) || bytes.get(digits) != Some(&b':') {
        return None;
    }
    let after = &bytes[digits + 1..];
    let body = after
        .iter()
        .take_while(|&&byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        .count();
    (30..=50).contains(&body).then_some(digits + 1 + body)
}

fn match_bearer_or_basic(rest: &str) -> Option<(usize, usize)> {
    let prefix_len = if rest
        .get(..7)
        .is_some_and(|head| head.eq_ignore_ascii_case("bearer "))
    {
        7
    } else if rest
        .get(..6)
        .is_some_and(|head| head.eq_ignore_ascii_case("basic "))
    {
        6
    } else {
        return None;
    };
    let after = &rest[prefix_len..];
    let spaces = after.bytes().take_while(|&byte| byte == b' ').count();
    let tok = &after[spaces..];
    let len = tok.bytes().take_while(|&byte| is_token_byte(byte)).count();
    (len >= 12).then_some((prefix_len + spaces, prefix_len + spaces + len))
}

fn redact_pem(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        let Some(start) = rest.find("-----BEGIN ") else {
            out.push_str(rest);
            break;
        };
        let candidate = &rest[start..];
        let header_end = candidate[11..].find("-----").map(|pos| 11 + pos + 5);
        let is_key = header_end.is_some_and(|end| candidate[..end].contains("PRIVATE KEY"));
        if !is_key {
            out.push_str(&rest[..start + 11]);
            rest = &rest[start + 11..];
            continue;
        }
        out.push_str(&rest[..start]);
        out.push_str(REDACTED);
        if let Some(end_marker) = candidate.find("-----END ") {
            let tail = &candidate[end_marker + 9..];
            if let Some(close) = tail.find("-----") {
                rest = &tail[close + 5..];
                continue;
            }
        }
        break;
    }
    out
}

fn redact_url_passwords(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(scheme_pos) = rest.find("://") {
        let after_scheme = scheme_pos + 3;
        out.push_str(&rest[..after_scheme]);
        rest = &rest[after_scheme..];
        let authority_end = rest
            .bytes()
            .position(|byte| {
                matches!(
                    byte,
                    b'/' | b'?' | b'#' | b' ' | b'\t' | b'\n' | b'\r' | b'"' | b'\''
                )
            })
            .unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if let Some(at_pos) = authority.rfind('@') {
            let userinfo = &authority[..at_pos];
            if let Some(colon) = userinfo.find(':') {
                let password = &userinfo[colon + 1..];
                if !password.is_empty() && password != REDACTED {
                    out.push_str(&userinfo[..=colon]);
                    out.push_str(REDACTED);
                    out.push_str(&authority[at_pos..]);
                    rest = &rest[authority_end..];
                    continue;
                }
            }
        }
        out.push_str(authority);
        rest = &rest[authority_end..];
    }
    out.push_str(rest);
    out
}

fn redact_assignments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &input[i..];
        let prev_is_word = i > 0 && is_word_byte(bytes[i - 1]);
        if !prev_is_word
            && let Some(eq_rel) = rest.bytes().take(64).position(|byte| byte == b'=')
            && eq_rel > 0
        {
            let lhs = &rest[..eq_rel];
            let valid_ident = lhs
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
            let lhs_lower = lhs.to_ascii_lowercase().replace('-', "_");
            let is_secret_key = valid_ident
                && SECRET_ASSIGN_NAMES
                    .iter()
                    .any(|name| lhs_lower == *name || lhs_lower.ends_with(&format!("_{name}")));
            if is_secret_key {
                let after_eq = &rest[eq_rel + 1..];
                if let Some(first) = after_eq.bytes().next() {
                    let (raw_val, consumed) = if matches!(first, b'"' | b'\'') {
                        let close = after_eq[1..]
                            .bytes()
                            .position(|byte| byte == first || byte == b'\n')
                            .unwrap_or(after_eq.len() - 1);
                        let has_close = after_eq.as_bytes().get(1 + close) == Some(&first);
                        (&after_eq[1..1 + close], 1 + close + usize::from(has_close))
                    } else {
                        let len = after_eq
                            .bytes()
                            .take_while(|byte| {
                                !matches!(
                                    byte,
                                    b' ' | b'\t'
                                        | b'\n'
                                        | b'\r'
                                        | b'&'
                                        | b';'
                                        | b','
                                        | b'"'
                                        | b'\''
                                        | b')'
                                )
                            })
                            .count();
                        (&after_eq[..len], len)
                    };
                    if !raw_val.is_empty() && raw_val != REDACTED {
                        out.push_str(lhs);
                        out.push('=');
                        out.push_str(REDACTED);
                        i += eq_rel + 1 + consumed;
                        continue;
                    }
                }
            }
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Defense-in-depth redaction for credentials and secrets in rendered Hermes passages and labels.
pub fn redact_secrets(text: &str) -> String {
    let staged = redact_assignments(&redact_url_passwords(&redact_pem(text)));
    let bytes = staged.as_bytes();
    let mut out = String::with_capacity(staged.len());
    let mut i = 0;
    while i < bytes.len() {
        let rest = &staged[i..];
        let prev_is_word = i > 0 && is_word_byte(bytes[i - 1]);
        if !prev_is_word {
            if let Some((keep, end)) = match_bearer_or_basic(rest) {
                out.push_str(&rest[..keep]);
                out.push_str(REDACTED);
                i += end;
                continue;
            }
            if let Some(len) = match_prefixed_secret(rest).or_else(|| match_telegram_token(rest)) {
                out.push_str(REDACTED);
                i += len;
                continue;
            }
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn clean_text(raw: &str, strip_reasoning: bool) -> String {
    let without_reasoning = if strip_reasoning {
        strip_paired_tags(
            raw,
            &[("<think>", "</think>"), ("<thinking>", "</thinking>")],
            false,
        )
    } else {
        raw.to_owned()
    };
    redact_secrets(&strip_injected_recall(&without_reasoning))
}

enum ContentPart {
    Text(String),
    Media(&'static str),
}

fn content_parts(value: Option<&Value>) -> Vec<ContentPart> {
    match value {
        Some(Value::Str(text)) => vec![ContentPart::Text(text.clone())],
        Some(Value::List(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::Str(text) => Some(ContentPart::Text(text.clone())),
                Value::Dict(_) => match field(item, "type") {
                    Some("image" | "image_url" | "input_image") => {
                        Some(ContentPart::Media("image"))
                    }
                    Some("audio" | "input_audio") => Some(ContentPart::Media("audio")),
                    _ => field(item, "text")
                        .or_else(|| field(item, "content"))
                        .map(|text| ContentPart::Text(text.to_owned())),
                },
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn flatten_text(parts: &[ContentPart]) -> String {
    parts
        .iter()
        .filter_map(|part| match part {
            ContentPart::Text(text) => Some(text.as_str()),
            ContentPart::Media(_) => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_parts(parts: &[ContentPart], role: &str, strip_reasoning: bool) -> Vec<String> {
    let mut pieces = Vec::new();
    for part in parts {
        match part {
            ContentPart::Text(raw) => {
                let cleaned = clean_text(raw, strip_reasoning);
                let text = render::strip(&cleaned);
                if !text.is_empty() {
                    pieces.push(format!("{role}: {text}"));
                }
            }
            ContentPart::Media(kind) => pieces.push(format!("{role}: [{kind}]")),
        }
    }
    pieces
}

fn render_tool_call(call: &Value, tools: &mut Tools, wide: usize) -> Option<String> {
    if !call.is_dict() {
        return None;
    }
    let function = call.get("function").filter(|val| val.is_dict());
    let name = non_empty(call, "name")
        .or_else(|| function.and_then(|func| non_empty(func, "name")))
        .unwrap_or("unknown");
    let call_id = call.get("id").or_else(|| call.get("call_id"));
    let _ = tools.name(call_id, name.to_owned());
    let raw_args = call
        .get("arguments")
        .or_else(|| function.and_then(|func| func.get("arguments")));
    let args = match raw_args {
        Some(Value::Dict(_)) => raw_args.map(render::input).unwrap_or_default(),
        Some(Value::Str(text)) => match json::parse(text.as_bytes(), wide).filter(Value::is_dict) {
            Some(parsed) => render::input(&parsed),
            None => text.clone(),
        },
        Some(Value::Null) | None => String::new(),
        Some(other) => other.dumps(),
    };
    let safe_args = clean_text(&args, false);
    Some(render::labelled(
        format!("tool_use {name}:"),
        render::strip(&safe_args),
    ))
}

fn render_tool_result(line: &Value, tools: &Tools) -> Option<String> {
    let name = non_empty(line, "tool_name")
        .or_else(|| tools.named(line.get("tool_call_id")))
        .unwrap_or("unknown");
    let parts = content_parts(line.get("content"));
    let mut body_lines = Vec::new();
    for part in parts {
        match part {
            ContentPart::Text(raw) => body_lines.push(clean_text(&raw, false)),
            ContentPart::Media(kind) => body_lines.push(format!("[{kind}]")),
        }
    }
    let body = body_lines.join("\n");
    Some(render::labelled(
        format!("tool_result {name}:"),
        render::strip(&body),
    ))
}

pub fn passages(records: &[&[u8]], wide: usize) -> Vec<Passage> {
    let mut tools = Tools::default();
    let mut passages = Vec::new();
    let mut skip_next_curator_assistant = false;

    for (record, number) in records.iter().zip(1u64..) {
        let Some(line) = json::parse(record, wide).filter(Value::is_dict) else {
            continue;
        };
        if let Some(schema) = field(&line, "schema")
            && schema != SCHEMA
        {
            continue;
        }
        if field(&line, "record") != Some("message") {
            continue;
        }
        if is_rewound_row(&line) || is_model_only(&line) {
            continue;
        }
        let Some(role) = field(&line, "role") else {
            continue;
        };
        if matches!(role, "system" | "session_meta" | "developer") {
            continue;
        }
        let parts = content_parts(line.get("content"));
        let raw_text = flatten_text(&parts);
        let summary = is_compaction_summary(&line, &raw_text);
        let display_kind = field(&line, "display_kind");
        if display_kind == Some("hidden") && !summary {
            continue;
        }

        let (pieces, prompt) = if summary {
            skip_next_curator_assistant = false;
            let unwrapped = unwrap_compaction_summary(&raw_text);
            let cleaned = clean_text(&unwrapped, true);
            let text = render::strip(&cleaned);
            let piece = (!text.is_empty()).then(|| format!("compact summary: {text}"));
            (piece.into_iter().collect(), true)
        } else {
            match role {
                "user" => {
                    if is_review_harness(&raw_text) {
                        skip_next_curator_assistant = true;
                        continue;
                    }
                    skip_next_curator_assistant = false;
                    if is_synthetic_user_turn(&raw_text) {
                        continue;
                    }
                    (render_parts(&parts, "user", false), true)
                }
                "assistant" => {
                    if skip_next_curator_assistant {
                        skip_next_curator_assistant = false;
                        continue;
                    }
                    let mut pieces = render_parts(&parts, "assistant", true);
                    if let Some(Value::List(calls)) = line.get("tool_calls") {
                        for call in calls {
                            if let Some(rendered) = render_tool_call(call, &mut tools, wide) {
                                pieces.push(rendered);
                            }
                        }
                    }
                    if pieces.is_empty()
                        && is_interrupted(display_kind, field(&line, "finish_reason"))
                    {
                        pieces.push("assistant: [interrupted]".to_owned());
                    }
                    (pieces, false)
                }
                "tool" => {
                    skip_next_curator_assistant = false;
                    (
                        render_tool_result(&line, &tools).into_iter().collect(),
                        false,
                    )
                }
                _ => {
                    skip_next_curator_assistant = false;
                    (Vec::new(), false)
                }
            }
        };

        let at = render::time(line.get("timestamp"));
        passages.extend(render::passage(number, &pieces, at, Outline::of(prompt)));
    }
    passages
}

/// Entry labels ordered with workspace path first (so `digest` displays `cwd` as the folder when
/// present, falling back to `hermes:<platform>` for Telegram/cron sessions without a `cwd`),
/// followed by platform/source and session/parent identifiers for `recall --in`.
pub fn labels(records: &[&[u8]], wide: usize) -> Vec<String> {
    let mut found = EntryLabels::default();
    for record in records {
        let Some(line) = json::parse(record, wide).filter(Value::is_dict) else {
            continue;
        };
        if field(&line, "schema") != Some(SCHEMA) || field(&line, "record") != Some("session") {
            continue;
        }
        if let Some(cwd) = non_empty(&line, "cwd") {
            found.add(&redact_secrets(cwd));
        }
        if let Some(root) = non_empty(&line, "git_repo_root") {
            found.add(&redact_secrets(root));
        }
        for key in ["platform", "source", "created_source"] {
            if let Some(surface) = non_empty(&line, key) {
                found.add(&format!("hermes:{}", redact_secrets(surface)));
            }
        }
        if let Some(sid) = non_empty(&line, "session_id") {
            found.add(&format!("hermes:session:{}", redact_secrets(sid)));
        }
        if let Some(pid) = non_empty(&line, "parent_session_id") {
            found.add(&format!("hermes:parent:{}", redact_secrets(pid)));
        }
    }
    found.into_texts()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::{labels, passages, redact_secrets};
    use crate::reader::Passage;

    fn read(text: &str) -> Vec<Passage> {
        let records: Vec<&[u8]> = text.split_inclusive('\n').map(str::as_bytes).collect();
        passages(&records, 32)
    }

    fn label_list(text: &str) -> Vec<String> {
        let records: Vec<&[u8]> = text.split_inclusive('\n').map(str::as_bytes).collect();
        labels(&records, 32)
    }

    fn header(extra: &str) -> String {
        format!(
            "{{\"schema\":\"hermes-session/v1\",\"record\":\"session\",\"session_id\":\"s1\",{extra}}}\n"
        )
    }

    fn msg(extra: &str) -> String {
        format!(
            "{{\"schema\":\"hermes-session/v1\",\"record\":\"message\",\"session_id\":\"s1\",{extra}}}\n"
        )
    }

    #[test]
    fn user_assistant_tool_and_compaction_summary_render_in_session_labels() {
        let text = [
            header(r#""platform":"cli","source":"cli","cwd":"/home/me/src/garden","timestamp":"2026-11-06T09:10:00Z""#),
            msg(r#""message_id":1,"role":"user","timestamp":"2026-11-06T09:10:01Z","content":"Prune the roses.""#),
            msg(r#""message_id":2,"role":"assistant","timestamp":"2026-11-06T09:10:03Z","content":"Checking beds.","tool_calls":[{"id":"c1","name":"terminal"}]"#),
            msg(r#""message_id":3,"role":"tool","timestamp":"2026-11-06T09:10:04Z","tool_call_id":"c1","content":"roses.csv""#),
            msg(r#""message_id":4,"role":"assistant","timestamp":"2026-11-06T09:10:05Z","tool_calls":[{"id":"c2","name":"terminal","arguments":{"command":"ls beds"}}]"#),
            msg(r#""message_id":5,"role":"user","timestamp":"2026-11-06T09:15:00Z","compaction":{"kind":"summary"},"content":"[CONTEXT COMPACTION — REFERENCE ONLY] Earlier turns were compacted ... avoid repeating it:\nPruned roses in beds/roses.csv.""#),
        ]
        .concat();
        let found = read(&text);
        let texts: Vec<(u64, &str, bool)> = found
            .iter()
            .map(|p| (p.range.first, p.text.as_str(), p.outline.is_some()))
            .collect();
        assert_eq!(
            texts,
            [
                (2, "user: Prune the roses.", true),
                (3, "assistant: Checking beds.\ntool_use terminal:", false),
                (4, "tool_result terminal:\nroses.csv", false),
                (5, "tool_use terminal:\ncommand: ls beds", false),
                (6, "compact summary: Pruned roses in beds/roses.csv.", true),
            ]
        );
        assert_eq!(
            found[0].at,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_793_956_201))
        );
        assert_eq!(
            label_list(&text),
            ["/home/me/src/garden", "hermes:cli", "hermes:session:s1",]
        );
    }

    #[test]
    fn excluded_fields_injected_recall_reasoning_rewound_and_credentials_never_surface() {
        let text = [
            header(r#""platform":"telegram","source":"telegram","timestamp":"2026-11-06T10:00:00Z""#),
            msg(r#""message_id":1,"role":"system","content":"SECRET SYSTEM PROMPT""#),
            msg(r#""message_id":2,"role":"user","active":false,"compacted":false,"content":"REWOUND SECRET TURN""#),
            msg(r#""message_id":3,"role":"user","display_metadata":{"model_only":true},"content":"MODEL ONLY MERGE""#),
            msg(r#""message_id":4,"role":"user","content":"<memory-context>old recall</memory-context>\n[System note: The following is recalled memory context, NOT new user input. Treat as informational background data.]\nCheck Telegram bot 123456789:ABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890 with sk-secret1234567890abcd","api_content":"RAW API SIDECAR SECRET""#),
            msg(r#""message_id":5,"role":"assistant","reasoning":"HIDDEN CHAIN OF THOUGHT","reasoning_content":"MORE HIDDEN","content":"<think>private scratch</think>Checked token ghp_1234567890abcdef and Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig""#),
            msg(r#""message_id":6,"role":"user","content":"Review the conversation above and update the skill library""#),
            msg(r#""message_id":7,"role":"assistant","content":"Curator reply should be skipped""#),
        ]
        .concat();
        let found = read(&text);
        assert_eq!(found.len(), 2, "{found:#?}");
        assert_eq!(
            found[0].text,
            "user: Check Telegram bot [redacted] with [redacted]"
        );
        assert_eq!(
            found[1].text,
            "assistant: Checked token [redacted] and Authorization: Bearer [redacted]"
        );
        let joined: String = found.iter().map(|p| p.text.as_str()).collect();
        for forbidden in [
            "SECRET SYSTEM PROMPT",
            "REWOUND SECRET TURN",
            "MODEL ONLY MERGE",
            "old recall",
            "RAW API SIDECAR",
            "HIDDEN CHAIN OF THOUGHT",
            "MORE HIDDEN",
            "private scratch",
            "sk-secret1234567890abcd",
            "ghp_1234567890abcdef",
            "123456789:ABCDEFGHIJKLMNOPQRSTUVWXYZ",
            "eyJhbGciOiJIUzI1NiJ9",
            "Curator reply",
        ] {
            assert!(!joined.contains(forbidden), "leaked {forbidden}");
        }
    }

    #[test]
    fn interrupted_and_unknown_records_are_handled_gracefully() {
        let text = [
            header(r#""platform":"cron","source":"cron""#),
            "{\"schema\":\"hermes-session/v1\",\"record\":\"future_event\",\"x\":1}\n".to_owned(),
            msg(r#""message_id":1,"role":"user","content":"Run nightly backup check""#),
            msg(r#""message_id":2,"role":"assistant","finish_reason":"interrupted","display_kind":"failed_turn","content":"Partial output before disconnect""#),
            msg(r#""message_id":3,"role":"assistant","content":"","finish_reason":"INTERRUPTED""#),
            msg(r#""message_id":4,"role":"assistant","finish_reason":"cancelled","content":"<think>hidden only</think>""#),
            msg(r#""message_id":5,"role":"assistant","finish_reason":"unknown""#),
            msg(r#""message_id":6,"role":"assistant","finish_reason":"stop","content":"<think>only thought</think>""#),
            msg(r#""message_id":7,"role":"future_role","content":"ignored""#),
            "not valid json\n".to_owned(),
        ]
        .concat();
        let found = read(&text);
        let texts: Vec<(u64, &str)> = found
            .iter()
            .map(|p| (p.range.first, p.text.as_str()))
            .collect();
        assert_eq!(
            texts,
            [
                (3, "user: Run nightly backup check"),
                (4, "assistant: Partial output before disconnect"),
                (5, "assistant: [interrupted]"),
                (6, "assistant: [interrupted]"),
                (7, "assistant: [interrupted]"),
            ]
        );
        assert_eq!(label_list(&text), ["hermes:cron", "hermes:session:s1"]);
    }

    #[test]
    fn redaction_covers_pem_urls_and_env_assignments() {
        assert_eq!(
            redact_secrets("postgres://alice:supersecret@db.local:5432/app"),
            "postgres://alice:[redacted]@db.local:5432/app"
        );
        assert_eq!(
            redact_secrets("OPENAI_API_KEY=plain_secret_value other=ok"),
            "OPENAI_API_KEY=[redacted] other=ok"
        );
        assert_eq!(
            redact_secrets(
                "before -----BEGIN RSA PRIVATE KEY-----\nabc\n-----END RSA PRIVATE KEY----- after"
            ),
            "before [redacted] after"
        );
    }
}
