use std::collections::VecDeque;

use crate::reader::Passage;
use crate::session::json::{self, Value};
use crate::session::render::{self, Outline};

const OPEN: &str = "<USER_REQUEST>";
const CLOSE: &str = "</USER_REQUEST>";
const CREATED: &str = "Created At:";
const COMPLETED: &str = "Completed At:";
const NO_NAME: &str = "unknown";

#[derive(Default)]
struct Held {
    calls: VecDeque<String>,
    spoken: bool,
}

fn field<'v>(value: &'v Value, name: &str) -> Option<&'v str> {
    value.get(name).and_then(Value::as_str)
}

fn text<'v>(value: &'v Value, name: &str) -> Option<&'v str> {
    field(value, name)
        .map(render::strip)
        .filter(|text| !text.is_empty())
}

fn request(content: &str) -> &str {
    let Some(start) = content.find(OPEN) else {
        return content;
    };
    let after = &content[start + OPEN.len()..];
    after.rfind(CLOSE).map_or(after, |end| &after[..end])
}

fn unstamped(content: &str) -> &str {
    let (first, rest) = content.split_once('\n').unwrap_or((content, ""));
    if !first.starts_with(CREATED) {
        return content;
    }
    let (second, after) = rest.split_once('\n').unwrap_or((rest, ""));
    if second.starts_with(COMPLETED) {
        after
    } else {
        rest
    }
}

fn call(item: &Value) -> Option<(&str, String)> {
    let name = field(item, "name")?;
    let args = match item.get("args") {
        None | Some(Value::Null) => String::new(),
        Some(args) => render::input(args),
    };
    Some((name, render::labelled(format!("tool_use {name}:"), &args)))
}

fn planned(record: &Value, held: &mut Held) -> Vec<String> {
    let mut pieces = Vec::new();
    if let Some(content) = text(record, "content") {
        pieces.push(format!("assistant: {content}"));
    }
    if let Some(Value::List(items)) = record.get("tool_calls") {
        for item in items {
            match call(item) {
                Some((name, piece)) => {
                    held.calls.push_back(name.to_owned());
                    pieces.push(piece);
                }
                None => held.calls.push_back(NO_NAME.to_owned()),
            }
        }
    }
    pieces
}

fn result(record: &Value, held: &mut Held) -> String {
    let name = held.calls.pop_front();
    let name = name.as_deref().unwrap_or(NO_NAME);
    let error = text(record, "error");
    let failed = matches!(field(record, "status"), Some("ERROR" | "INVALID")) || error.is_some();
    let mut parts = Vec::new();
    if let Some(content) = field(record, "content") {
        parts.push(render::strip(unstamped(content)).to_owned());
    }
    parts.extend(error.map(str::to_owned));
    if let Some(Value::List(items)) = record.get("media") {
        parts.extend(items.iter().map(|item| match field(item, "mime_type") {
            Some(kind) if !kind.is_empty() => format!("[media {kind}]"),
            _ => "[media]".to_owned(),
        }));
    }
    parts.retain(|part| !part.is_empty());
    let label = if failed { "tool_error" } else { "tool_result" };
    render::labelled(format!("{label} {name}:"), &parts.join("\n"))
}

fn read(record: &Value, held: &mut Held) -> Option<(Vec<String>, Outline)> {
    let kind = field(record, "type")?;
    if !super::TYPES.contains(&kind) {
        return None;
    }
    if kind != "GENERIC" {
        held.calls.clear();
    }
    let single =
        |piece: Option<String>, outline: Outline| (piece.into_iter().collect::<Vec<_>>(), outline);
    Some(match kind {
        "USER_INPUT" => {
            let user = field(record, "content")
                .map(|content| render::strip(request(content)))
                .filter(|request| !request.is_empty())
                .map(|request| format!("user: {request}"));
            held.spoken |= user.is_some();
            single(user, Outline::Listed)
        }
        "PLANNER_RESPONSE" => (planned(record, held), Outline::Skipped),
        "GENERIC" => (vec![result(record, held)], Outline::Skipped),
        "SYSTEM_MESSAGE" if field(record, "source") == Some("SYSTEM") => single(
            text(record, "content").map(|content| format!("system: {content}")),
            Outline::of(!held.spoken),
        ),
        "CHECKPOINT" => single(
            text(record, "content").map(|content| format!("compact summary: {content}")),
            Outline::Listed,
        ),
        _ => (Vec::new(), Outline::Skipped),
    })
}

