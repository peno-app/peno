//! Read fx session history through its documented CLI JSON:
//! `fx sessions --json` for ids and `fx session <id> --json` for turns.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use super::tools;
use crate::agent::events::AgentEvent;
use crate::agent::provider::{HistoryUsage, LoadedHistory};
use crate::agent::reducer;

const LIST_TIMEOUT: Duration = Duration::from_secs(3);
const DETAIL_TIMEOUT: Duration = Duration::from_secs(8);

fn run_json(program: &str, args: &[&str], cwd: &Path, timeout: Duration) -> Option<Value> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;

    let mut child = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        let _ = tx.send(bytes);
    });
    let bytes = match rx.recv_timeout(timeout) {
        Ok(bytes) => bytes,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    };
    let status = child.wait().ok()?;
    if !status.success() {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn valid_session_id(session_id: &str) -> bool {
    !session_id.is_empty()
        && session_id.len() <= 256
        && !session_id.starts_with('-')
        && !session_id.chars().any(char::is_whitespace)
}

/// Parse `fx sessions --json` into session ids in reported order.
pub fn parse_session_list(value: &Value) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    value
        .get("sessions")
        .and_then(Value::as_array)
        .map(|sessions| {
            sessions
                .iter()
                .filter_map(|session| session.get("id").and_then(Value::as_str))
                .map(str::trim)
                .filter(|id| valid_session_id(id))
                .filter(|id| seen.insert((*id).to_owned()))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub fn list_sessions(cwd: &Path) -> Vec<String> {
    let Some(value) = run_json(
        &super::program(),
        &["sessions", "--json"],
        cwd,
        LIST_TIMEOUT,
    ) else {
        return Vec::new();
    };
    parse_session_list(&value)
}

fn non_empty_text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn tool_result_text(result: &Value) -> String {
    if let Some(output) = result.get("output").and_then(Value::as_str)
        && !output.trim().is_empty()
    {
        return output.to_owned();
    }
    result
        .get("preview")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn push_tool_call(
    events: &mut Vec<AgentEvent>,
    seen_tool_ids: &mut std::collections::HashSet<String>,
    call: &Value,
) {
    let Some(id) = call
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    else {
        return;
    };
    let Some(raw_name) = call.get("name").and_then(Value::as_str) else {
        return;
    };
    let (name, input) = tools::normalize_tool_fields(
        raw_name,
        tools::parse_tool_arguments(call.get("arguments_json")),
    );
    if !seen_tool_ids.insert(id.to_owned()) {
        return;
    }
    events.push(AgentEvent::ToolCall {
        tool_use_id: id.to_owned(),
        name,
        input,
    });
}

fn push_execution(
    events: &mut Vec<AgentEvent>,
    seen_tool_ids: &mut std::collections::HashSet<String>,
    execution: Option<&Value>,
) {
    let Some(steps) = execution
        .filter(|value| value.is_object())
        .and_then(|value| value.get("tool_steps"))
        .and_then(Value::as_array)
    else {
        return;
    };
    for step in steps {
        if let Some(text) = non_empty_text(step.get("assistant")) {
            events.push(AgentEvent::TextComplete { key: None, text });
        }
        if let Some(calls) = step.get("tool_calls").and_then(Value::as_array) {
            for call in calls {
                push_tool_call(events, seen_tool_ids, call);
            }
        }
        if let Some(results) = step.get("tool_results").and_then(Value::as_array) {
            for result in results {
                let Some(id) = result
                    .get("tool_call_id")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                else {
                    continue;
                };
                let is_error = result
                    .get("status")
                    .and_then(Value::as_str)
                    .is_some_and(|status| status != "success");
                events.push(AgentEvent::ToolResult {
                    tool_use_id: id.to_owned(),
                    content: tool_result_text(result),
                    images: Vec::new(),
                    is_error,
                });
            }
        }
    }
}

fn push_user_turn(events: &mut Vec<AgentEvent>, turn: &Value) {
    if let Some(text) = non_empty_text(turn.pointer("/user/text")) {
        events.push(AgentEvent::UserMessage {
            text,
            attachments: Vec::new(),
        });
    }
}

/// Convert `fx session <id> --json` history turns into provider-neutral events.
pub fn history_events(value: &Value) -> Vec<AgentEvent> {
    let mut events = Vec::new();
    let mut seen_tool_ids = std::collections::HashSet::new();
    let Some(turns) = value.get("history").and_then(Value::as_array) else {
        return events;
    };
    for turn in turns {
        match turn.get("kind").and_then(Value::as_str).unwrap_or("") {
            "assistant" => {
                push_user_turn(&mut events, turn);
                push_execution(&mut events, &mut seen_tool_ids, turn.get("execution"));
                if let Some(text) = non_empty_text(turn.get("assistant")) {
                    events.push(AgentEvent::TextComplete { key: None, text });
                }
            }
            "interrupted" => {
                push_user_turn(&mut events, turn);
                push_execution(&mut events, &mut seen_tool_ids, turn.get("execution"));
                if let Some(text) = non_empty_text(turn.get("assistant")) {
                    events.push(AgentEvent::TextComplete { key: None, text });
                }
                if let Some(call) = turn.get("tool_call").filter(|value| value.is_object()) {
                    push_tool_call(&mut events, &mut seen_tool_ids, call);
                }
            }
            _ => {}
        }
    }
    events
}

/// Parse `fx session <id> --json` into replayed history.
pub fn parse_session_detail(value: &Value) -> Option<LoadedHistory> {
    if let Some(kind) = value.get("kind").and_then(Value::as_str)
        && kind != "session_detail"
    {
        return None;
    }
    value.get("history")?.as_array()?;
    let events = history_events(value);
    if events.is_empty() {
        return None;
    }
    let (reducer, items) = reducer::replay(events);
    Some(LoadedHistory {
        reducer,
        items,
        usage: HistoryUsage::default(),
    })
}

pub fn load_session_history(cwd: &Path, session_id: &str) -> Option<LoadedHistory> {
    if !valid_session_id(session_id) {
        return None;
    }
    let value = run_json(
        &super::program(),
        &["session", session_id, "--json"],
        cwd,
        DETAIL_TIMEOUT,
    )?;
    parse_session_detail(&value)
}

/// `fx session <id> --json` carries no context usage snapshot; live
/// `usage_update` frames cover the current session.
pub fn load_session_usage(_cwd: &Path, _session_id: &str) -> Option<HistoryUsage> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::reducer::{Item, ToolStatus};
    use serde_json::json;

    #[test]
    fn parses_session_list_in_order() {
        let value = json!({
            "kind": "sessions",
            "count": 3,
            "sessions": [
                {"id": "s-new"},
                {"id": ""},
                {"id": "-bad"},
                {"id": "s-new"},
                {"id": "s-old"}
            ]
        });
        assert_eq!(parse_session_list(&value), vec!["s-new", "s-old"]);
        assert!(parse_session_list(&json!({"kind": "error"})).is_empty());
    }

    #[test]
    fn parses_assistant_tool_turns() {
        let detail = json!({
            "kind": "session_detail",
            "id": "s1",
            "history": [
                {
                    "kind": "assistant",
                    "user": {"text": "Write note.txt", "images": []},
                    "assistant": "Done.",
                    "execution": {
                        "schema_version": 3,
                        "tool_steps": [
                            {
                                "assistant": "Checking the directory",
                                "tool_calls": [
                                    {
                                        "id": "call_1",
                                        "name": "write_file",
                                        "arguments_json": "{\"path\":\"/tmp/work/note.txt\",\"content\":\"hi\"}",
                                        "provider_result": null
                                    }
                                ],
                                "tool_results": [
                                    {
                                        "tool_call_id": "call_1",
                                        "tool_name": "write_file",
                                        "status": "success",
                                        "output": "",
                                        "preview": "Wrote /tmp/work/note.txt",
                                        "created_at_ms": 10
                                    }
                                ]
                            }
                        ],
                        "files": [],
                        "steering": []
                    }
                }
            ]
        });
        let history = parse_session_detail(&detail).unwrap();
        assert_eq!(history.items.len(), 4, "{:#?}", history.items);
        assert!(matches!(&history.items[0], Item::User { text, .. } if text == "Write note.txt"));
        assert!(
            matches!(&history.items[1], Item::Assistant { text, .. } if text == "Checking the directory")
        );
        if let Item::Tool { tool, .. } = &history.items[2] {
            assert_eq!(tool.tool_use_id, "call_1");
            assert_eq!(tool.name, "Write");
            assert_eq!(tool.status, ToolStatus::Done);
            assert_eq!(tool.input["file_path"], "/tmp/work/note.txt");
            assert_eq!(tool.result.as_deref(), Some("Wrote /tmp/work/note.txt"));
        } else {
            panic!("expected tool item, got {:#?}", history.items[2]);
        }
        assert!(matches!(&history.items[3], Item::Assistant { text, .. } if text == "Done."));
    }

    #[test]
    fn interrupted_turn_marks_unfinished_tool() {
        let detail = json!({
            "kind": "session_detail",
            "id": "s2",
            "history": [
                {
                    "kind": "interrupted",
                    "user": {"text": "Run tests", "images": []},
                    "assistant": null,
                    "tool_call": {
                        "id": "call_pending",
                        "name": "shell",
                        "arguments_json": "{\"command\":\"make test\"}"
                    },
                    "completed_tool_names": []
                }
            ]
        });
        let history = parse_session_detail(&detail).unwrap();
        assert_eq!(history.items.len(), 2, "{:#?}", history.items);
        if let Item::Tool { tool, .. } = &history.items[1] {
            assert_eq!(tool.name, "Bash");
            assert_eq!(tool.status, ToolStatus::Interrupted);
            assert_eq!(tool.input["command"], "make test");
        } else {
            panic!("expected tool item, got {:#?}", history.items[1]);
        }
    }

    #[test]
    fn skips_compacted_summaries_and_errors() {
        let detail = json!({
            "kind": "session_detail",
            "id": "s3",
            "history": [
                {"kind": "compacted_summary", "summary": "earlier", "removed_turn_count": 1, "compaction_count": 1}
            ]
        });
        assert!(parse_session_detail(&detail).is_none());
        assert!(parse_session_detail(&json!({"kind": "error", "message": "no"})).is_none());
        assert!(parse_session_detail(&json!({"kind": "session_detail"})).is_none());
    }

    #[test]
    fn rejects_option_like_session_ids() {
        assert!(!valid_session_id("-x"));
        assert!(!valid_session_id("a b"));
        assert!(!valid_session_id(""));
        assert!(valid_session_id("1787160004396-abc"));
    }
}
