//! Read session history from `~/.claude/projects/<encoded cwd>/<session>.jsonl`
//! and decode it into provider-neutral [`AgentEvent`]s.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::adapter::ClaudeAdapter;
use super::protocol::{self, Event};
use crate::agent::events::{AgentEvent, MessageAttachment, image_attachment, tool_image_of};
use crate::agent::provider::{HistoryUsage, LoadedHistory};
use crate::agent::reducer::{self, Item, Reducer};
use crate::agent::timestamps;

/// Claude Code's cwd encoding: every non-alphanumeric char becomes `-` (`/a/b` -> `-a-b`).
pub fn encode_project_dir(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The `~/.claude/projects/<encoded cwd>` directory.
pub fn project_dir(cwd: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join(".claude")
            .join("projects")
            .join(encode_project_dir(cwd)),
    )
}

/// Path to a session's transcript file (may not exist).
pub fn transcript_path(cwd: &Path, session_id: &str) -> Option<PathBuf> {
    Some(project_dir(cwd)?.join(format!("{session_id}.jsonl")))
}

/// List session ids that have a transcript file in this workspace directory
/// (newest first, by file mtime).
pub fn list_sessions(cwd: &Path) -> Vec<String> {
    let Some(dir) = project_dir(cwd) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<(std::time::SystemTime, String)> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                return None;
            }
            let stem = path.file_stem()?.to_str()?.to_owned();
            let modified = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(std::time::UNIX_EPOCH);
            Some((modified, stem))
        })
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.0));
    files.into_iter().map(|(_, id)| id).collect()
}

/// Decode transcript JSONL into provider-neutral events.
pub fn transcript_events(text: &str) -> Vec<AgentEvent> {
    transcript_timed_events(text)
        .into_iter()
        .map(|(event, _)| event)
        .collect()
}

/// Decode transcript JSONL into events with the timestamp of their source record.
pub fn transcript_timed_events(text: &str) -> Vec<(AgentEvent, Option<u64>)> {
    let mut adapter = ClaudeAdapter::new();
    let mut events = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        // Sub-agent sidechain records never enter the main timeline.
        if value
            .get("isSidechain")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let at_ms = timestamps::record_timestamp_ms(&value);
        let mut record_events = Vec::new();
        let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "user" => {
                if let Some((text, attachments)) = user_content_of(&value) {
                    if !text.trim().is_empty() || !attachments.is_empty() {
                        record_events.push(AgentEvent::UserMessage { text, attachments });
                    }
                } else {
                    let event = protocol::parse_value(&value);
                    if matches!(event, Event::ToolResult { .. }) {
                        record_events.extend(adapter.parse_event(event));
                    }
                }
            }
            "assistant" => {
                let event = protocol::parse_value(&value);
                if matches!(event, Event::Assistant { .. }) {
                    record_events.extend(adapter.parse_event(event));
                }
            }
            _ => {}
        }
        events.extend(record_events.into_iter().map(|event| (event, at_ms)));
    }
    events
}

/// Fold a transcript (JSONL text) into a timeline and keep the reducer's tracking
/// state (the next live event continues allocating ids after the history).
pub fn replay_transcript(text: &str) -> (Reducer, Vec<Item>) {
    reducer::replay_timed(transcript_timed_events(text))
}

/// Fold a transcript (JSONL text) into a timeline.
pub fn parse_transcript(text: &str) -> Vec<Item> {
    replay_transcript(text).1
}

/// Text and inline images of a user prompt row (tool_result rows yield `None`).
fn user_content_of(value: &Value) -> Option<(String, Vec<MessageAttachment>)> {
    let content = value.get("message")?.get("content")?;
    match content {
        Value::String(text) => Some((text.clone(), Vec::new())),
        Value::Array(blocks) => {
            let texts: Vec<&str> = blocks
                .iter()
                .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect();
            let attachments: Vec<MessageAttachment> = blocks
                .iter()
                .filter_map(tool_image_of)
                .enumerate()
                .map(|(index, image)| image_attachment(index, &image))
                .collect();
            if texts.is_empty() && attachments.is_empty() {
                None
            } else {
                Some((texts.join("\n"), attachments))
            }
        }
        _ => None,
    }
}

