//! Read DeepSeek Harness session history from
//! `$DSH_HOME/sessions/<encoded-cwd>/<session-id>/session.vN.jsonl(.zstd)`.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::agent::events::AgentEvent;
use crate::agent::opencode::tools;
use crate::agent::provider::{HistoryUsage, LoadedHistory};
use crate::agent::reducer::{self, Item, Reducer};
use crate::agent::timestamps;

/// Highest session-log format generation this loader decodes.
pub const MAX_SUPPORTED_SESSION_FORMAT_VERSION: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionFileInfo {
    pub version: u32,
    pub compressed: bool,
}

fn dsh_home() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("DSH_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let home = std::env::var_os("NSH_AGENT_IDE_HOME")
        .filter(|value| !value.is_empty())
        .or_else(|| std::env::var_os("HOME"))
        .or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".dsh"))
}

/// Encode a workspace path the way DSH buckets sessions on disk.
pub fn encode_cwd_bucket(cwd: &Path) -> String {
    let text = cwd.to_string_lossy();
    let mut readable = String::new();
    let mut separator_run = false;
    for unit in text.encode_utf16() {
        let is_separator = unit == u16::from(b'/')
            || unit == u16::from(b'\\')
            || unit == u16::from(b':');
        if is_separator {
            if !separator_run {
                readable.push('-');
            }
            separator_run = true;
            continue;
        }
        separator_run = false;
        let allowed = unit < 0x80
            && unit != u16::from(b'~')
            && ((unit as u8).is_ascii_alphanumeric()
                || matches!(unit as u8, b'.' | b'_' | b'-'));
        if allowed {
            readable.push((unit as u8) as char);
        } else {
            readable.push_str(&format!("~{unit:04X}"));
        }
    }
    let slug = readable.trim_start_matches('-');
    let slug = if slug.is_empty() { "root" } else { slug };
    let truncated: String = slug.chars().take(251).collect();
    format!("--{truncated}--")
}

pub fn parse_session_file_name(name: &str) -> Option<SessionFileInfo> {
    let lower = name.to_ascii_lowercase();
    let rest = lower.strip_prefix("session")?;
    let (version, rest) = if let Some(after) = rest.strip_prefix(".v") {
        let digits_end = after
            .find(|ch: char| !ch.is_ascii_digit())
            .unwrap_or(after.len());
        if digits_end == 0 {
            return None;
        }
        let version = after[..digits_end].parse::<u32>().ok()?;
        (version, &after[digits_end..])
    } else {
        (0, rest)
    };
    match rest.strip_prefix(".jsonl")? {
        "" => Some(SessionFileInfo {
            version,
            compressed: false,
        }),
        ".zstd" => Some(SessionFileInfo {
            version,
            compressed: true,
        }),
        _ => None,
    }
}

