//! Read CodeBuddy session history from
//! `~/.codebuddy/projects/<encoded cwd>/<session>.jsonl`.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::agent::events::{
    AgentEvent, image_attachment, split_embedded_content, tool_image_of, tool_images_of,
};
use crate::agent::provider::{HistoryUsage, LoadedHistory};
use crate::agent::reducer::{self, Item, Reducer};
use crate::agent::timestamps;

/// CodeBuddy's workspace directory name: canonicalize the cwd, strip the
/// leading separator and replace separators/colons with `-`
/// (`/private/tmp` -> `private-tmp`, unlike Claude's `-private-tmp`).
pub fn encode_project_dir(cwd: &Path) -> String {
    let canonical = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let text = canonical.to_string_lossy();
    let trimmed = text.trim_start_matches(['/', '\\']);
    trimmed
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':') {
                '-'
            } else {
                c
            }
        })
        .collect()
}

pub fn project_dir(cwd: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join(".codebuddy")
            .join("projects")
            .join(encode_project_dir(cwd)),
    )
}

pub fn transcript_path(cwd: &Path, session_id: &str) -> Option<PathBuf> {
    Some(project_dir(cwd)?.join(format!("{session_id}.jsonl")))
}

/// Session ids with saved transcripts for `cwd`, newest first.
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

/// Decode CodeBuddy transcript JSONL into provider-neutral events.
pub fn transcript_events(text: &str) -> Vec<AgentEvent> {
    transcript_timed_events(text)
        .into_iter()
        .map(|(event, _)| event)
        .collect()
}

/// Decode CodeBuddy transcript JSONL into events with their record timestamps.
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
        match value.get("type").and_then(Value::as_str).unwrap_or("") {
            "message" => message_events(&value, &mut record_events),
            "reasoning" => {
                let text = reasoning_text(&value);
                if !text.trim().is_empty() {
                    record_events.push(AgentEvent::ThinkingComplete { key: None, text });
                }
            }
            "function_call" => function_call_event(&value, &mut record_events),
            "function_call_result" => function_call_result_event(&value, &mut record_events),
            _ => {}
        }
        events.extend(record_events.into_iter().map(|event| (event, at_ms)));
    }
    events
}

fn message_events(value: &Value, events: &mut Vec<AgentEvent>) {
    let role = value.get("role").and_then(Value::as_str).unwrap_or("");
    let content = value.get("content");
    let text = content_blocks_text(content);
    if role == "user" {
        let mut attachments: Vec<_> = content
            .and_then(Value::as_array)
            .map(|blocks| {
                blocks
                    .iter()
                    .filter_map(tool_image_of)
                    .enumerate()
                    .map(|(index, image)| image_attachment(index, &image))
                    .collect()
            })
            .unwrap_or_default();
        if text.trim().is_empty() && attachments.is_empty() {
            return;
        }
        let stripped = strip_system_reminders(&text);
        if attachments.is_empty() {
            let paths = stripped
                .split("<image_local_path>")
                .skip(1)
                .filter_map(|s| {
                    s.split_once("</image_local_path>")
                        .map(|(path, _)| path.trim())
                })
                .take(9)
                .collect::<Vec<_>>();
            if !paths.is_empty() && paths.len() <= 8 {
                attachments = paths
                    .iter()
                    .enumerate()
                    .map(|(i, path)| clipboard_image(i, Path::new(path)))
                    .collect::<Option<Vec<_>>>()
                    .unwrap_or_default();
            }
        }
        let text = normalize_clipboard_images(&stripped, attachments.len());
        if !text.trim().is_empty() || !attachments.is_empty() {
            events.push(AgentEvent::UserMessage { text, attachments });
        }
        return;
    }
    if text.trim().is_empty() {
        return;
    }
    if role == "assistant" {
        events.push(AgentEvent::TextComplete { key: None, text });
    }
}

