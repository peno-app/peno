//! Read Qoder session history from `~/.qoder/projects/<encoded cwd>/<session>.jsonl`.
//!
//! Qoder's transcript records use the same `user`/`assistant` content-block
//! shape as Claude Code, so parsing reuses [`crate::agent::claude::history`].

use std::path::{Path, PathBuf};

use crate::agent::claude::history as claude_history;
use crate::agent::events::AgentEvent;
use crate::agent::provider::{HistoryUsage, LoadedHistory};
use crate::agent::reducer::{self, Item, Reducer};

/// The `~/.qoder/projects/<encoded cwd>` directory.
pub fn project_dir(cwd: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join(".qoder")
            .join("projects")
            .join(claude_history::encode_project_dir(cwd)),
    )
}

pub fn transcript_path(cwd: &Path, session_id: &str) -> Option<PathBuf> {
    Some(project_dir(cwd)?.join(format!("{session_id}.jsonl")))
}

/// List session ids that have a transcript file for this workspace (newest first).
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

pub fn transcript_events(text: &str) -> Vec<AgentEvent> {
    claude_history::transcript_events(text)
}

pub fn replay_transcript(text: &str) -> (Reducer, Vec<Item>) {
    reducer::replay(transcript_events(text))
}

pub fn transcript_usage(text: &str) -> HistoryUsage {
    claude_history::transcript_usage(text)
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
    fn decodes_qoder_transcript_records() {
        let lines = [
            r#"{"type":"workspace-directories","sessionId":"s1","directories":["/x"]}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"Create note.txt"}]}}"#,
            r#"{"type":"assistant","message":{"id":"m1","role":"assistant","content":[{"type":"thinking","thinking":"let me"}]}}"#,
            r#"{"type":"assistant","message":{"id":"m1","role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Write","input":{"file_path":"/x/note.txt","content":"x"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"ok"}]}}"#,
            r#"{"type":"assistant","message":{"id":"m1","role":"assistant","content":[{"type":"text","text":"Done."}]}}"#,
        ]
        .join("\n");
        let items = replay_transcript(&lines).1;
        assert_eq!(items.len(), 4, "{items:#?}");
        assert!(matches!(&items[0], Item::User { text, .. } if text == "Create note.txt"));
        assert!(matches!(&items[1], Item::Thinking { .. }));
        assert!(
            matches!(&items[2], Item::Tool { tool, .. } if tool.name == "Write" && tool.status == ToolStatus::Done)
        );
        assert!(matches!(&items[3], Item::Assistant { text, .. } if text == "Done."));
    }
}