/// Context usage from the transcript's latest assistant row (and any
/// runtime-config / result window it recorded).
pub fn transcript_usage(text: &str) -> HistoryUsage {
    let mut usage = HistoryUsage::default();
    let mut ratio = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value
            .get("isSidechain")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        match value.get("type").and_then(Value::as_str).unwrap_or("") {
            "assistant" => {
                let raw = value
                    .get("message")
                    .and_then(|message| message.get("usage"));
                if let Some(tokens) = protocol::parse_usage(raw).context_tokens() {
                    usage.context_tokens = Some(tokens);
                }
                if let Some(value) = raw
                    .and_then(|usage| usage.get("context_usage_ratio"))
                    .and_then(Value::as_f64)
                    .filter(|ratio| *ratio > 0.0)
                {
                    ratio = Some(value);
                }
            }
            "runtime-config" => {
                if let Some(window) = value
                    .get("contextWindow")
                    .and_then(Value::as_u64)
                    .filter(|window| *window > 0)
                {
                    usage.context_window = Some(window);
                }
            }
            "result" | "cost-state" => {
                if let Some(window) = protocol::parse_context_window(&value) {
                    usage.context_window = Some(window);
                }
            }
            _ => {}
        }
    }
    usage.context_ratio = ratio;
    // Qoder records a context ratio rather than token counts; derive tokens
    // from the window its runtime-config reported when both are present.
    if usage.context_tokens.is_none()
        && let (Some(ratio), Some(window)) = (ratio, usage.context_window)
    {
        let tokens = (ratio * window as f64).round() as u64;
        if tokens > 0 {
            usage.context_tokens = Some(tokens);
        }
    }
    usage
}

/// Context usage from a session's transcript, without replaying the timeline.
pub fn load_session_usage(cwd: &Path, session_id: &str) -> Option<HistoryUsage> {
    let path = transcript_path(cwd, session_id)?;
    let text = std::fs::read_to_string(path).ok()?;
    Some(transcript_usage(&text))
}

