//! Read Pi session history from
//! `~/.pi/agent/sessions/--<encoded cwd>--/<timestamp>_<session-id>.jsonl`
//! and decode it into provider-neutral [`AgentEvent`]s.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::agent::events::{AgentEvent, Usage, image_attachment, tool_image_of, tool_images_of};
use crate::agent::provider::{HistoryUsage, LoadedHistory};
use crate::agent::reducer::{self, Item, Reducer};
use crate::agent::timestamps;

/// Pi's session directory name for a workspace: leading separator removed,
/// `/`, `\` and `:` replaced with `-`, wrapped in `--`.
pub fn encode_session_dir(cwd: &Path) -> String {
    let text = cwd.to_string_lossy();
    let trimmed = text.trim_start_matches(['/', '\\']);
    let encoded: String = trimmed
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':') {
                '-'
            } else {
                c
            }
        })
        .collect();
    format!("--{encoded}--")
}

/// Pi's sessions root: `$PI_CODING_AGENT_SESSION_DIR`, else
/// `$PI_CODING_AGENT_DIR/sessions`, else `~/.pi/agent/sessions`.
pub fn sessions_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("PI_CODING_AGENT_SESSION_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    if let Some(dir) = std::env::var_os("PI_CODING_AGENT_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir).join("sessions"));
    }
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join(".pi")
            .join("agent")
            .join("sessions"),
    )
}

/// The sessions directory for one workspace.
pub fn workspace_dir(cwd: &Path) -> Option<PathBuf> {
    Some(sessions_root()?.join(encode_session_dir(cwd)))
}

/// Every session file for a workspace: `(mtime, session id, path)`, newest first.
fn session_files(cwd: &Path) -> Vec<(std::time::SystemTime, String, PathBuf)> {
    let Some(dir) = workspace_dir(cwd) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<(std::time::SystemTime, String, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                return None;
            }
            let modified = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(std::time::UNIX_EPOCH);
            let id = header_id(&path).or_else(|| id_from_filename(&path))?;
            Some((modified, id, path))
        })
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.0));
    files
}

/// Session id from the file's header line (`{"type":"session","id":...}`).
fn header_id(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let first = text.lines().find(|line| !line.trim().is_empty())?;
    let value: Value = serde_json::from_str(first).ok()?;
    if value.get("type").and_then(Value::as_str) != Some("session") {
        return None;
    }
    value
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

/// Session id from `<timestamp>_<session-id>.jsonl`.
fn id_from_filename(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let id = stem.rsplit_once('_').map(|(_, id)| id).unwrap_or(stem);
    (!id.is_empty()).then(|| id.to_owned())
}

/// List session ids that have a saved transcript for this workspace
/// (newest first, by file mtime).
pub fn list_sessions(cwd: &Path) -> Vec<String> {
    session_files(cwd)
        .into_iter()
        .map(|(_, id, _)| id)
        .collect()
}

/// Decode a Pi session transcript (JSONL) into provider-neutral events.
pub fn transcript_events(text: &str) -> Vec<AgentEvent> {
    transcript_timed_events(text)
        .into_iter()
        .map(|(event, _)| event)
        .collect()
}

/// Decode a Pi transcript into events with their message timestamps.
pub fn transcript_timed_events(text: &str) -> Vec<(AgentEvent, Option<u64>)> {
    let mut events = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let at_ms = value
            .get("message")
            .and_then(|message| message.get("timestamp"))
            .and_then(timestamps::parse_timestamp_ms)
            .or_else(|| timestamps::record_timestamp_ms(&value));
        let mut record_events = Vec::new();
        match value.get("type").and_then(Value::as_str) {
            Some("session") => {
                if let Some(cwd) = value.get("cwd").and_then(Value::as_str) {
                    record_events.push(AgentEvent::SessionStarted {
                        session_id: value.get("id").and_then(Value::as_str).map(str::to_owned),
                        model: None,
                        cwd: Some(cwd.to_owned()),
                    });
                }
            }
            Some("message") => {
                if let Some(message) = value.get("message") {
                    message_events(message, &mut record_events);
                }
            }
            _ => {}
        }
        events.extend(record_events.into_iter().map(|event| (event, at_ms)));
    }
    events
}

