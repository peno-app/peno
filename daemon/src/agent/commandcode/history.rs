//! Read Command Code session history from `~/.commandcode/projects/<slug>/<id>.jsonl`.
//!
//! Command Code transcripts wrap each message in a `{"type":"message",...}`
//! record whose inner `message` uses the same content-block shape as Claude
//! Code, so timeline replay converts records and reuses
//! [`crate::agent::claude::history`].

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::agent::claude::history as claude_history;
use crate::agent::events::AgentEvent;
use crate::agent::provider::{HistoryUsage, LoadedHistory};
use crate::agent::reducer::{Item, Reducer};

/// Convert a workspace path to Command Code's project directory name:
/// lowercase, non-alphanumeric runs collapse to `-`, and leading/trailing
/// dashes are trimmed.
pub fn project_dir_name(cwd: &Path) -> String {
    let mut slug = String::new();
    for ch in cwd.to_string_lossy().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "root".to_owned()
    } else {
        slug.to_owned()
    }
}

fn project_dir_in(home: &Path, cwd: &Path) -> PathBuf {
    home.join(".commandcode")
        .join("projects")
        .join(project_dir_name(cwd))
}

/// The `~/.commandcode/projects/<slug>` directory.
pub fn project_dir(cwd: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(project_dir_in(Path::new(&home), cwd))
}

pub fn transcript_path(cwd: &Path, session_id: &str) -> Option<PathBuf> {
    Some(project_dir(cwd)?.join(format!("{session_id}.jsonl")))
}

/// Session ids that have a main transcript file in `dir` (newest first).
fn list_sessions_in(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(std::time::SystemTime, String)> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            // Sidecars share the `.jsonl` suffix with a dotted stem:
            // `<id>.checkpoints.jsonl`, `<id>.prompts.jsonl`, ...
            let stem = name.strip_suffix(".jsonl")?;
            if stem.is_empty() || stem.contains('.') {
                return None;
            }
            let modified = entry
                .metadata()
                .ok()
                .and_then(|metadata| metadata.modified().ok())
                .unwrap_or(std::time::UNIX_EPOCH);
            Some((modified, stem.to_owned()))
        })
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.0));
    files.into_iter().map(|(_, id)| id).collect()
}

/// List session ids that have a transcript file for this workspace (newest first).
pub fn list_sessions(cwd: &Path) -> Vec<String> {
    let Some(dir) = project_dir(cwd) else {
        return Vec::new();
    };
    list_sessions_in(&dir)
}

fn is_hidden_message(message: &Value) -> bool {
    message
        .pointer("/meta/isMeta")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// Rewrite Command Code transcript lines into the Claude Code transcript
/// shape (`{"type":"user"|"assistant","message":{...}}`) that the shared
/// timeline parser understands.
fn claude_transcript(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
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
        if is_hidden_message(message) {
            continue;
        }
        let Some(role) = message.get("role").and_then(Value::as_str) else {
            continue;
        };
        if role != "user" && role != "assistant" {
            continue;
        }
        let mut record = json!({ "type": role, "message": message });
        if let Some(map) = record.as_object_mut()
            && let Some(timestamp) = value.get("timestamp").and_then(Value::as_str)
        {
            map.insert("timestamp".to_owned(), Value::String(timestamp.to_owned()));
        }
        out.push_str(&record.to_string());
        out.push('\n');
    }
    out
}

pub fn transcript_events(text: &str) -> Vec<AgentEvent> {
    claude_history::transcript_events(&claude_transcript(text))
}