/// Load a session's history; `None` when the file is missing or unreadable.
pub fn load_session_history(cwd: &Path, session_id: &str) -> Option<LoadedHistory> {
    let path = transcript_path(cwd, session_id)?;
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
    use crate::agent::reducer::Item;

    #[test]
    fn encodes_cwd_like_claude_code() {
        assert_eq!(
            encode_project_dir(Path::new("/private/tmp/nsh-claude-spike")),
            "-private-tmp-nsh-claude-spike"
        );
        assert_eq!(encode_project_dir(Path::new("/a/b")), "-a-b");
    }

    #[test]
    fn restores_user_images_and_tool_result_images() {
        let lines = [
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"what is this"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgo="}}]}}"#,
            r#"{"type":"assistant","message":{"id":"m1","role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Read","input":{"file_path":"shot.png"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":[{"type":"text","text":"Image"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AAAA"}}]}]}}"#,
        ]
        .join("\n");
        let items = parse_transcript(&lines);
        assert_eq!(items.len(), 2, "{items:#?}");
        match &items[0] {
            Item::User {
                text, attachments, ..
            } => {
                assert_eq!(text, "what is this");
                assert_eq!(attachments.len(), 1);
                assert_eq!(attachments[0].name, "image-1.png");
                assert_eq!(
                    attachments[0].preview.as_deref(),
                    Some("data:image/png;base64,iVBORw0KGgo=")
                );
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(
            &items[1],
            Item::Tool { tool, .. }
                if tool.images.len() == 1 && tool.images[0].data == "AAAA"
        ));
    }

    #[test]
    fn folds_user_assistant_tool_rows_and_skips_sidechain() {
        let lines = [
            r#"{"type":"queue-operation","operation":"enqueue"}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"Create note.txt"}]}}"#,
            r#"{"type":"assistant","message":{"id":"m1","role":"assistant","content":[{"type":"thinking","thinking":"let me"}]}}"#,
            r#"{"type":"assistant","message":{"id":"m1","role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Write","input":{"file_path":"/x/note.txt","content":"x"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"ok"}]}}"#,
            r#"{"type":"assistant","message":{"id":"m1","role":"assistant","content":[{"type":"text","text":"Done."}]}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"id":"sub","role":"assistant","content":[{"type":"text","text":"subagent"}]}}"#,
            r#"{"type":"attachment","attachment":{}}"#,
        ]
        .join("\n");
        let items = parse_transcript(&lines);
        assert_eq!(items.len(), 4, "{items:#?}");
        assert!(matches!(&items[0], Item::User { text, .. } if text == "Create note.txt"));
        assert!(
            matches!(&items[1], Item::Thinking { text, streaming: false, .. } if text == "let me")
        );
        assert!(
            matches!(&items[2], Item::Tool { tool, .. } if tool.name == "Write" && tool.status == crate::agent::reducer::ToolStatus::Done && tool.result.as_deref() == Some("ok"))
        );
        assert!(
            matches!(&items[3], Item::Assistant { text, streaming: false, .. } if text == "Done.")
        );
    }

    #[test]
    fn keeps_record_timestamps_on_messages() {
        let lines = [
            r#"{"type":"user","timestamp":"2026-12-20T14:05:12.000Z","message":{"role":"user","content":[{"type":"text","text":"hi"}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-20T14:05:13.000Z","message":{"role":"assistant","content":[{"type":"text","text":"hello"}]}}"#,
        ]
        .join("\n");
        let items = parse_transcript(&lines);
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
    fn transcript_usage_reads_latest_assistant_usage_and_window() {
        let text = [
            r#"{"type":"runtime-config","model":"m","contextWindow":400000}"#,
            r#"{"type":"assistant","message":{"role":"assistant","usage":{"input_tokens":100,"output_tokens":20,"cache_read_input_tokens":30,"cache_creation_input_tokens":5}}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"role":"assistant","usage":{"input_tokens":999,"output_tokens":999}}}"#,
            r#"{"type":"result","modelUsage":{"m":{"contextWindow":200000}}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","usage":{"input_tokens":40,"output_tokens":10,"cache_read_input_tokens":50,"cache_creation_input_tokens":0}}}"#,
        ]
        .join("\n");
        assert_eq!(
            transcript_usage(&text),
            HistoryUsage {
                context_tokens: Some(100),
                context_window: Some(200000),
                ..HistoryUsage::default()
            }
        );
    }

    #[test]
    fn transcript_usage_derives_tokens_from_qoder_ratio() {
        let text = [
            r#"{"type":"runtime-config","model":"m","contextWindow":400000}"#,
            r#"{"type":"assistant","message":{"role":"assistant","usage":{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":0,"cache_creation_input_tokens":0,"context_usage_ratio":0.25}}}"#,
        ]
        .join("\n");
        assert_eq!(
            transcript_usage(&text),
            HistoryUsage {
                context_tokens: Some(100000),
                context_window: Some(400000),
                context_ratio: Some(0.25),
            }
        );
        let unknown_window = [
            r#"{"type":"runtime-config","model":"efficient","contextWindow":null}"#,
            r#"{"type":"assistant","message":{"role":"assistant","usage":{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":0,"cache_creation_input_tokens":0,"context_usage_ratio":0.13812}}}"#,
        ]
        .join("\n");
        assert_eq!(
            transcript_usage(&unknown_window),
            HistoryUsage {
                context_tokens: None,
                context_window: None,
                context_ratio: Some(0.13812),
            }
        );
    }
}