pub fn renders(line: &Value) -> bool {
    read(line, &mut Held::default()).is_some_and(|(pieces, _)| !pieces.is_empty())
}

pub fn passages(records: &[&[u8]], wide: usize) -> Vec<Passage> {
    let mut held = Held::default();
    let mut passages = Vec::new();
    for (record, number) in records.iter().zip(1u64..) {
        let Some(line) = json::parse(record, wide).filter(Value::is_dict) else {
            continue;
        };
        let Some((pieces, outline)) = read(&line, &mut held) else {
            continue;
        };
        let at = render::time(line.get(super::CREATED_AT));
        passages.extend(render::passage(number, &pieces, at, outline));
    }
    passages
}

#[cfg(test)]
mod tests {
    use crate::reader::Passage;
    use crate::session::json::{self, Value};
    use crate::session::render;

    use super::passages;

    const CONVERSATION: &str = include_str!("../../../fixtures/session/agy-conversation.jsonl");
    const SUBAGENT: &str = include_str!("../../../fixtures/session/agy-subagent.jsonl");
    const P: &str = "3f9d2c1a-6b7e-4f50-8a21-9c4d5e6f7a8b";
    const C: &str = "1a7c0e5d-2b3f-4c68-9d70-1e2f3a4b5c6d";
    const GARDEN: &str = "/home/me/src/garden";
    const NORTH: &str = "/home/me/src/garden/beds/north.md";
    const HOME: &str = "/home/me/.gemini/antigravity-cli";
    const STAMP: &str = "Created At: 2026-11-08T09:00:00+00:00";

    fn read(text: &str) -> Vec<Passage> {
        let records: Vec<&[u8]> = text.split_inclusive('\n').map(str::as_bytes).collect();
        passages(&records, 32)
    }

    fn of(lines: &[&str]) -> Vec<Passage> {
        read(
            &lines
                .iter()
                .map(|line| format!("{line}\n"))
                .collect::<String>(),
        )
    }

    fn texts(lines: &[&str]) -> Vec<String> {
        of(lines).into_iter().map(|passage| passage.text).collect()
    }

    fn numbered(passages: &[Passage]) -> Vec<(u64, &str)> {
        passages
            .iter()
            .map(|passage| (passage.range.first, passage.text.as_str()))
            .collect()
    }

    fn listed(passages: &[Passage]) -> Vec<u64> {
        passages
            .iter()
            .filter(|passage| passage.outline.is_some())
            .map(|passage| passage.range.first)
            .collect()
    }

    fn time(text: &str) -> Option<std::time::SystemTime> {
        render::time(Some(&Value::Str(text.to_owned())))
    }

    const CALL: &str =
        r#"{"type":"PLANNER_RESPONSE","step_index":0,"tool_calls":[{"name":"t","args":{}}]}"#;
    const BARE: &str =
        r#"{"type":"GENERIC","step_index":1,"content":"Created At: 2026-11-08T09:00:00+00:00"}"#;
    const SYSTEM: &str =
        r#"{"type":"SYSTEM_MESSAGE","step_index":2,"source":"SYSTEM","content":"told"}"#;

