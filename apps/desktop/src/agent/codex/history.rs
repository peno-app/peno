//! Read Codex rollout files under `$CODEX_HOME/sessions/YYYY/MM/DD/`
//! (`~/.codex/sessions` by default) and fold them into provider-neutral
//! [`AgentEvent`]s.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::agent::events::{image_attachment, tool_image_from_data_uri, tool_image_of, AgentEvent};
use crate::agent::provider::{HistoryUsage, LoadedHistory};
use crate::agent::reducer::{self, Item, Reducer};
use crate::agent::timestamps;

/// Codex home: `$CODEX_HOME`, else `~/.codex`.
pub fn codex_home() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CODEX_HOME").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".codex"))
}

fn sessions_root() -> Option<PathBuf> {
    Some(codex_home()?.join("sessions"))
}

/// Every rollout `.jsonl` file under the sessions root, newest first.
fn rollout_files() -> Vec<(std::time::SystemTime, PathBuf)> {
    fn walk(dir: &Path, out: &mut Vec<(std::time::SystemTime, PathBuf)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.filter_map(|entry| entry.ok()) {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().and_then(|ext| ext.to_str()) == Some("jsonl") {
                let modified = entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .unwrap_or(std::time::UNIX_EPOCH);
                out.push((modified, path));
            }
        }
    }
    let Some(root) = sessions_root() else {
        return Vec::new();
    };
    let mut files = Vec::new();
    walk(&root, &mut files);
    files.sort_by_key(|file| std::cmp::Reverse(file.0));
    files
}

/// The first line of a rollout: its `session_meta` payload.
struct SessionMeta {
    id: String,
    cwd: String,
}

fn read_session_meta(path: &Path) -> Option<SessionMeta> {
    let file = std::fs::File::open(path).ok()?;
    let mut lines = BufReader::new(file).lines();
    let first = lines.next()?.ok()?;
    let value: Value = serde_json::from_str(&first).ok()?;
    if value.get("type").and_then(Value::as_str) != Some("session_meta") {
        return None;
    }
    let payload = value.get("payload")?;
    let id = payload
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| payload.get("session_id").and_then(Value::as_str))?
        .to_owned();
    let cwd = payload
        .get("cwd")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    Some(SessionMeta { id, cwd })
}

/// List thread ids that have saved rollouts for `cwd`, newest first.
pub fn list_sessions(cwd: &Path) -> Vec<String> {
    list_sessions_limited(cwd, usize::MAX)
}

/// Up to `limit` session ids for `cwd`, newest rollouts first; stops reading
/// headers as soon as enough matches are found.
pub fn list_sessions_limited(cwd: &Path, limit: usize) -> Vec<String> {
    if limit == 0 {
        return Vec::new();
    }
    let wanted = cwd.to_string_lossy();
    let mut ids = Vec::new();
    for (_, path) in rollout_files() {
        if ids.len() >= limit {
            break;
        }
        let Some(meta) = read_session_meta(&path) else {
            continue;
        };
        if meta.cwd == wanted {
            ids.push(meta.id);
        }
    }
    ids
}

/// Find the rollout file for a thread id (newest file whose header matches).
fn find_rollout(thread_id: &str) -> Option<PathBuf> {
    for (_, path) in rollout_files() {
        if let Some(meta) = read_session_meta(&path)
            && meta.id == thread_id {
                return Some(path);
            }
    }
    None
}

/// Map Codex's tool names to the names shown on tool cards.
fn tool_name(name: &str) -> String {
    match name {
        "exec_command" | "shell" | "shell_command" => "shell".to_owned(),
        "apply_patch" => "apply_patch".to_owned(),
        other => other.to_owned(),
    }
}

/// Decode a Codex rollout (JSONL) into provider-neutral events.
///
/// Uses the `response_item` records (messages, reasoning, function calls and
/// their outputs); `event_msg` records duplicate the same information and are
/// skipped.
pub fn transcript_events(text: &str) -> Vec<AgentEvent> {
    transcript_timed_events(text)
        .into_iter()
        .map(|(event, _)| event)
        .collect()
}