fn valid_session_id(session_id: &str) -> bool {
    let mut chars = session_id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    session_id.len() <= 128
        && first.is_ascii_alphanumeric()
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

struct CanonicalSessionFile {
    path: PathBuf,
    info: SessionFileInfo,
    modified: SystemTime,
}

fn canonical_session_file(session_dir: &Path) -> Option<CanonicalSessionFile> {
    let entries = std::fs::read_dir(session_dir).ok()?;
    let mut best: Option<CanonicalSessionFile> = None;
    for entry in entries.filter_map(|entry| entry.ok()) {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() && !file_type.is_symlink() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some(info) = parse_session_file_name(&name) else {
            continue;
        };
        let modified = entry
            .metadata()
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .unwrap_or(UNIX_EPOCH);
        let replace = match &best {
            None => true,
            Some(current) if info.version != current.info.version => {
                info.version > current.info.version
            }
            Some(current) if modified != current.modified => modified > current.modified,
            Some(current) => info.compressed && !current.info.compressed,
        };
        if replace {
            best = Some(CanonicalSessionFile {
                path: entry.path(),
                info,
                modified,
            });
        }
    }
    let best = best?;
    (best.info.version <= MAX_SUPPORTED_SESSION_FORMAT_VERSION).then_some(best)
}

fn candidate_buckets(cwd: &Path) -> Vec<String> {
    let mut buckets = vec![encode_cwd_bucket(cwd)];
    if let Ok(canonical) = std::fs::canonicalize(cwd) {
        let encoded = encode_cwd_bucket(&canonical);
        if !buckets.contains(&encoded) {
            buckets.push(encoded);
        }
    }
    buckets
}

fn session_dir_in(home: &Path, cwd: &Path, session_id: &str) -> Option<PathBuf> {
    if !valid_session_id(session_id) {
        return None;
    }
    let sessions = home.join("sessions");
    for bucket in candidate_buckets(cwd) {
        let dir = sessions.join(bucket).join(session_id);
        if dir.is_dir() {
            return Some(dir);
        }
    }
    let entries = std::fs::read_dir(&sessions).ok()?;
    entries.filter_map(|entry| entry.ok()).find_map(|entry| {
        if !entry.path().is_dir() {
            return None;
        }
        let dir = entry.path().join(session_id);
        dir.is_dir().then_some(dir)
    })
}

fn decode_session_file(path: &Path, compressed: bool) -> Option<String> {
    if compressed {
        let file = std::fs::File::open(path).ok()?;
        let bytes = zstd::stream::decode_all(file).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        std::fs::read_to_string(path).ok()
    }
}

fn read_session_text(home: &Path, cwd: &Path, session_id: &str) -> Option<String> {
    let dir = session_dir_in(home, cwd, session_id)?;
    let file = canonical_session_file(&dir)?;
    decode_session_file(&file.path, file.info.compressed)
}

pub(crate) fn list_sessions_in(home: &Path, cwd: &Path) -> Vec<String> {
    let sessions = home.join("sessions");
    let mut seen = std::collections::HashSet::new();
    let mut found: Vec<(SystemTime, String)> = Vec::new();
    for bucket in candidate_buckets(cwd) {
        let Ok(entries) = std::fs::read_dir(sessions.join(bucket)) else {
            continue;
        };
        for entry in entries.filter_map(|entry| entry.ok()) {
            if !entry.path().is_dir() {
                continue;
            }
            let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !valid_session_id(&id) || !seen.insert(id.clone()) {
                continue;
            }
            let Some(file) = canonical_session_file(&entry.path()) else {
                continue;
            };
            found.push((file.modified, id));
        }
    }
    found.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    found.into_iter().map(|(_, id)| id).collect()
}

pub fn list_sessions(cwd: &Path) -> Vec<String> {
    let Some(home) = dsh_home() else {
        return Vec::new();
    };
    list_sessions_in(&home, cwd)
}

fn content_text(content: Option<&Value>, allow_input_text: bool) -> Option<String> {
    let content = content?;
    let text = match content {
        Value::String(text) => {
            if text.is_empty() {
                return None;
            }
            text.clone()
        }
        Value::Array(items) => {
            let mut parts = Vec::new();
            for item in items {
                if allow_input_text && let Some(text) = item.as_str() {
                    parts.push(text);
                    continue;
                }
                let Some(block) = item.as_object() else {
                    continue;
                };
                let kind = block.get("type").and_then(Value::as_str).unwrap_or("");
                if (kind == "text"
                    || kind == "output_text"
                    || (allow_input_text && kind == "input_text"))
                    && let Some(text) = block
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|text| !text.is_empty())
                {
                    parts.push(text);
                }
            }
            parts.join("\n")
        }
        _ => return None,
    };
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn token_usage_total(usage: &Value) -> Option<u64> {
    let count = |keys: &[&str]| -> u64 {
        keys.iter()
            .find_map(|key| usage.get(*key).and_then(Value::as_u64))
            .unwrap_or(0)
    };
    let total = count(&["totalTokens", "total_tokens"]);
    if total > 0 {
        return Some(total);
    }
    let sum = count(&["inputTokens", "input_tokens"])
        + count(&["outputTokens", "output_tokens"])
        + count(&[
            "cacheReadTokens",
            "cachedInputTokens",
            "cache_read_input_tokens",
        ])
        + count(&[
            "cacheWriteTokens",
            "cache_creation_input_tokens",
        ]);
    (sum > 0).then_some(sum)
}

fn canonical_tool_name(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "bash" | "shell" | "run_command" => "Bash".to_owned(),
        "read" => "Read".to_owned(),
        "write" => "Write".to_owned(),
        "edit" | "patch" | "multiedit" => "Edit".to_owned(),
        "apply_patch" => "apply_patch".to_owned(),
        "glob" => "Glob".to_owned(),
        "grep" => "Grep".to_owned(),
        "ls" | "list" => "ls".to_owned(),
        "web_fetch" | "webfetch" => "WebFetch".to_owned(),
        "todo_write" | "todowrite" => "TodoWrite".to_owned(),
        "todo_read" | "todoread" => "TodoRead".to_owned(),
        "skill" => "Skill".to_owned(),
        "task" | "agent" => "Agent".to_owned(),
        "ask_user_question" | "question" => "AskUserQuestion".to_owned(),
        _ => raw.trim().to_owned(),
    }
}