    #[test]
    fn a_conversation_reads_in_the_labels_of_the_other_dialects() {
        let found = read(CONVERSATION);
        let wanted: Vec<(u64, String)> = vec![
            (1, "user: Mulch the north bed, then tell me how many bags are left in the shed.\n\nUse the bark mulch.".to_owned()),
            (3, format!("assistant: I'll count the bags first.\ntool_use run_command:\nCommandLine: ls shed/mulch\nCwd: {GARDEN}\nWaitMsBeforeAsync: 1000\ntoolAction: Listing the shed\ntoolSummary: List the mulch bags")),
            (4, "tool_result run_command:\nThe command completed with exit code 0.\nOutput:\nbark-1\nbark-2\nbark-3\nbark-4".to_owned()),
            (5, format!("tool_use view_file:\nAbsolutePath: {NORTH}\nStartLine: 1\nEndLine: 20\ntoolAction: Reading the bed's notes\ntoolSummary: Read north.md\ntool_use write_to_file:\nTargetFile: {NORTH}\nCodeContent: mulched: bark\nOverwrite: true\nDescription: Record the mulch\ntoolAction: Writing the bed's notes\ntoolSummary: Write north.md")),
            (6, format!("tool_result view_file:\nFile Path: {NORTH}\nTotal Lines: 2\nTotal Bytes: 26\n# North bed\nsown: carrots\n[media image/png]")),
            (7, "tool_error write_to_file:\nthe file is read-only".to_owned()),
            (8, format!("tool_use run_command:\nCommandLine: ./water.sh north\nCwd: {GARDEN}\nWaitMsBeforeAsync: 500\nIsDaemon: true\ntoolAction: Watering\ntoolSummary: Start the sprinkler")),
            (9, format!("tool_result run_command:\nThe command is running in the background.\nTask Description: ./water.sh north\nTask logs are available at {HOME}/brain/{P}/.system_generated/tasks/task-1.log")),
            (10, "tool_use invoke_subagent:\nSubagents: [{\"Prompt\": \"Count the bark mulch bags in the shed.\", \"Role\": \"counter\", \"TypeName\": \"general\"}]\ntoolAction: Starting a subagent\ntoolSummary: Count the bags".to_owned()),
            (11, format!("tool_result invoke_subagent:\nCreated the following subagents:\n{C}")),
            (12, "system: The following is a message from a subagent.\n<SYSTEM_MESSAGE>\nFour bags of bark mulch are left in the shed.\n</SYSTEM_MESSAGE>".to_owned()),
            (14, format!("compact summary: # Resuming from a checkpoint\n<summary>\nThe north bed was mulched with bark; four bags are left in the shed.\n</summary>\n<appDataDir>{HOME}</appDataDir>")),
            (15, "user: Now water it.".to_owned()),
            (16, "assistant: The bed is mulched and watered; four bags are left.".to_owned()),
        ];
        assert_eq!(
            numbered(&found),
            wanted
                .iter()
                .map(|(record, text)| (*record, text.as_str()))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_subagents_conversation_reads_from_its_task_on() {
        let found = read(SUBAGENT);
        let wanted = [
            (1, format!("system: The following is your task, from the conversation {P}.\n<SYSTEM_MESSAGE>\nCount the bark mulch bags in the shed.\n</SYSTEM_MESSAGE>")),
            (2, format!("tool_use run_command:\nCommandLine: ls shed/mulch | wc -l\nCwd: {GARDEN}\nWaitMsBeforeAsync: 1000\ntoolAction: Counting\ntoolSummary: Count the mulch bags")),
            (3, "tool_result run_command:\nThe command completed with exit code 0.\nOutput:\n4".to_owned()),
            (4, "assistant: Four bags of bark mulch are left in the shed.\ntool_use finish:\nok: true\nnote: counted\ntoolAction: Finishing\ntoolSummary: Report the count".to_owned()),
            (5, "tool_result finish:".to_owned()),
        ];
        assert_eq!(
            numbered(&found),
            wanted
                .iter()
                .map(|(record, text)| (*record, text.as_str()))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn each_piece_has_its_label_line_and_the_byte_it_starts_at() {
        let found = read(CONVERSATION);
        let third = found
            .iter()
            .find(|passage| passage.range.first == 3)
            .unwrap();
        let labels: Vec<(usize, &str)> = third
            .pieces
            .iter()
            .map(|piece| (piece.start, piece.label.as_str()))
            .collect();
        let after = "assistant: I'll count the bags first.".len() + 1;
        assert_eq!(
            labels,
            [(0, "assistant:"), (after, "tool_use run_command:")]
        );
        let fifth = found
            .iter()
            .find(|passage| passage.range.first == 5)
            .unwrap();
        let heads: Vec<&str> = fifth
            .pieces
            .iter()
            .map(|piece| piece.label.as_str())
            .collect();
        assert_eq!(heads, ["tool_use view_file:", "tool_use write_to_file:"]);
        for passage in &found {
            assert_eq!(passage.range.count, 1);
            assert_eq!(passage.ends, [passage.text.len()]);
        }
    }

    #[test]
    fn prompts_and_checkpoints_are_listed_and_each_passage_has_its_time() {
        let found = read(CONVERSATION);
        assert_eq!(listed(&found), [1, 14, 15]);
        let at = |record: u64| {
            found
                .iter()
                .find(|passage| passage.range.first == record)
                .and_then(|passage| passage.at)
        };
        assert_eq!(at(1), time("2026-11-08T09:00:00Z"));
        assert_eq!(at(4), time("2026-11-08T09:03:00Z"));
        let untimed =
            of(&[r#"{"type":"CHECKPOINT","step_index":0,"content":"x","created_at":"soon"}"#]);
        assert_eq!(untimed.len(), 1);
        assert_eq!(untimed[0].at, None);
    }

    #[test]
    fn a_system_message_before_the_first_user_passage_is_listed_and_stays_listed() {
        assert_eq!(listed(&read(SUBAGENT)), [1]);
        let user = r#"{"type":"USER_INPUT","step_index":1,"content":"<USER_REQUEST>hello</USER_REQUEST>"}"#;
        let found = of(&[SYSTEM, user, SYSTEM]);
        assert_eq!(found.len(), 3);
        assert_eq!(listed(&found), [1, 2]);
        let blank =
            r#"{"type":"USER_INPUT","step_index":0,"content":"<USER_REQUEST>  </USER_REQUEST>"}"#;
        assert_eq!(listed(&of(&[blank, SYSTEM])), [2]);
    }

    #[test]
    fn only_a_system_message_of_the_source_system_renders() {
        let message = |source: &str| {
            format!(
                r#"{{"type":"SYSTEM_MESSAGE","step_index":0,{source}"content":"The following is x"}}"#
            )
        };
        assert_eq!(
            texts(&[&message(r#""source":"SYSTEM","#)]),
            ["system: The following is x"]
        );
        for source in [
            r#""source":"SYSTEM_SDK","#,
            "",
            r#""source":7,"#,
            r#""source":"OTHER","#,
        ] {
            assert!(texts(&[&message(source)]).is_empty(), "{source}");
        }
    }

    #[test]
    fn thinking_token_counts_and_error_messages_render_nothing() {
        let found = read(CONVERSATION);
        for record in [2, 13, 17] {
            assert!(found.iter().all(|passage| passage.range.first != record));
        }
        assert!(texts(&[
            r#"{"type":"PLANNER_RESPONSE","step_index":0,"thinking":"hm","input_tokens":1,"cache_read_tokens":2,"output_tokens":3}"#
        ])
        .is_empty());
    }

    #[test]
    fn the_request_stands_between_its_first_opening_and_its_last_closing_tag() {
        let user = |content: &str| {
            let content = json::Value::Str(content.to_owned()).dumps();
            texts(&[&format!(
                r#"{{"type":"USER_INPUT","step_index":0,"content":{content}}}"#
            )])
        };
        assert_eq!(
            user(
                "<USER_REQUEST>\nfirst\n\nsecond\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nm\n</ADDITIONAL_METADATA>\n<USER_SETTINGS_CHANGE>\ns\n</USER_SETTINGS_CHANGE>"
            ),
            ["user: first\n\nsecond"]
        );
        assert_eq!(
            user("<USER_REQUEST>\nNow water it."),
            ["user: Now water it."]
        );
        assert_eq!(
            user("plain </USER_REQUEST> text"),
            ["user: plain </USER_REQUEST> text"]
        );
        assert_eq!(
            user("<USER_REQUEST>a </USER_REQUEST> b </USER_REQUEST>\nrest"),
            ["user: a </USER_REQUEST> b"]
        );
        assert_eq!(
            user("before <USER_REQUEST>inside</USER_REQUEST> after"),
            ["user: inside"]
        );
        assert!(user("<USER_REQUEST>  \n </USER_REQUEST>").is_empty());
        assert!(texts(&[r#"{"type":"USER_INPUT","step_index":0,"content":4}"#]).is_empty());
    }

    #[test]
    fn a_result_takes_the_name_of_the_call_at_its_place() {
        let calls = r#"{"type":"PLANNER_RESPONSE","step_index":0,"tool_calls":[{"name":"a"},{"name":"b","args":null}]}"#;
        let bare =
            |step: u32| format!(r#"{{"type":"GENERIC","step_index":{step},"content":"{STAMP}"}}"#);
        assert_eq!(
            texts(&[calls, &bare(1), &bare(2), &bare(3)]),
            [
                "tool_use a:\ntool_use b:",
                "tool_result a:",
                "tool_result b:",
                "tool_result unknown:"
            ]
        );
        assert_eq!(texts(&[&bare(0)]), ["tool_result unknown:"]);
        for between in [
            r#"{"type":"USER_INPUT","step_index":1,"content":"x"}"#,
            SYSTEM,
            r#"{"type":"CHECKPOINT","step_index":1,"content":"x"}"#,
            r#"{"type":"ERROR_MESSAGE","step_index":1}"#,
        ] {
            let found = texts(&[CALL, between, BARE]);
            assert_eq!(
                found.last().map(String::as_str),
                Some("tool_result unknown:"),
                "{between}"
            );
        }
        assert_eq!(
            texts(&[CALL, "not json", BARE]).last().map(String::as_str),
            Some("tool_result t:")
        );
        let nameless =
            r#"{"type":"PLANNER_RESPONSE","step_index":0,"tool_calls":[{"args":{}},{"name":"t"}]}"#;
        assert_eq!(
            texts(&[nameless, BARE, BARE]),
            ["tool_use t:", "tool_result unknown:", "tool_result t:"]
        );
    }

    #[test]
    fn a_response_replaces_the_calls_still_pending() {
        let second =
            r#"{"type":"PLANNER_RESPONSE","step_index":2,"tool_calls":[{"name":"b","args":{}}]}"#;
        assert_eq!(
            texts(&[CALL, second, BARE]),
            ["tool_use t:", "tool_use b:", "tool_result b:"]
        );
    }

    #[test]
    fn a_results_two_stamp_lines_are_left_out_and_nothing_else_is() {
        let body = |content: &str| {
            let content = json::Value::Str(content.to_owned()).dumps();
            texts(&[&format!(
                r#"{{"type":"GENERIC","step_index":0,"content":{content}}}"#
            )])
            .remove(0)
        };
        let created = "Created At: 2026-11-08T09:00:00+00:00";
        let completed = "Completed At: 2026-11-08T09:00:00+00:00";
        assert_eq!(
            body(&format!("{created}\n{completed}\n\nbody\nmore")),
            "tool_result unknown:\nbody\nmore"
        );
        assert_eq!(
            body(&format!("{created}\nbody")),
            "tool_result unknown:\nbody"
        );
        assert_eq!(
            body(&format!("{completed}\nbody")),
            format!("tool_result unknown:\n{completed}\nbody")
        );
        assert_eq!(
            body(&format!("{created}\nbody\n{completed}")),
            format!("tool_result unknown:\nbody\n{completed}")
        );
        assert_eq!(
            body(&format!("{created}\n{completed}\nout\n{created}\nlast")),
            format!("tool_result unknown:\nout\n{created}\nlast")
        );
        assert_eq!(body("plain\ntext"), "tool_result unknown:\nplain\ntext");
        assert_eq!(
            body(&format!("{created}\n{completed}")),
            "tool_result unknown:"
        );
        assert_eq!(body(created), "tool_result unknown:");
    }

    #[test]
    fn an_error_status_or_an_error_text_makes_a_tool_error() {
        let one = |extra: &str| {
            texts(&[&format!(
                r#"{{"type":"GENERIC","step_index":0,"content":"{STAMP}\nbody",{extra}}}"#
            )])
            .remove(0)
        };
        assert_eq!(one(r#""status":"ERROR""#), "tool_error unknown:\nbody");
        assert_eq!(one(r#""status":"INVALID""#), "tool_error unknown:\nbody");
        assert_eq!(
            one(r#""status":"DONE","error":"it broke""#),
            "tool_error unknown:\nbody\nit broke"
        );
        assert_eq!(
            one(r#""status":"DONE","error":"  ""#),
            "tool_result unknown:\nbody"
        );
        assert_eq!(one(r#""status":"RUNNING""#), "tool_result unknown:\nbody");
    }

    #[test]
    fn each_item_of_media_prints_one_placeholder() {
        let found = read(CONVERSATION);
        let sixth = found
            .iter()
            .find(|passage| passage.range.first == 6)
            .unwrap();
        assert!(sixth.text.ends_with("sown: carrots\n[media image/png]"));
        assert!(
            found
                .iter()
                .all(|passage| !passage.text.contains("file://"))
        );
        let media = |items: &str| {
            texts(&[&format!(
                r#"{{"type":"GENERIC","step_index":0,"content":"{STAMP}\nbody","error":"bad","media":{items}}}"#
            )])
            .remove(0)
        };
        assert_eq!(
            media(
                r#"[{"mime_type":"image/png","uri":"file:///x"},{"mime_type":"video/mp4"},{"mime_type":4},"text"]"#
            ),
            "tool_error unknown:\nbody\nbad\n[media image/png]\n[media video/mp4]\n[media]\n[media]"
        );
        assert_eq!(
            media(r#"[{"mime_type":""}]"#),
            "tool_error unknown:\nbody\nbad\n[media]"
        );
        assert_eq!(media(r#""image/png""#), "tool_error unknown:\nbody\nbad");
    }

    #[test]
    fn a_step_left_running_reads_as_a_result() {
        let found = read(CONVERSATION);
        let ninth = found
            .iter()
            .find(|passage| passage.range.first == 9)
            .unwrap();
        assert!(
            ninth
                .text
                .starts_with("tool_result run_command:\nThe command is running in the background.")
        );
        assert!(!ninth.text.contains("Created At"));
    }

    #[test]
    fn arguments_print_a_line_per_key_as_written() {
        let args = |args: &str| {
            texts(&[&format!(
                r#"{{"type":"PLANNER_RESPONSE","step_index":0,"tool_calls":[{{"name":"t"{args}}}]}}"#
            )])
            .remove(0)
        };
        assert_eq!(
            args(r#","args":{"s":"raw \"q\"","n":3,"b":true,"l":[1,"a"],"o":{"k":"v"}}"#),
            "tool_use t:\ns: raw \"q\"\nn: 3\nb: true\nl: [1, \"a\"]\no: {\"k\": \"v\"}"
        );
        for none in ["", r#","args":{}"#, r#","args":null"#] {
            assert_eq!(args(none), "tool_use t:", "{none}");
        }
        assert_eq!(args(r#","args":"text""#), "tool_use t:\n\"text\"");
        assert_eq!(
            args(r#","args":{"CommandLine":"ls"}"#),
            "tool_use t:\nCommandLine: ls"
        );
        assert_eq!(
            texts(&[r#"{"type":"PLANNER_RESPONSE","step_index":0,"content":"x"}"#]),
            ["assistant: x"]
        );
        assert_eq!(
            texts(&[
                r#"{"type":"PLANNER_RESPONSE","step_index":0,"tool_calls":[{"name":"run_command","args":{"CommandLine":"ls shed","WaitMsBeforeAsync":1000,"toolSummary":"List the shed"}}]}"#
            ]),
            [
                "tool_use run_command:\nCommandLine: ls shed\nWaitMsBeforeAsync: 1000\ntoolSummary: List the shed"
            ]
        );
    }

    #[test]
    fn each_record_of_an_odd_shape_gives_what_its_type_can_and_never_panics() {
        let nested = format!(
            r#"{{"type":"GENERIC","step_index":1,"x":{}{}}}"#,
            "[".repeat(200),
            "]".repeat(200)
        );
        for odd in [
            "not json",
            "[1,2]",
            r#"{"step_index":1}"#,
            r#"{"type":4,"step_index":1}"#,
            r#"{"type":"SOMETHING_NEW","step_index":1,"content":"x"}"#,
            nested.as_str(),
        ] {
            assert_eq!(
                texts(&[CALL, odd, BARE]),
                ["tool_use t:", "tool_result t:"],
                "{odd}"
            );
        }
        assert_eq!(
            texts(&[CALL, r#"{"type":"ERROR_MESSAGE","step_index":1}"#, BARE]),
            ["tool_use t:", "tool_result unknown:"]
        );
        for odd in [
            r#"{"type":"USER_INPUT","step_index":0,"content":5}"#,
            r#"{"type":"USER_INPUT","step_index":0}"#,
            r#"{"type":"USER_INPUT","step_index":0,"content":"<USER_REQUEST>\n \n</USER_REQUEST>"}"#,
        ] {
            let found = of(&[odd, SYSTEM]);
            assert_eq!(found.len(), 1, "{odd}");
            assert_eq!(listed(&found), [2], "{odd}");
        }
        let surrogate = r#"{"type":"USER_INPUT","step_index":0,"content":"<USER_REQUEST>\ud83d</USER_REQUEST>"}"#;
        let found = of(&[surrogate, SYSTEM]);
        assert_eq!(found[0].text, "user: \u{fffd}");
        assert_eq!(listed(&found), [1]);
        for odd in [
            r#"{"type":"GENERIC","step_index":0,"content":4}"#,
            r#"{"type":"GENERIC","step_index":0}"#,
        ] {
            assert_eq!(texts(&[odd]), ["tool_result unknown:"], "{odd}");
        }
        assert_eq!(
            texts(&[&format!(
                r#"{{"type":"GENERIC","step_index":0,"status":4,"error":[1],"content":"{STAMP}\nkept"}}"#
            )]),
            ["tool_result unknown:\nkept"]
        );
        assert_eq!(
            texts(&[
                r#"{"type":"PLANNER_RESPONSE","step_index":0,"content":"x","tool_calls":"t"}"#
            ]),
            ["assistant: x"]
        );
        let two =
            r#"{"type":"PLANNER_RESPONSE","step_index":0,"tool_calls":[7,{"name":"t","args":{}}]}"#;
        assert_eq!(
            texts(&[two, BARE, BARE]),
            ["tool_use t:", "tool_result unknown:", "tool_result t:"]
        );
        assert_eq!(
            texts(&[
                r#"{"type":"PLANNER_RESPONSE","step_index":0,"content":null,"tool_calls":[{"name":"t"}]}"#
            ]),
            ["tool_use t:"]
        );
        for none in [
            r#"{"type":"PLANNER_RESPONSE","step_index":0,"content":4}"#,
            r#"{"type":"SYSTEM_MESSAGE","step_index":0,"source":"SYSTEM","content":"  "}"#,
            r#"{"type":"CHECKPOINT","step_index":0,"content":null}"#,
        ] {
            assert!(texts(&[none]).is_empty(), "{none}");
        }
    }
}