/// Decode a Codex rollout into events with their record timestamps.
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
        let at_ms = timestamps::record_timestamp_ms(&value);
        let mut record_events = Vec::new();
        match value.get("type").and_then(Value::as_str) {
            Some("session_meta") => {
                if let Some(payload) = value.get("payload") {
                    let session_id = payload
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let cwd = payload
                        .get("cwd")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    if session_id.is_some() || cwd.is_some() {
                        record_events.push(AgentEvent::SessionStarted {
                            session_id,
                            model: None,
                            cwd,
                        });
                    }
                }
            }
            Some("response_item") => {
                if let Some(payload) = value.get("payload") {
                    response_item_events(payload, &mut record_events);
                }
            }
            _ => {}
        }
        events.extend(record_events.into_iter().map(|event| (event, at_ms)));
    }
    events
}

fn response_item_events(payload: &Value, events: &mut Vec<AgentEvent>) {
    let Some(kind) = payload.get("type").and_then(Value::as_str) else {
        return;
    };
    match kind {
        "message" => {
            let role = payload.get("role").and_then(Value::as_str).unwrap_or("");
            let text = message_text(payload.get("content"));
            match role {
                "user" => {
                    let attachments: Vec<_> = content_images(payload.get("content"))
                        .into_iter()
                        .enumerate()
                        .map(|(index, image)| image_attachment(index, &image))
                        .collect();
                    if text.trim().is_empty() && attachments.is_empty() {
                        return;
                    }
                    // Skip Codex's injected context messages.
                    if text.starts_with("<environment_context>")
                        || text.starts_with("<user_instructions>")
                        || text.starts_with("<permissions")
                        || text.starts_with("<collaboration_mode>")
                    {
                        return;
                    }
                    events.push(AgentEvent::UserMessage { text, attachments });
                }
                "assistant" => {
                    if text.trim().is_empty() {
                        return;
                    }
                    events.push(AgentEvent::TextComplete {
                        key: None,
                        text,
                    });
                }
                _ => {}
            }
        }
        "reasoning" => {
            let text = reasoning_text(payload);
            if !text.trim().is_empty() {
                events.push(AgentEvent::ThinkingComplete {
                    key: None,
                    text,
                });
            }
        }
        "function_call" | "custom_tool_call" => {
            let Some(call_id) = payload.get("call_id").and_then(Value::as_str) else {
                return;
            };
            let name = tool_name(
                payload
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("tool"),
            );
            let input = payload
                .get("arguments")
                .or_else(|| payload.get("input"))
                .map(|value| match value {
                    Value::String(text) => {
                        serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.clone()))
                    }
                    other => other.clone(),
                })
                .unwrap_or_else(|| serde_json::json!({}));
            events.push(AgentEvent::ToolCall {
                tool_use_id: call_id.to_owned(),
                name,
                input,
            });
        }
        "function_call_output" | "custom_tool_call_output" => {
            let Some(call_id) = payload.get("call_id").and_then(Value::as_str) else {
                return;
            };
            let content = match payload.get("output") {
                Some(Value::String(text)) => text.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            let images = payload
                .get("output")
                .and_then(Value::as_array)
                .map(|blocks| blocks.iter().filter_map(block_image).collect())
                .unwrap_or_default();
            events.push(AgentEvent::ToolResult {
                tool_use_id: call_id.to_owned(),
                content,
                images,
                is_error: false,
            });
        }
        _ => {}
    }
}

/// An image block of a Codex rollout: an inline `image` block or an
/// `input_image` carrying a `data:image/...;base64,...` URL.
fn block_image(block: &Value) -> Option<crate::agent::events::ToolImage> {
    tool_image_of(block).or_else(|| {
        let kind = block.get("type").and_then(Value::as_str)?;
        if kind != "input_image" && kind != "image" {
            return None;
        }
        let url = block.get("image_url").and_then(Value::as_str)?;
        tool_image_from_data_uri(url)
    })
}

fn content_images(content: Option<&Value>) -> Vec<crate::agent::events::ToolImage> {
    content
        .and_then(Value::as_array)
        .map(|blocks| blocks.iter().filter_map(block_image).collect())
        .unwrap_or_default()
}