fn parse_tool_arguments(arguments: Option<&Value>) -> Value {
    let parsed = match arguments {
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                json!({})
            } else {
                serde_json::from_str::<Value>(trimmed).unwrap_or_else(|_| json!({ "input": trimmed }))
            }
        }
        Some(value) if value.is_null() => json!({}),
        Some(value) => value.clone(),
        None => json!({}),
    };
    if parsed.is_object() {
        parsed
    } else {
        json!({ "input": parsed })
    }
}

struct SessionHeader {
    version: u32,
    subagent: bool,
}

fn session_header(text: &str) -> Option<SessionHeader> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value.get("type").and_then(Value::as_str) != Some("session") {
            continue;
        }
        let version = value
            .get("version")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        let subagent = value.get("origin").and_then(Value::as_str) == Some("subagent")
            || value
                .get("delegationDepth")
                .and_then(Value::as_u64)
                .is_some_and(|depth| depth > 0);
        return Some(SessionHeader { version, subagent });
    }
    None
}

/// Decode transcript JSONL into provider-neutral events with source timestamps.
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
        let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
        let at_ms = timestamps::record_timestamp_ms(&value);
        let Some(data) = value.get("data") else {
            continue;
        };
        match kind {
            "user/message" => {
                let source_kind = data
                    .pointer("/source/kind")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if source_kind.is_some_and(|kind| kind != "user") {
                    continue;
                }
                if let Some(text) = content_text(data.get("content"), true) {
                    events.push((
                        AgentEvent::UserMessage {
                            text,
                            attachments: Vec::new(),
                        },
                        at_ms,
                    ));
                }
            }
            "assistant/message" => {
                let Some(message) = data.get("message") else {
                    continue;
                };
                let mut thinking = Vec::new();
                let mut texts = Vec::new();
                if let Some(items) = message.get("content").and_then(Value::as_array) {
                    for item in items {
                        let Some(block) = item.as_object() else {
                            continue;
                        };
                        let block_kind = block.get("type").and_then(Value::as_str).unwrap_or("");
                        let text = block.get("text").and_then(Value::as_str);
                        match block_kind {
                            "reasoning" => {
                                if let Some(text) = text.filter(|text| !text.trim().is_empty()) {
                                    thinking.push(text.to_owned());
                                }
                            }
                            "text" | "output_text" => {
                                if let Some(text) = text.filter(|text| !text.is_empty()) {
                                    texts.push(text.to_owned());
                                }
                            }
                            _ => {}
                        }
                    }
                }
                for text in thinking {
                    events.push((
                        AgentEvent::ThinkingComplete { key: None, text },
                        at_ms,
                    ));
                }
                let joined = texts.join("\n");
                let joined = joined.trim();
                if !joined.is_empty() {
                    events.push((
                        AgentEvent::TextComplete {
                            key: None,
                            text: joined.to_owned(),
                        },
                        at_ms,
                    ));
                }
            }
            "tool/call" => {
                let Some(call_id) = data.get("callId").and_then(Value::as_str) else {
                    continue;
                };
                let Some(raw_name) = data.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let name = canonical_tool_name(raw_name);
                let input = tools::normalize_tool_input(
                    &name,
                    parse_tool_arguments(data.get("arguments")),
                );
                events.push((
                    AgentEvent::ToolCall {
                        tool_use_id: call_id.to_owned(),
                        name,
                        input,
                    },
                    at_ms,
                ));
            }
            "tool/result" => {
                let Some(message) = data.get("message") else {
                    continue;
                };
                let Some(call_id) = message.get("toolCallId").and_then(Value::as_str) else {
                    continue;
                };
                let content = content_text(message.get("content"), true).unwrap_or_default();
                let is_error = message
                    .get("isError")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                events.push((
                    AgentEvent::ToolResult {
                        tool_use_id: call_id.to_owned(),
                        content,
                        images: Vec::new(),
                        is_error,
                    },
                    at_ms,
                ));
            }
            _ => {}
        }
    }
    events
}

pub fn transcript_events(text: &str) -> Vec<AgentEvent> {
    transcript_timed_events(text)
        .into_iter()
        .map(|(event, _)| event)
        .collect()
}

pub fn replay_transcript(text: &str) -> (Reducer, Vec<Item>) {
    reducer::replay_timed(transcript_timed_events(text))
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
        match value.get("type").and_then(Value::as_str).unwrap_or("") {
            "assistant/message" => {
                if let Some(tokens) = value.pointer("/data/usage").and_then(token_usage_total) {
                    usage.context_tokens = Some(tokens);
                }
            }
            "request/context" => {
                if let Some(window) = value
                    .pointer("/data/contextWindow")
                    .or_else(|| value.pointer("/data/context_window"))
                    .and_then(Value::as_u64)
                    .filter(|window| *window > 0)
                {
                    usage.context_window = Some(window);
                }
            }
            _ => {}
        }
    }
    usage
}

