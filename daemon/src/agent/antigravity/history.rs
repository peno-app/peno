//! Read Antigravity session history from
//! `~/.gemini/antigravity-cli/brain/<session>/.system_generated/logs/transcript*.jsonl`.
//!
//! The CLI indexes conversations by workspace in
//! `cache/conversation_metadata.json`; no SQLite reader is needed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::agent::events::AgentEvent;
use crate::agent::provider::{HistoryUsage, LoadedHistory};
use crate::agent::reducer::{self, Reducer};
use crate::agent::timestamps;

const LEGACY_ROOTS: &[&str] = &["antigravity-cli", "antigravity", "antigravity-ide"];
const TRANSCRIPT_NAMES: &[&str] = &["transcript_full.jsonl", "transcript.jsonl"];
const CHUNK_DIRS: &[&str] = &["transcript_full", "transcript"];
const META_BLOCKS: &[&str] = &[
    "ADDITIONAL_METADATA",
    "USER_SETTINGS_CHANGE",
    "CONTEXT_SUMMARY",
];

fn push_unique(roots: &mut Vec<PathBuf>, path: PathBuf) {
    if !path.as_os_str().is_empty() && !roots.contains(&path) {
        roots.push(path);
    }
}

/// Antigravity data roots, newest CLI layout first.
pub fn roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(value) = std::env::var_os("ANTIGRAVITY_HOME") {
        push_unique(&mut roots, PathBuf::from(value));
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        for name in LEGACY_ROOTS {
            push_unique(&mut roots, home.join(".gemini").join(name));
        }
    }
    roots
}

fn is_safe_session_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

fn file_has_content(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

fn transcript_files(root: &Path, session_id: &str) -> Vec<PathBuf> {
    if !is_safe_session_id(session_id) {
        return Vec::new();
    }
    let logs = root
        .join("brain")
        .join(session_id)
        .join(".system_generated")
        .join("logs");
    for name in TRANSCRIPT_NAMES {
        let path = logs.join(name);
        if file_has_content(&path) {
            return vec![path];
        }
    }
    for folder in CHUNK_DIRS {
        let dir = logs.join("chunks").join(folder);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension().and_then(|ext| ext.to_str()) == Some("jsonl")
                    && file_has_content(path)
            })
            .collect();
        if !paths.is_empty() {
            paths.sort();
            return paths;
        }
    }
    Vec::new()
}

fn session_modified(root: &Path, session_id: &str) -> Option<SystemTime> {
    transcript_files(root, session_id)
        .into_iter()
        .filter_map(|path| std::fs::metadata(path).ok()?.modified().ok())
        .max()
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            if let Some(value) = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn file_uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    if !rest.starts_with('/') {
        return None;
    }
    let decoded = percent_decode(rest);
    let path = if cfg!(windows) {
        let trimmed = decoded.strip_prefix('/').unwrap_or(&decoded);
        let bytes = trimmed.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            trimmed.to_owned()
        } else {
            decoded
        }
    } else {
        decoded
    };
    Some(PathBuf::from(path))
}