fn message_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn reasoning_text(item: &Value) -> String {
    for key in ["summary", "content"] {
        if let Some(entries) = item.get(key).and_then(Value::as_array) {
            let parts: Vec<&str> = entries
                .iter()
                .filter_map(|entry| entry.get("text").and_then(Value::as_str))
                .filter(|text| !text.is_empty())
                .collect();
            if !parts.is_empty() {
                return parts.join("\n\n");
            }
        }
    }
    String::new()
}

/// Fold a rollout into a timeline and keep the reducer state.
pub fn replay_transcript(text: &str) -> (Reducer, Vec<Item>) {
    reducer::replay_timed(transcript_timed_events(text))
}

/// Fold a rollout into a timeline.
pub fn parse_transcript(text: &str) -> Vec<Item> {
    replay_transcript(text).1
}

/// Context usage from the rollout's latest `token_count` event.
///
/// Codex's `input_tokens` already includes cached input, so the context size
/// is `total_tokens` (input + output); `model_context_window` is the window.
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
        if value.get("type").and_then(Value::as_str) != Some("event_msg") {
            if value.get("type").and_then(Value::as_str) == Some("turn_context")
                && let Some(window) = value
                    .get("payload")
                    .and_then(|payload| payload.get("model_context_window"))
                    .and_then(Value::as_u64)
                    .filter(|window| *window > 0)
                {
                    usage.context_window = Some(window);
                }
            continue;
        }
        let Some(payload) = value.get("payload") else {
            continue;
        };
        if payload.get("type").and_then(Value::as_str) != Some("token_count") {
            continue;
        }
        let Some(info) = payload.get("info") else {
            continue;
        };
        if let Some(window) = info
            .get("model_context_window")
            .and_then(Value::as_u64)
            .filter(|window| *window > 0)
        {
            usage.context_window = Some(window);
        }
        let Some(last) = info.get("last_token_usage") else {
            continue;
        };
        let n = |key: &str| last.get(key).and_then(Value::as_u64).unwrap_or(0);
        let total = n("total_tokens");
        let tokens = if total > 0 {
            total
        } else {
            let input = n("input_tokens");
            input.saturating_add(n("output_tokens"))
        };
        if tokens > 0 {
            usage.context_tokens = Some(tokens);
        }
    }
    usage
}

/// Context usage from a Codex rollout, without replaying it.
pub fn load_session_usage(cwd: &Path, session_id: &str) -> Option<HistoryUsage> {
    let _ = cwd;
    let path = find_rollout(session_id)?;
    let text = std::fs::read_to_string(path).ok()?;
    Some(transcript_usage(&text))
}

/// Load a thread's history; `None` when there is no rollout for it.
pub fn load_session_history(cwd: &Path, session_id: &str) -> Option<LoadedHistory> {
    let _ = cwd;
    let path = find_rollout(session_id)?;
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
    fn folds_codex_rollout_rows_into_the_timeline() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/codex-session.jsonl");
        let text = std::fs::read_to_string(path).expect("fixture");
        let items = parse_transcript(&text);
        assert_eq!(items.len(), 4, "{items:#?}");
        assert!(matches!(
            &items[0],
            Item::User {
                text,
                created_at_ms: Some(1797780047600),
                ..
            } if text == "run echo"
        ));
        assert!(
            matches!(&items[1], Item::Thinking { text, streaming: false, .. } if text == "thinking about it")
        );
        assert!(matches!(
            &items[2],
            Item::Tool { tool, .. }
                if tool.name == "shell"
                    && tool.status == ToolStatus::Done
                    && tool.result.as_deref() == Some("hi\n")
        ));
        assert!(matches!(
            &items[3],
            Item::Assistant {
                text,
                streaming: false,
                created_at_ms: Some(1797780048000),
                ..
            } if text == "Done."
        ));
    }

    #[test]
    fn transcript_usage_reads_token_count_without_double_counting_cache() {
        let text = [
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":12000,"cached_input_tokens":4096,"output_tokens":62,"total_tokens":12062},"model_context_window":200000}}}"#,
        ]
        .join("\n");
        assert_eq!(
            transcript_usage(&text),
            HistoryUsage {
                context_tokens: Some(12062),
                context_window: Some(200000),
                context_ratio: None,
            }
        );
    }
}