fn content_blocks_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|block| {
                let kind = block.get("type").and_then(Value::as_str).unwrap_or("");
                if matches!(kind, "input_text" | "output_text" | "text") {
                    block.get("text").and_then(Value::as_str)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

// Resolve only CodeBuddy-generated clipboard names inside the current user's
// private temporary directory. Never use the transcript as a general file reader.
fn clipboard_image(index: usize, path: &Path) -> Option<crate::agent::events::MessageAttachment> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use image::{ImageReader, Limits, codecs::jpeg::JpegEncoder};
    use std::io::BufReader;
    let dir = std::env::temp_dir().join("workbuddy-clipboard-images");
    let name = path.file_name()?.to_str()?;
    let (stem, ext) = name.strip_prefix("clipboard-")?.rsplit_once('.')?;
    let (date, suffix) = stem.rsplit_once('-')?;
    if !matches!(ext, "jpg" | "jpeg" | "png")
        || suffix.len() != 8
        || !suffix.bytes().all(|c| c.is_ascii_hexdigit())
        || date.len() != 24
        || !date.ends_with('Z')
        || !date
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'-' | b'T' | b'Z'))
        || dir.symlink_metadata().ok()?.is_symlink()
        || path.parent()?.canonicalize().ok()? != dir.canonicalize().ok()?
    {
        return None;
    }
    let local = dir.join(name);
    let meta = local.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 10 * 1024 * 1024 {
        return None;
    }
    let mut reader = ImageReader::new(BufReader::new(std::fs::File::open(local).ok()?))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    for side in [256, 160, 96] {
        let thumb = decoded.thumbnail(side, side).to_rgb8();
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 68)
            .encode_image(&thumb)
            .ok()?;
        if bytes.len() <= 9 * 1024 {
            let image = crate::agent::events::ToolImage {
                mime: "image/jpeg".into(),
                data: STANDARD.encode(bytes),
            };
            let mut attachment = image_attachment(index, &image);
            attachment.thumbnail = Some(image.data);
            return Some(attachment);
        }
    }
    None
}

// CodeBuddy appends temporary clipboard paths to the user turn on replay.
// Never open a transcript-supplied path or forward it to other devices.
fn normalize_clipboard_images(text: &str, embedded: usize) -> String {
    const OPEN: &str = "<image_local_path>";
    const CLOSE: &str = "</image_local_path>";
    let mut rest = text;
    let mut output = String::new();
    let mut count = 0;
    while let Some((before, after)) = rest.split_once(OPEN) {
        output.push_str(before);
        let Some((path, tail)) = after.split_once(CLOSE) else {
            output.push_str(OPEN);
            output.push_str(after);
            rest = "";
            break;
        };
        let normalized = path.trim().replace('\\', "/");
        if normalized.contains("/workbuddy-clipboard-images/") {
            count += 1;
        } else {
            output.push_str(OPEN);
            output.push_str(path);
            output.push_str(CLOSE);
        }
        rest = tail;
    }
    output.push_str(rest);
    let mut caption = output.trim().to_owned();
    for _ in embedded..count {
        if !caption.is_empty() {
            caption.push('\n');
        }
        caption.push_str("[Image]");
    }
    caption
}

fn strip_system_reminders(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<system-reminder") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start..];
        if let Some(end) = after_start.find("</system-reminder>") {
            rest = &after_start[end + "</system-reminder>".len()..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out.trim().to_owned()
}

fn reasoning_text(value: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(items) = value.get("rawContent").and_then(Value::as_array) {
        for item in items {
            if let Some(text) = item.get("text").and_then(Value::as_str)
                && !text.is_empty()
            {
                parts.push(text);
            }
        }
    }
    if parts.is_empty()
        && let Some(items) = value.get("content").and_then(Value::as_array)
    {
        for item in items {
            if let Some(text) = item.get("text").and_then(Value::as_str)
                && !text.is_empty()
            {
                parts.push(text);
            }
        }
    }
    parts.join("\n\n")
}

fn function_call_event(value: &Value, events: &mut Vec<AgentEvent>) {
    let Some(call_id) = value.get("callId").and_then(Value::as_str) else {
        return;
    };
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("tool")
        .to_owned();
    let input = match value.get("arguments") {
        Some(Value::String(text)) => {
            serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.clone()))
        }
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(Value::Null) | None => json!({}),
        Some(other) => other.clone(),
    };
    events.push(AgentEvent::ToolCall {
        tool_use_id: call_id.to_owned(),
        name,
        input,
    });
}