fn message_events(message: &Value, events: &mut Vec<AgentEvent>) {
    let role = message.get("role").and_then(Value::as_str).unwrap_or("");
    match role {
        "user" => {
            let text = match message.get("content") {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Array(blocks)) => blocks
                    .iter()
                    .filter_map(|block| match block {
                        Value::Object(_)
                            if block.get("type").and_then(Value::as_str) == Some("text") =>
                        {
                            block.get("text").and_then(Value::as_str)
                        }
                        Value::String(text) => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            let attachments = message
                .get("content")
                .and_then(Value::as_array)
                .map(|blocks| {
                    blocks
                        .iter()
                        .filter_map(tool_image_of)
                        .enumerate()
                        .map(|(index, image)| image_attachment(index, &image))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if !text.trim().is_empty() || !attachments.is_empty() {
                events.push(AgentEvent::UserMessage { text, attachments });
            }
        }
        "assistant" => {
            if let Some(model) = message
                .get("model")
                .and_then(Value::as_str)
                .filter(|model| !model.is_empty())
            {
                events.push(AgentEvent::SessionStarted {
                    session_id: None,
                    model: Some(model.to_owned()),
                    cwd: None,
                });
            }
            let Some(content) = message.get("content").and_then(Value::as_array) else {
                return;
            };
            for block in content {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(text) = block.get("text").and_then(Value::as_str) {
                            events.push(AgentEvent::TextComplete {
                                key: None,
                                text: text.to_owned(),
                            });
                        }
                    }
                    Some("thinking") => {
                        if let Some(text) = block.get("thinking").and_then(Value::as_str) {
                            events.push(AgentEvent::ThinkingComplete {
                                key: None,
                                text: text.to_owned(),
                            });
                        }
                    }
                    Some("toolCall") => {
                        let Some(id) = block.get("id").and_then(Value::as_str) else {
                            continue;
                        };
                        let name = block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("tool")
                            .to_owned();
                        let input = block
                            .get("arguments")
                            .cloned()
                            .unwrap_or_else(|| serde_json::json!({}));
                        events.push(AgentEvent::ToolCall {
                            tool_use_id: id.to_owned(),
                            name,
                            input,
                        });
                    }
                    _ => {}
                }
            }
        }
        "toolResult" => {
            let Some(tool_call_id) = message.get("toolCallId").and_then(Value::as_str) else {
                return;
            };
            let content = match message.get("content") {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Array(blocks)) => blocks
                    .iter()
                    .filter_map(|block| block.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            let images = match message.get("content") {
                Some(Value::Array(blocks)) => tool_images_of(blocks),
                Some(block @ Value::Object(_)) => tool_image_of(block).into_iter().collect(),
                _ => Vec::new(),
            };
            let is_error = message
                .get("isError")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            events.push(AgentEvent::ToolResult {
                tool_use_id: tool_call_id.to_owned(),
                content,
                images,
                is_error,
            });
        }
        _ => {}
    }
}

/// Fold a transcript into a timeline and keep the reducer state.
pub fn replay_transcript(text: &str) -> (Reducer, Vec<Item>) {
    reducer::replay_timed(transcript_timed_events(text))
}

/// Fold a transcript into a timeline.
pub fn parse_transcript(text: &str) -> Vec<Item> {
    replay_transcript(text).1
}

/// Context usage from the latest assistant message that reported usage.
pub fn transcript_usage(text: &str) -> HistoryUsage {
    let mut usage = HistoryUsage::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value.get("type").and_then(Value::as_str) != Some("message") {
            continue;
        }
        let Some(message) = value.get("message") else {
            continue;
        };
        if message.get("role").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        if let Some(raw) = message.get("usage") {
            let n = |key: &str| raw.get(key).and_then(Value::as_u64).unwrap_or(0);
            let parsed = Usage {
                input_tokens: n("input"),
                output_tokens: n("output"),
                cache_read_input_tokens: n("cacheRead"),
                cache_creation_input_tokens: n("cacheWrite"),
            };
            if let Some(tokens) = parsed.context_tokens() {
                usage.context_tokens = Some(tokens);
            }
        }
        if let Some(window) = message
            .get("contextWindow")
            .or_else(|| message.get("context_window"))
            .and_then(Value::as_u64)
            .filter(|window| *window > 0)
        {
            usage.context_window = Some(window);
        }
    }
    usage
}

/// Context usage from a Pi session transcript, without replaying it.
pub fn load_session_usage(cwd: &Path, session_id: &str) -> Option<HistoryUsage> {
    let (_, _, path) = session_files(cwd)
        .into_iter()
        .find(|(_, id, _)| id == session_id)?;
    let text = std::fs::read_to_string(path).ok()?;
    Some(transcript_usage(&text))
}

/// Load a session's history; `None` when there is no transcript for it.
pub fn load_session_history(cwd: &Path, session_id: &str) -> Option<LoadedHistory> {
    let (_, _, path) = session_files(cwd)
        .into_iter()
        .find(|(_, id, _)| id == session_id)?;
    let text = std::fs::read_to_string(path).ok()?;
    let (reducer, items) = replay_transcript(&text);
    Some(LoadedHistory {
        reducer,
        items,
        usage: transcript_usage(&text),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::reducer::{Item, ToolStatus};
    use std::path::PathBuf;

    #[test]
    fn encodes_workspace_directory_like_pi() {
        assert_eq!(
            encode_session_dir(Path::new("/Users/foo/project")),
            "--Users-foo-project--"
        );
        assert_eq!(encode_session_dir(Path::new("/a/b")), "--a-b--");
    }

    #[test]
    fn folds_pi_session_rows_into_the_timeline() {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/pi-session.jsonl");
        let text = std::fs::read_to_string(path).expect("fixture");
        let items = parse_transcript(&text);
        assert_eq!(items.len(), 5, "{items:#?}");
        assert!(matches!(
            &items[0],
            Item::User {
                text,
                created_at_ms: Some(1733234401000),
                ..
            } if text == "hello pi"
        ));
        assert!(
            matches!(&items[1], Item::Thinking { text, streaming: false, .. } if text == "let me think")
        );
        assert!(matches!(
            &items[2],
            Item::Assistant {
                text,
                streaming: false,
                created_at_ms: Some(1733234402000),
                ..
            } if text == "hi"
        ));
        assert!(matches!(
            &items[3],
            Item::Tool { tool, .. }
                if tool.name == "write"
                    && tool.status == ToolStatus::Done
                    && tool.result.as_deref() == Some("File created: note.txt")
        ));
        assert!(matches!(
            &items[4],
            Item::Assistant {
                text,
                streaming: false,
                created_at_ms: Some(1733234405000),
                ..
            } if text == "Done."
        ));
    }

    #[test]
    fn transcript_usage_reads_assistant_usage() {
        let text = [
            r#"{"type":"message","message":{"role":"user","content":"hi"}}"#,
            r#"{"type":"message","message":{"role":"assistant","content":[],"usage":{"input":43,"output":4,"cacheRead":7616,"cacheWrite":0}}}"#,
            r#"{"type":"message","message":{"role":"assistant","content":[],"usage":{}}}"#,
        ]
        .join("\n");
        assert_eq!(
            transcript_usage(&text),
            HistoryUsage {
                context_tokens: Some(7663),
                context_window: None,
                context_ratio: None,
            }
        );
    }
}