pub fn replay_transcript(text: &str) -> (Reducer, Vec<Item>) {
    claude_history::replay_transcript(&claude_transcript(text))
}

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
        if message.get("role").and_then(Value::as_str) != Some("assistant")
            || is_hidden_message(message)
        {
            continue;
        }
        let Some(raw) = value.get("usage") else {
            continue;
        };
        let count = |key: &str| raw.get(key).and_then(Value::as_u64).unwrap_or(0);
        let tokens = count("inputTokens")
            .saturating_add(count("outputTokens"))
            .saturating_add(count("cacheReadTokens"))
            .saturating_add(count("cacheWriteTokens"));
        if tokens > 0 {
            usage.context_tokens = Some(tokens);
        }
    }
    usage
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
    fn project_dir_name_lowercases_and_replaces_separators() {
        assert_eq!(
            project_dir_name(Path::new("/Users/Alice/Projects/My_App.v2")),
            "users-alice-projects-my-app-v2"
        );
        assert_eq!(project_dir_name(Path::new("/")), "root");
        assert_eq!(
            project_dir_name(Path::new("/Users/Alice//a__b")),
            "users-alice-a-b"
        );
    }

    #[test]
    fn lists_only_main_transcripts_newest_first() {
        let dir =
            std::env::temp_dir().join(format!("nsh-commandcode-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("11111111-1111-4111-8111-111111111111.jsonl");
        let new = dir.join("22222222-2222-4222-8222-222222222222.jsonl");
        std::fs::write(&old, "").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        std::fs::write(&new, "").unwrap();
        std::fs::write(
            dir.join("22222222-2222-4222-8222-222222222222.meta.json"),
            "{}",
        )
        .unwrap();
        std::fs::write(
            dir.join("22222222-2222-4222-8222-222222222222.checkpoints.jsonl"),
            "",
        )
        .unwrap();
        std::fs::write(
            dir.join("22222222-2222-4222-8222-222222222222.prompts.jsonl"),
            "",
        )
        .unwrap();
        let sessions = list_sessions_in(&dir);
        assert_eq!(
            sessions,
            vec![
                "22222222-2222-4222-8222-222222222222".to_owned(),
                "11111111-1111-4111-8111-111111111111".to_owned()
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodes_command_code_transcript_records() {
        let lines = [
            r#"{"type":"session","version":3,"id":"s1","cwd":"/x"}"#,
            r#"{"type":"model_change","id":"m0","model":"fake/model"}"#,
            r#"{"type":"message","id":"u1","timestamp":"2026-12-16T12:00:00.000Z","message":{"role":"user","content":[{"type":"text","text":"Create note.txt"}],"meta":{"source":"user"}}}"#,
            r#"{"type":"message","id":"h1","message":{"role":"user","content":[{"type":"text","text":"hidden system"}],"meta":{"isMeta":true}}}"#,
            r#"{"type":"message","id":"a1","timestamp":"2026-12-16T12:00:01.000Z","usage":{"inputTokens":10,"outputTokens":5,"cacheReadTokens":2,"cacheWriteTokens":1},"message":{"role":"assistant","content":[{"type":"thinking","thinking":"let me","signature":""},{"type":"tool_use","id":"toolu_1","name":"write_file","input":{"file_path":"/x/note.txt","content":"x"}}]}}"#,
            r#"{"type":"message","id":"u2","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":[{"type":"text","text":"ok"}]}],"meta":{"source":"tool"}}}"#,
            r#"{"type":"message","id":"a2","usage":{"inputTokens":12,"outputTokens":3},"message":{"role":"assistant","content":[{"type":"text","text":"Done."}]}}"#,
        ]
        .join("\n");
        let items = replay_transcript(&lines).1;
        assert_eq!(items.len(), 4, "{items:#?}");
        assert!(matches!(&items[0], Item::User { text, .. } if text == "Create note.txt"));
        assert!(matches!(&items[1], Item::Thinking { .. }));
        assert!(
            matches!(&items[2], Item::Tool { tool, .. } if tool.name == "write_file" && tool.status == ToolStatus::Done)
        );
        assert!(matches!(&items[3], Item::Assistant { text, .. } if text == "Done."));
        let usage = transcript_usage(&lines);
        assert_eq!(usage.context_tokens, Some(15));
    }

    #[test]
    fn project_dir_lives_under_commandcode_home() {
        let dir = project_dir_in(Path::new("/home/user"), Path::new("/Work/App"));
        assert_eq!(
            dir,
            PathBuf::from("/home/user/.commandcode/projects/work-app")
        );
    }
}