fn function_call_result_event(value: &Value, events: &mut Vec<AgentEvent>) {
    let Some(call_id) = value.get("callId").and_then(Value::as_str) else {
        return;
    };
    let status = value.get("status").and_then(Value::as_str).unwrap_or("");
    let is_error = matches!(status, "failed" | "error" | "cancelled" | "denied");
    let output = value.get("output");
    let mut content = output_text(output);
    let mut images = match output {
        Some(Value::Array(items)) => tool_images_of(items),
        Some(item @ Value::Object(_)) => tool_image_of(item).into_iter().collect(),
        _ => Vec::new(),
    };
    let (plain, embedded) = split_embedded_content(&content);
    if !embedded.is_empty() {
        content = plain;
        for image in embedded {
            if !images.contains(&image) {
                images.push(image);
            }
        }
    }
    events.push(AgentEvent::ToolResult {
        tool_use_id: call_id.to_owned(),
        content,
        images,
        is_error,
    });
}

fn output_text(output: Option<&Value>) -> String {
    match output {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| output_text(Some(item)))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Some(Value::Object(map)) => {
            if let Some(text) = map.get("text").and_then(Value::as_str) {
                text.to_owned()
            } else if output.and_then(tool_image_of).is_some() {
                String::new()
            } else {
                serde_json::to_string(output.unwrap_or(&Value::Null)).unwrap_or_default()
            }
        }
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

pub fn replay_transcript(text: &str) -> (Reducer, Vec<Item>) {
    reducer::replay_timed(transcript_timed_events(text))
}

/// Context usage reported by CodeBuddy: the latest `context-usage` row
/// (`contextTokens`), falling back to an assistant message's OpenAI-style
/// token usage (`input_tokens` already includes cached input, so only add
/// `output_tokens`).
pub fn transcript_usage(text: &str) -> HistoryUsage {
    let mut usage = HistoryUsage::default();
    let mut reported_tokens = None;
    let mut message_tokens = None;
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
        match value.get("type").and_then(Value::as_str).unwrap_or("") {
            "context-usage" => {
                if let Some(tokens) = value
                    .get("contextTokens")
                    .and_then(Value::as_u64)
                    .filter(|tokens| *tokens > 0)
                {
                    reported_tokens = Some(tokens);
                }
            }
            "message" | "function_call" => {
                let nested = value
                    .get("message")
                    .and_then(|message| message.get("usage"));
                let raw = nested.or_else(|| value.get("usage"));
                if let Some(tokens) = raw.and_then(message_context_tokens) {
                    message_tokens = Some(tokens);
                }
            }
            _ => {}
        }
    }
    usage.context_tokens = reported_tokens.or(message_tokens);
    usage
}

fn message_context_tokens(usage: &Value) -> Option<u64> {
    let n = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
    let total = n("total_tokens");
    let tokens = if total > 0 {
        total
    } else {
        n("input_tokens").saturating_add(n("output_tokens"))
    };
    (tokens > 0).then_some(tokens)
}