fn workspace_key(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn metadata_workspaces(root: &Path) -> Vec<(String, Vec<PathBuf>)> {
    let path = root.join("cache").join("conversation_metadata.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let Some(conversations) = value.get("conversations").and_then(Value::as_object) else {
        return Vec::new();
    };
    conversations
        .iter()
        .filter_map(|(id, entry)| {
            let summary = entry.get("summary");
            let internal = entry
                .get("is_internal")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || summary
                    .and_then(|summary| summary.get("Internal"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            if internal {
                return None;
            }
            let uris = summary?.get("WorkspaceURIs")?.as_array()?;
            let paths: Vec<PathBuf> = uris
                .iter()
                .filter_map(Value::as_str)
                .filter_map(file_uri_path)
                .collect();
            (!paths.is_empty()).then(|| (id.clone(), paths))
        })
        .collect()
}

fn list_sessions_in(cwd: &Path, roots: &[PathBuf]) -> Vec<String> {
    let target = workspace_key(cwd);
    let mut best: HashMap<String, SystemTime> = HashMap::new();
    for root in roots {
        for (id, workspaces) in metadata_workspaces(root) {
            if !workspaces.iter().any(|path| workspace_key(path) == target) {
                continue;
            }
            let Some(modified) = session_modified(root, &id) else {
                continue;
            };
            let entry = best.entry(id).or_insert(modified);
            if modified > *entry {
                *entry = modified;
            }
        }
    }
    let mut entries: Vec<(SystemTime, String)> = best
        .into_iter()
        .map(|(id, modified)| (modified, id))
        .collect();
    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    entries.into_iter().map(|(_, id)| id).collect()
}

/// Session ids with saved transcripts for `cwd`, newest first.
pub fn list_sessions(cwd: &Path) -> Vec<String> {
    list_sessions_in(cwd, &roots())
}

fn read_transcript(session_id: &str) -> Option<String> {
    for root in roots() {
        let files = transcript_files(&root, session_id);
        if files.is_empty() {
            continue;
        }
        let mut text = String::new();
        for file in files {
            if let Ok(part) = std::fs::read_to_string(file)
                && !part.is_empty()
            {
                text.push_str(&part);
                if !text.ends_with('\n') {
                    text.push('\n');
                }
            }
        }
        if !text.is_empty() {
            return Some(text);
        }
    }
    None
}

fn first_text<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .filter(|text| !text.trim().is_empty())
}

fn extract_tag(text: &str, open: &str, close: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let start = lower.find(open)? + open.len();
    let end = lower[start..].find(close)? + start;
    Some(text[start..end].to_owned())
}

fn strip_tag_block(text: &str, tag: &str) -> String {
    let open = format!("<{}>", tag.to_ascii_lowercase());
    let close = format!("</{}>", tag.to_ascii_lowercase());
    let mut out = String::new();
    let mut rest = text;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(start) = lower.find(&open) else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..start]);
        let after = &rest[start + open.len()..];
        let after_lower = after.to_ascii_lowercase();
        match after_lower.find(&close) {
            Some(end) => rest = &after[end + close.len()..],
            None => break,
        }
    }
    out
}

/// Extract the user's text from an agy input record, dropping injected metadata.
pub fn clean_user_text(raw: &str) -> String {
    let inner = match extract_tag(raw, "<user_request>", "</user_request>") {
        Some(inner) => inner.to_owned(),
        None => META_BLOCKS
            .iter()
            .fold(raw.to_owned(), |text, tag| strip_tag_block(&text, tag)),
    };
    inner.trim().to_owned()
}

fn user_input_text(value: &Value) -> String {
    if let Some(text) = value.get("content").and_then(Value::as_str) {
        return text.to_owned();
    }
    if let Some(text) = value.get("text").and_then(Value::as_str) {
        return text.to_owned();
    }
    if let Some(input) = value.get("user_input")
        && let Some(text) = first_text(input, &["text", "content"])
    {
        return text.to_owned();
    }
    value
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

fn output_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn record_type(value: &Value) -> String {
    value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_uppercase()
}

/// Decode an Antigravity transcript JSONL into provider-neutral events.
pub fn transcript_events(text: &str) -> Vec<AgentEvent> {
    transcript_timed_events(text)
        .into_iter()
        .map(|(event, _)| event)
        .collect()
}

/// Decode an Antigravity transcript into events with their record timestamps.
pub fn transcript_timed_events(text: &str) -> Vec<(AgentEvent, Option<u64>)> {
    let mut events = Vec::new();
    let mut pending_tools: Vec<String> = Vec::new();
    let mut tool_seq = 0usize;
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
        match record_type(&value).as_str() {
            "USER_INPUT" | "USER" => {
                let cleaned = clean_user_text(&user_input_text(&value));
                if !cleaned.is_empty() {
                    record_events.push(AgentEvent::UserMessage {
                        text: cleaned,
                        attachments: Vec::new(),
                    });
                }
            }
            "PLANNER_RESPONSE" | "ASSISTANT" => {
                if let Some(thinking) = first_text(&value, &["thinking", "thought"]) {
                    record_events.push(AgentEvent::ThinkingComplete {
                        key: None,
                        text: thinking.to_owned(),
                    });
                }
                if let Some(reply) = first_text(&value, &["content", "response"]) {
                    record_events.push(AgentEvent::TextComplete {
                        key: None,
                        text: reply.to_owned(),
                    });
                }
                if let Some(calls) = value.get("tool_calls").and_then(Value::as_array) {
                    for call in calls {
                        let tool_use_id = first_text(call, &["id", "tool_call_id"])
                            .map(str::to_owned)
                            .unwrap_or_else(|| {
                                tool_seq += 1;
                                format!("agy-tool-{tool_seq}")
                            });
                        let name = first_text(call, &["name", "tool_name"])
                            .unwrap_or("tool")
                            .to_owned();
                        let input = call
                            .get("args")
                            .or_else(|| call.get("arguments"))
                            .or_else(|| call.get("input"))
                            .cloned()
                            .unwrap_or_else(|| serde_json::json!({}));
                        pending_tools.push(tool_use_id.clone());
                        record_events.push(AgentEvent::ToolCall {
                            tool_use_id,
                            name,
                            input,
                        });
                    }
                }
            }
            "GENERIC" | "TOOL_RESULT" | "TOOL_OUTPUT" => {
                let explicit = first_text(&value, &["tool_call_id", "tool_use_id", "call_id"])
                    .map(str::to_owned);
                let tool_use_id = match explicit {
                    Some(id) => {
                        if let Some(index) = pending_tools.iter().position(|pending| *pending == id)
                        {
                            pending_tools.remove(index);
                        }
                        Some(id)
                    }
                    None if !pending_tools.is_empty() => Some(pending_tools.remove(0)),
                    None => None,
                };
                if let Some(tool_use_id) = tool_use_id {
                    let output = output_text(
                        value
                            .get("content")
                            .or_else(|| value.get("output"))
                            .or_else(|| value.get("result"))
                            .or_else(|| value.get("text")),
                    );
                    if !output.trim().is_empty() {
                        record_events.push(AgentEvent::ToolResult {
                            tool_use_id,
                            content: output,
                            images: Vec::new(),
                            is_error: false,
                        });
                    }
                }
            }
            _ => {}
        }
        events.extend(record_events.into_iter().map(|event| (event, at_ms)));
    }
    events
}