fn usable_transcript(text: &str) -> bool {
    match session_header(text) {
        Some(header) => {
            header.version <= MAX_SUPPORTED_SESSION_FORMAT_VERSION && !header.subagent
        }
        None => true,
    }
}

pub(crate) fn load_session_history_in(
    home: &Path,
    cwd: &Path,
    session_id: &str,
) -> Option<LoadedHistory> {
    let text = read_session_text(home, cwd, session_id)?;
    if !usable_transcript(&text) {
        return None;
    }
    let (reducer, items) = replay_transcript(&text);
    Some(LoadedHistory {
        reducer,
        items,
        usage: transcript_usage(&text),
    })
}

pub(crate) fn load_session_usage_in(
    home: &Path,
    cwd: &Path,
    session_id: &str,
) -> Option<HistoryUsage> {
    let text = read_session_text(home, cwd, session_id)?;
    if !usable_transcript(&text) {
        return None;
    }
    Some(transcript_usage(&text))
}

pub fn load_session_history(cwd: &Path, session_id: &str) -> Option<LoadedHistory> {
    let home = dsh_home()?;
    load_session_history_in(&home, cwd, session_id)
}

pub fn load_session_usage(cwd: &Path, session_id: &str) -> Option<HistoryUsage> {
    let home = dsh_home()?;
    load_session_usage_in(&home, cwd, session_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::reducer::{Item, ToolStatus};
    use std::io::Write;

    fn temp_home(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nsh-dsh-history-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_session_in(home: &Path, cwd: &Path, session_id: &str, name: &str, text: &str) {
        let dir = home
            .join("sessions")
            .join(encode_cwd_bucket(cwd))
            .join(session_id);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        if name.ends_with(".zstd") {
            let mut encoder = zstd::stream::write::Encoder::new(Vec::new(), 0).unwrap();
            encoder.write_all(text.as_bytes()).unwrap();
            let bytes = encoder.finish().unwrap();
            std::fs::write(path, bytes).unwrap();
        } else {
            std::fs::write(path, text).unwrap();
        }
    }

    #[test]
    fn encodes_cwd_bucket_like_dsh() {
        assert_eq!(
            encode_cwd_bucket(Path::new("/private/tmp/My_App.v2")),
            "--private-tmp-My_App.v2--"
        );
        assert_eq!(
            encode_cwd_bucket(Path::new(r"C:\Users\Alice\x")),
            "--C-Users-Alice-x--"
        );
        assert_eq!(encode_cwd_bucket(Path::new("/")), "--root--");
        assert_eq!(encode_cwd_bucket(Path::new("/a/b~c")), "--a-b~007Ec--");
    }

    #[test]
    fn parses_session_file_generations() {
        assert_eq!(
            parse_session_file_name("session.jsonl"),
            Some(SessionFileInfo {
                version: 0,
                compressed: false
            })
        );
        assert_eq!(
            parse_session_file_name("session.v4.jsonl.zstd"),
            Some(SessionFileInfo {
                version: 4,
                compressed: true
            })
        );
        assert_eq!(parse_session_file_name("session.vx.jsonl"), None);
        assert_eq!(parse_session_file_name("session.lock"), None);
        assert_eq!(parse_session_file_name("session.v4.jsonl.zst"), None);
    }

    #[test]
    fn lists_sessions_newest_first_and_skips_unsupported_generations() {
        let home = temp_home("list");
        let cwd = home.join("work");
        std::fs::create_dir_all(&cwd).unwrap();
        write_session_in(&home, &cwd, "s-old", "session.jsonl", "");
        std::thread::sleep(std::time::Duration::from_millis(10));
        write_session_in(&home, &cwd, "s-new", "session.v4.jsonl", "");
        write_session_in(&home, &cwd, "s-future", "session.v9.jsonl", "");
        let sessions = list_sessions_in(&home, &cwd);
        assert_eq!(sessions, vec!["s-new".to_owned(), "s-old".to_owned()]);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn decodes_transcript_user_assistant_tools_and_usage() {
        let lines = [
            r#"{"type":"session","version":4,"id":"s1","cwd":"/x","createdAt":1798038468213,"delegationDepth":0}"#,
            r#"{"type":"user/message","seq":1,"time":1798038469141,"data":{"content":[{"type":"text","text":"Read note.txt"}],"source":{"kind":"user"}}}"#,
            r#"{"type":"user/message","seq":2,"time":1798038469142,"data":{"content":[{"type":"text","text":"<system-reminder>ignore</system-reminder>"}],"source":{"kind":"runtime-context"}}}"#,
            r#"{"type":"assistant/message","seq":3,"time":1798038469746,"data":{"message":{"role":"assistant","content":[{"type":"reasoning","text":"thinking hard"},{"type":"tool-call","id":"call_1","name":"read","arguments":"{\"file_path\":\"note.txt\"}"}]},"usage":{"inputTokens":100,"outputTokens":20,"cacheReadTokens":5,"cacheWriteTokens":0}}}"#,
            r#"{"type":"tool/call","seq":4,"time":1798038469752,"data":{"callId":"call_1","name":"read","arguments":"{\"file_path\":\"note.txt\"}"}}"#,
            r#"{"type":"tool/result","seq":5,"time":1798038469806,"data":{"message":{"toolCallId":"call_1","content":[{"type":"text","text":"The secret word is MANGO."}],"isError":false}}}"#,
            r#"{"type":"request/context","seq":6,"time":1798038469153,"data":{"provider":"deepseek-official","model":"deepseek-v4-flash","contextWindow":1000000}}"#,
            r#"{"type":"assistant/message","seq":7,"time":1798038470348,"data":{"message":{"role":"assistant","content":[{"type":"reasoning","text":""},{"type":"text","text":"MANGO"}]},"usage":{"inputTokens":248,"outputTokens":3,"cacheReadTokens":8320,"cacheWriteTokens":0,"totalTokens":8571}}}"#,
        ]
        .join("\n");
        let items = replay_transcript(&lines).1;
        assert_eq!(items.len(), 4, "{items:#?}");
        assert!(matches!(&items[0], Item::User { text, .. } if text == "Read note.txt"));
        assert!(matches!(&items[1], Item::Thinking { text, .. } if text == "thinking hard"));
        assert!(
            matches!(&items[2], Item::Tool { tool, .. } if tool.tool_use_id == "call_1" && tool.name == "Read" && tool.status == ToolStatus::Done)
        );
        assert!(matches!(&items[3], Item::Assistant { text, .. } if text == "MANGO"));
        if let Item::Tool { tool, .. } = &items[2] {
            assert_eq!(tool.result.as_deref(), Some("The secret word is MANGO."));
            assert_eq!(tool.input["file_path"], "note.txt");
        }
        let usage = transcript_usage(&lines);
        assert_eq!(usage.context_tokens, Some(8571));
        assert_eq!(usage.context_window, Some(1_000_000));
    }

    #[test]
    fn loads_compressed_history_and_skips_subagents() {
        let home = temp_home("load");
        let cwd = home.join("work");
        std::fs::create_dir_all(&cwd).unwrap();
        let transcript = [
            r#"{"type":"session","version":4,"id":"s1","cwd":"/x","delegationDepth":0}"#,
            r#"{"type":"user/message","seq":1,"time":1798038469141,"data":{"content":[{"type":"text","text":"hello"}],"source":{"kind":"user"}}}"#,
            r#"{"type":"assistant/message","seq":2,"time":1798038469142,"data":{"message":{"content":[{"type":"text","text":"hi"}]},"usage":{"totalTokens":42}}}"#,
        ]
        .join("\n");
        write_session_in(&home, &cwd, "s1", "session.v4.jsonl.zstd", &transcript);
        let history = load_session_history_in(&home, &cwd, "s1").unwrap();
        assert_eq!(history.items.len(), 2, "{:#?}", history.items);
        assert_eq!(history.usage.context_tokens, Some(42));
        let usage = load_session_usage_in(&home, &cwd, "s1").unwrap();
        assert_eq!(usage.context_tokens, Some(42));

        let subagent = [
            r#"{"type":"session","version":4,"id":"s2","cwd":"/x","origin":"subagent"}"#,
            r#"{"type":"user/message","seq":1,"time":1798038469141,"data":{"content":[{"type":"text","text":"sub"}],"source":{"kind":"user"}}}"#,
        ]
        .join("\n");
        write_session_in(&home, &cwd, "s2", "session.v4.jsonl", &subagent);
        assert!(load_session_history_in(&home, &cwd, "s2").is_none());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn rejects_path_traversal_session_ids() {
        let home = temp_home("traversal");
        let cwd = home.join("work");
        std::fs::create_dir_all(&cwd).unwrap();
        assert!(load_session_history_in(&home, &cwd, "../../etc").is_none());
        assert!(load_session_usage_in(&home, &cwd, "a/b").is_none());
        let _ = std::fs::remove_dir_all(&home);
    }
}