pub fn load_session_usage(cwd: &Path, session_id: &str) -> Option<HistoryUsage> {
    let path = transcript_path(cwd, session_id)?;
    let text = std::fs::read_to_string(path).ok()?;
    Some(transcript_usage(&text))
}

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
    use crate::agent::reducer::{Item, ToolStatus};

    #[test]
    fn encodes_project_dir_without_leading_dash() {
        assert_eq!(encode_project_dir(Path::new("/private/tmp")), "private-tmp");
        let dir = std::env::temp_dir().join(format!("nsh-codebuddy-enc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let encoded = encode_project_dir(&dir);
        assert!(!encoded.starts_with('-'), "{encoded}");
        assert!(!encoded.contains('/'), "{encoded}");
        assert!(
            encoded.ends_with(&format!("nsh-codebuddy-enc-{}", std::process::id())),
            "{encoded}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restores_bounded_clipboard_preview() {
        let dir = std::env::temp_dir().join("workbuddy-clipboard-images");
        std::fs::create_dir_all(&dir).unwrap();
        let name = format!(
            "clipboard-2026-12-22T09-22-39-883Z-{:08x}.jpg",
            std::process::id()
        );
        let path = dir.join(&name);
        let mut file = std::fs::File::create_new(&path).unwrap();
        image::DynamicImage::new_rgb8(520, 320)
            .write_to(&mut file, image::ImageFormat::Jpeg)
            .unwrap();
        drop(file);
        let record = json!({"type":"message", "role":"user", "content":format!("Is this?\n<image_local_path>{}</image_local_path>", path.display())});
        let (_, items) = replay_transcript(&record.to_string());
        std::fs::remove_file(path).unwrap();
        let [
            Item::User {
                text, attachments, ..
            },
        ] = items.as_slice()
        else {
            panic!()
        };
        assert_eq!(text, "Is this?");
        let jpeg = attachments[0].thumbnail.as_ref().unwrap();
        assert!(jpeg.starts_with("/9j/") && jpeg.len() <= 12 * 1024);
        assert!(clipboard_image(0, &std::env::temp_dir().join(name)).is_none());
    }

    #[test]
    fn clipboard_paths_are_not_replayed_as_user_text() {
        let tag = "<image_local_path>/var/folders/t6/T/workbuddy-clipboard-images/clipboard-123.jpg</image_local_path>";
        let record = json!({"type":"message", "role":"user", "content":[
            {"type":"input_text", "text":"Is that?"}, {"type":"input_text", "text":tag}
        ]});
        let (_, items) = replay_transcript(&record.to_string());
        assert!(matches!(&items[..], [Item::User { text, .. }] if text == "Is that?\n[Image]"));
        assert_eq!(
            normalize_clipboard_images(&format!("{tag}{tag}"), 0),
            "[Image]\n[Image]"
        );
        assert_eq!(normalize_clipboard_images(tag, 1), "");
        let literal = "Explain <image_local_path>example</image_local_path>";
        assert_eq!(normalize_clipboard_images(literal, 0), literal);
    }

    #[test]
    fn restores_user_and_tool_images() {
        let lines = [
            r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"look"},{"type":"input_image","image_url":"data:image/png;base64,AAAA"}]}"#,
            r#"{"type":"function_call","callId":"c1","name":"Read","arguments":"{}"}"#,
            r#"{"type":"function_call_result","callId":"c1","status":"completed","output":[{"type":"output_text","text":"img"},{"type":"image","mimeType":"image/png","data":"BBBB"}]}"#,
        ]
        .join("\n");
        let items = replay_transcript(&lines).1;
        assert_eq!(items.len(), 2, "{items:#?}");
        match &items[0] {
            Item::User {
                text, attachments, ..
            } => {
                assert_eq!(text, "look");
                assert_eq!(attachments.len(), 1);
                assert_eq!(
                    attachments[0].preview.as_deref(),
                    Some("data:image/png;base64,AAAA")
                );
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(
            &items[1],
            Item::Tool { tool, .. }
                if tool.result.as_deref() == Some("img")
                    && tool.images.len() == 1
                    && tool.images[0].data == "BBBB"
        ));
    }

    #[test]
    fn view_image_output_does_not_replay_base64_as_text() {
        let output = serde_json::to_string(&json!([
            {"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}
        ]))
        .unwrap();
        let lines = [
            r#"{"type":"function_call","callId":"c1","name":"ViewImage","arguments":"{}"}"#
                .to_owned(),
            serde_json::to_string(&json!({
                "type":"function_call_result",
                "callId":"c1",
                "status":"completed",
                "output":{"type":"text","text":output}
            }))
            .unwrap(),
        ]
        .join("\n");
        let items = replay_transcript(&lines).1;
        assert!(
            matches!(
                &items[0],
                Item::Tool { tool, .. }
                    if tool.result.as_deref() == Some("") && tool.images.len() == 1
            ),
            "{items:#?}"
        );
    }

    #[test]
    fn unresolved_codebuddy_tool_calls_restore_as_interrupted() {
        let lines = [
            r#"{"type":"message","role":"user","content":"finish the menu"}"#,
            r#"{"type":"reasoning","rawContent":[{"type":"text","text":"let me edit and test"}]}"#,
            r#"{"type":"function_call","callId":"c1","name":"Write","arguments":"{\"file_path\":\"a.rs\"}"}"#,
            r#"{"type":"function_call","callId":"c2","name":"Bash","arguments":"{\"command\":\"cargo test\"}"}"#,
            r#"{"type":"message","role":"user","content":"done?"}"#,
        ]
        .join("\n");
        let items = replay_transcript(&lines).1;
        let tools: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                Item::Tool { tool, .. } => {
                    Some((tool.name.as_str(), tool.status, tool.result.as_deref()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(tools.len(), 2, "{items:#?}");
        assert!(
            tools
                .iter()
                .all(|(_, status, _)| *status == ToolStatus::Interrupted),
            "{tools:?}"
        );
        assert!(
            tools
                .iter()
                .all(|(_, _, result)| result.is_some_and(|text| text.contains("Interrupted")))
        );
    }

    #[test]
    fn folds_codebuddy_records_and_strips_injected_context() {
        let lines = [
            r#"{"type":"session-meta","sessionId":"s1"}"#,
            r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"<system-reminder data-role=\"user-context\">ctx</system-reminder>\nCreate note.txt"}]}"#,
            r#"{"type":"reasoning","rawContent":[{"type":"reasoning_text","text":"think"}]}"#,
            r#"{"type":"function_call","callId":"c1","name":"Write","arguments":"{\"file_path\":\"/tmp/note.txt\",\"content\":\"x\"}"}"#,
            r#"{"type":"function_call_result","callId":"c1","name":"Write","status":"completed","output":{"type":"text","text":"ok"}}"#,
            r#"{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Done."}]}"#,
            r#"{"type":"function_call","callId":"c2","name":"Bash","arguments":"not json"}"#,
            r#"{"type":"function_call_result","callId":"c2","status":"failed","output":"boom"}"#,
        ]
        .join("\n");
        let items = replay_transcript(&lines).1;
        assert!(
            matches!(&items[0], Item::User { text, .. } if text == "Create note.txt"),
            "{items:#?}"
        );
        assert!(matches!(&items[1], Item::Thinking { text, .. } if text == "think"));
        assert!(
            matches!(&items[2], Item::Tool { tool, .. } if tool.name == "Write" && tool.status == ToolStatus::Done && tool.result.as_deref() == Some("ok"))
        );
        assert!(matches!(&items[3], Item::Assistant { text, .. } if text == "Done."));
        assert!(
            matches!(&items[4], Item::Tool { tool, .. } if tool.name == "Bash" && tool.status == ToolStatus::Failed && tool.is_error)
        );
    }

    #[test]
    fn keeps_record_timestamps_on_messages() {
        let lines = [
            r#"{"type":"message","role":"user","content":"hi","timestamp":"2026-12-20T14:05:12Z"}"#,
            r#"{"type":"message","role":"assistant","content":"hello","timestamp":"2026-12-20T14:05:13Z"}"#,
        ]
        .join("\n");
        let items = replay_transcript(&lines).1;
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
    fn transcript_usage_prefers_context_usage_and_falls_back_to_message_usage() {
        let usage_line = r#"{"type":"message","role":"assistant","content":[],"message":{"usage":{"input_tokens":1000,"output_tokens":50,"total_tokens":1050,"cache_read_input_tokens":800}}}"#;
        let reported = [
            usage_line,
            r#"{"type":"context-usage","contextTokens":1200}"#,
        ]
        .join("\n");
        assert_eq!(
            transcript_usage(&reported),
            HistoryUsage {
                context_tokens: Some(1200),
                context_window: None,
                context_ratio: None,
            }
        );
        assert_eq!(
            transcript_usage(usage_line),
            HistoryUsage {
                context_tokens: Some(1050),
                context_window: None,
                context_ratio: None,
            }
        );
    }
}