pub fn replay_transcript(text: &str) -> (Reducer, Vec<reducer::Item>) {
    reducer::replay_timed(transcript_timed_events(text))
}

/// Context usage from the latest model response: agy's `input_tokens`
/// excludes cached reads, so the total adds both plus the reply tokens.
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
        if let Some(window) = value
            .get("contextWindow")
            .or_else(|| value.get("context_window"))
            .and_then(Value::as_u64)
            .filter(|window| *window > 0)
        {
            usage.context_window = Some(window);
        }
        if !matches!(
            record_type(&value).as_str(),
            "PLANNER_RESPONSE" | "ASSISTANT"
        ) {
            continue;
        }
        let num = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
        let total = num("input_tokens")
            .saturating_add(num("cache_read_tokens"))
            .saturating_add(num("output_tokens"));
        if total > 0 {
            usage.context_tokens = Some(total);
        }
    }
    usage
}

pub fn load_session_usage(_cwd: &Path, session_id: &str) -> Option<HistoryUsage> {
    let text = read_transcript(session_id)?;
    Some(transcript_usage(&text))
}

pub fn load_session_history(_cwd: &Path, session_id: &str) -> Option<LoadedHistory> {
    let text = read_transcript(session_id)?;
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

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nsh-antigravity-history-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn strips_user_request_wrapper_and_meta_blocks() {
        let wrapped = "<USER_REQUEST>\nhi\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nThe current local time is: 2026-11-23T10:22:10+08:00.\n</ADDITIONAL_METADATA>\n<USER_SETTINGS_CHANGE>\nchanged\n</USER_SETTINGS_CHANGE>";
        assert_eq!(clean_user_text(wrapped), "hi");
        let bare = "fix the bug\n<CONTEXT_SUMMARY>old summary</CONTEXT_SUMMARY>\n<ADDITIONAL_METADATA>x</ADDITIONAL_METADATA>";
        assert_eq!(clean_user_text(bare), "fix the bug");
    }

    #[test]
    fn folds_records_and_tool_results() {
        let lines = [
            r#"{"type":"USER_INPUT","content":"<USER_REQUEST>\nMake note.txt\n</USER_REQUEST>\n<ADDITIONAL_METADATA>now</ADDITIONAL_METADATA>"}"#,
            r#"{"type":"PLANNER_RESPONSE","thinking":"need a write","content":"Writing it now.","tool_calls":[{"id":"call-1","name":"Write","args":{"file_path":"/tmp/note.txt"}}]}"#,
            r#"{"type":"GENERIC","content":"File created successfully at: /tmp/note.txt"}"#,
            r#"{"type":"PLANNER_RESPONSE","content":"Done."}"#,
        ]
        .join("\n");
        let (_, items) = replay_transcript(&lines);
        assert_eq!(items.len(), 5, "{items:#?}");
        assert!(
            matches!(&items[0], Item::User { text, .. } if text == "Make note.txt"),
            "{items:#?}"
        );
        assert!(
            matches!(&items[1], Item::Thinking { text, .. } if text == "need a write"),
            "{items:#?}"
        );
        assert!(
            matches!(&items[2], Item::Assistant { text, .. } if text == "Writing it now."),
            "{items:#?}"
        );
        assert!(
            matches!(&items[3], Item::Tool { tool, .. } if tool.name == "Write" && tool.status == ToolStatus::Done && tool.result.as_deref() == Some("File created successfully at: /tmp/note.txt")),
            "{items:#?}"
        );
        assert!(
            matches!(&items[4], Item::Assistant { text, .. } if text == "Done."),
            "{items:#?}"
        );
    }

    #[test]
    fn keeps_record_timestamps_on_messages() {
        let lines = [
            r#"{"type":"USER_INPUT","content":"hi","timestamp":"2026-12-20T14:05:12Z"}"#,
            r#"{"type":"PLANNER_RESPONSE","content":"hello","timestamp":"2026-12-20T14:05:13Z"}"#,
        ]
        .join("\n");
        let (_, items) = replay_transcript(&lines);
        assert!(matches!(
            &items[0],
            Item::User {
                created_at_ms: Some(1797775512000),
                ..
            }
        ));
        assert!(matches!(
            &items[1],
            Item::Assistant {
                created_at_ms: Some(1797775513000),
                ..
            }
        ));
    }

    #[test]
    fn transcript_usage_adds_cached_reads_and_output() {
        let lines = [
            r#"{"type":"PLANNER_RESPONSE","input_tokens":14415,"cache_read_tokens":1536,"output_tokens":27,"content":"hi"}"#,
            r#"{"type":"PLANNER_RESPONSE","input_tokens":82,"cache_read_tokens":15936,"output_tokens":28,"content":"yo"}"#,
        ]
        .join("\n");
        assert_eq!(
            transcript_usage(&lines),
            HistoryUsage {
                context_tokens: Some(16046),
                context_window: None,
                context_ratio: None,
            }
        );
    }

    #[test]
    fn reads_transcript_and_lists_sessions_from_cache_metadata() {
        let root = temp_root("metadata");
        let project = root.join("project");
        let other = root.join("other");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let session = "11111111-2222-4333-8444-555555555555";
        let logs = root
            .join("brain")
            .join(session)
            .join(".system_generated")
            .join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(
            logs.join("transcript.jsonl"),
            [
                r#"{"type":"USER_INPUT","content":"<USER_REQUEST>\nhi\n</USER_REQUEST>"}"#,
                r#"{"type":"PLANNER_RESPONSE","input_tokens":100,"cache_read_tokens":20,"output_tokens":5,"content":"hello"}"#,
            ]
            .join("\n"),
        )
        .unwrap();
        let cache = root.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let project_uri = format!("file://{}", project.to_string_lossy());
        let mut conversations = serde_json::Map::new();
        conversations.insert(
            session.to_owned(),
            serde_json::json!({
                "summary": { "WorkspaceURIs": [project_uri], "Title": "" },
                "is_internal": false
            }),
        );
        conversations.insert(
            "internal-session".to_owned(),
            serde_json::json!({
                "summary": { "WorkspaceURIs": [format!("file://{}", project.to_string_lossy())] },
                "is_internal": true
            }),
        );
        std::fs::write(
            cache.join("conversation_metadata.json"),
            serde_json::json!({ "conversations": Value::Object(conversations) }).to_string(),
        )
        .unwrap();
        assert_eq!(
            list_sessions_in(&project, std::slice::from_ref(&root)),
            vec![session.to_owned()]
        );
        assert!(list_sessions_in(&other, std::slice::from_ref(&root)).is_empty());

        // load_session_history reads the real HOME roots, so exercise the pure parser here.
        let text = std::fs::read_to_string(logs.join("transcript.jsonl")).unwrap();
        let (_, items) = replay_transcript(&text);
        assert!(
            matches!(&items[0], Item::User { text, .. } if text == "hi"),
            "{items:#?}"
        );
        assert_eq!(transcript_usage(&text).context_tokens, Some(125));
        let _ = std::fs::remove_dir_all(&root);
    }
}
