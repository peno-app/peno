//! Read OpenCode session history.
//!
//! OpenCode 1.x stores sessions in `$XDG_DATA_HOME/opencode/opencode.db`
//! (`~/.local/share/opencode` by default, `OPENCODE_DB` overrides the file)
//! with `session`/`message`/`part` tables; 2.x uses `session_v2` and
//! `session_message` (parts inline in 2.3, in `session_part` from 2.4).
//! Older installs kept JSON files under `storage/{session,message,part}`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::{Value, json};

use crate::agent::events::AgentEvent;
use crate::agent::opencode::tools;
use crate::agent::provider::{HistoryUsage, LoadedHistory};
use crate::agent::reducer;

type TimedEvent = (AgentEvent, Option<u64>);

struct SessionData {
    events: Vec<TimedEvent>,
    usage: HistoryUsage,
}

fn data_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("opencode"));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".local/share/opencode"))
}

pub fn database_path() -> Option<PathBuf> {
    if let Some(db) = std::env::var_os("OPENCODE_DB")
        && !db.is_empty()
    {
        return Some(PathBuf::from(db));
    }
    Some(data_dir()?.join("opencode.db"))
}

fn storage_dir() -> Option<PathBuf> {
    Some(data_dir()?.join("storage"))
}

fn open_db(path: &Path) -> Option<Connection> {
    if !path.is_file() {
        return None;
    }
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()
}

fn table_columns(conn: &Connection, table: &str) -> Option<HashSet<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})")).ok()?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1)).ok()?;
    Some(rows.flatten().collect())
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        params![table],
        |_| Ok(()),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

fn session_exists(conn: &Connection, table: &str, session_id: &str) -> bool {
    let Some(columns) = table_columns(conn, table) else {
        return false;
    };
    if !columns.contains("id") {
        return false;
    }
    conn.query_row(
        &format!("SELECT 1 FROM {table} WHERE id = ?1 LIMIT 1"),
        params![session_id],
        |_| Ok(()),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

fn same_directory(stored: &str, cwd: &Path) -> bool {
    let trim = |text: &str| text.trim_end_matches(['/', '\\']).to_owned();
    let stored_trim = trim(stored.trim());
    if stored_trim.is_empty() {
        return false;
    }
    let cwd_text = cwd.to_string_lossy();
    if stored_trim == trim(&cwd_text) {
        return true;
    }
    match (
        std::fs::canonicalize(&stored_trim),
        std::fs::canonicalize(cwd),
    ) {
        (Ok(stored), Ok(cwd)) => stored == cwd,
        _ => false,
    }
}

fn ms(value: i64) -> Option<u64> {
    (value > 0).then_some(value as u64)
}

fn time_value_ms(value: Option<&Value>) -> Option<u64> {
    value
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .map(|value| value as u64)
}

fn row_directory_matches(directory: Option<String>, cwd: &Path) -> bool {
    directory
        .as_deref()
        .is_some_and(|dir| same_directory(dir, cwd))
}

/// Session rows from one SQLite session table: `(id, updated_ms)`.
fn session_table_rows(
    conn: &Connection,
    table: &str,
    cwd: &Path,
    exclude: Option<&HashSet<String>>,
) -> Vec<(String, i64)> {
    if !table_exists(conn, table) {
        return Vec::new();
    }
    let Some(columns) = table_columns(conn, table) else {
        return Vec::new();
    };
    if !["id", "directory", "time_created", "time_updated"]
        .iter()
        .all(|column| columns.contains(*column))
    {
        return Vec::new();
    }
    let mut filters = String::new();
    if columns.contains("parent_id") {
        filters.push_str(" AND parent_id IS NULL");
    }
    if columns.contains("time_archived") {
        filters.push_str(" AND time_archived IS NULL");
    }
    let sql = format!(
        "SELECT id, directory, time_created, time_updated FROM {table} WHERE 1 = 1{filters}"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return Vec::new();
    };
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, i64>(2).unwrap_or(0),
            row.get::<_, i64>(3).unwrap_or(0),
        ))
    });
    let mut sessions = Vec::new();
    for row in rows.into_iter().flatten().flatten() {
        let (id, directory, created, updated) = row;
        if exclude.is_some_and(|ids| ids.contains(&id)) {
            continue;
        }
        if !row_directory_matches(directory, cwd) {
            continue;
        }
        let updated = if updated > 0 { updated } else { created };
        sessions.push((id, updated));
    }
    sessions.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    sessions
}

fn db_session_rows(conn: &Connection, cwd: &Path) -> Vec<(String, i64)> {
    let v2 = session_table_rows(conn, "session_v2", cwd, None);
    let v2_ids: HashSet<String> = v2.iter().map(|(id, _)| id.clone()).collect();
    let v1 = session_table_rows(conn, "session", cwd, Some(&v2_ids));
    let mut rows = v2;
    rows.extend(v1);
    rows
}

fn read_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn json_files(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                return None;
            }
            let name = path.file_name()?.to_str()?.to_owned();
            Some((name, path))
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

/// Legacy JSON session files under `storage/session/<project>/<id>.json`.
fn legacy_session_rows(storage: &Path, cwd: &Path) -> Vec<(String, i64)> {
    let sessions_dir = storage.join("session");
    let Ok(projects) = std::fs::read_dir(&sessions_dir) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for project in projects.flatten() {
        let project_dir = project.path();
        if !project_dir.is_dir() {
            continue;
        }
        for (name, path) in json_files(&project_dir) {
            let Some(record) = read_json(&path) else {
                continue;
            };
            if record
                .get("parentID")
                .or_else(|| record.get("parent_id"))
                .is_some_and(|value| !value.is_null())
            {
                continue;
            }
            let directory = record
                .get("directory")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !same_directory(directory, cwd) {
                continue;
            }
            let time = record.get("time");
            if time
                .and_then(|time| time.get("archived"))
                .is_some_and(|value| !value.is_null())
            {
                continue;
            }
            let id = record
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| name.trim_end_matches(".json").to_owned());
            let updated = time
                .and_then(|time| time.get("updated"))
                .and_then(Value::as_i64)
                .or_else(|| {
                    time.and_then(|time| time.get("created"))
                        .and_then(Value::as_i64)
                })
                .unwrap_or(0);
            rows.push((id, updated));
        }
    }
    rows
}

fn describe_directory_candidates(
    db_path: Option<&Path>,
    storage: Option<&Path>,
    cwd: &Path,
) -> Vec<(String, i64)> {
    let mut rows = Vec::new();
    if let Some(conn) = db_path.and_then(open_db) {
        rows.extend(db_session_rows(&conn, cwd));
    }
    if let Some(storage) = storage {
        rows.extend(legacy_session_rows(storage, cwd));
    }
    rows
}

fn merged_session_ids(rows: Vec<(String, i64)>) -> Vec<String> {
    let mut newest: BTreeMap<String, i64> = BTreeMap::new();
    for (id, updated) in rows {
        let entry = newest.entry(id).or_insert(updated);
        if updated > *entry {
            *entry = updated;
        }
    }
    let mut entries: Vec<(String, i64)> = newest.into_iter().collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    entries.into_iter().map(|(id, _)| id).collect()
}

fn list_sessions_from(db_path: Option<&Path>, storage: Option<&Path>, cwd: &Path) -> Vec<String> {
    merged_session_ids(describe_directory_candidates(db_path, storage, cwd))
}

/// List session ids saved for this workspace, newest first.
pub fn list_sessions(cwd: &Path) -> Vec<String> {
    let db = database_path();
    let storage = storage_dir();
    list_sessions_from(db.as_deref(), storage.as_deref(), cwd)
}

fn tokens_total(value: &Value) -> Option<u64> {
    let n = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
    let mut sum = n("input")
        .saturating_add(n("output"))
        .saturating_add(n("reasoning"))
        .saturating_add(n("inputTokens"))
        .saturating_add(n("outputTokens"))
        .saturating_add(n("cachedReadTokens"))
        .saturating_add(n("cachedWriteTokens"));
    if let Some(cache) = value.get("cache") {
        sum = sum
            .saturating_add(cache.get("read").and_then(Value::as_u64).unwrap_or(0))
            .saturating_add(cache.get("write").and_then(Value::as_u64).unwrap_or(0));
    }
    (sum > 0).then_some(sum)
}

fn is_synthetic(part: &Value) -> bool {
    part.get("synthetic").and_then(Value::as_bool) == Some(true)
}

fn user_text_from_parts(parts: &[Value]) -> String {
    parts
        .iter()
        .filter(|part| {
            part.get("type").and_then(Value::as_str) == Some("text") && !is_synthetic(part)
        })
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn state_output_text(state: &Value) -> String {
    match state.get("output") {
        Some(Value::String(text)) => return text.clone(),
        Some(Value::Null) | None => {}
        Some(other) => return other.to_string(),
    }
    let blocks = state
        .get("content")
        .or_else(|| state.get("output"))
        .and_then(Value::as_array);
    if let Some(blocks) = blocks {
        let text: Vec<&str> = blocks
            .iter()
            .filter_map(|block| {
                let kind = block.get("type").and_then(Value::as_str);
                if kind.is_none() || kind == Some("text") {
                    block.get("text").and_then(Value::as_str)
                } else {
                    None
                }
            })
            .collect();
        if !text.is_empty() {
            return text.join("\n");
        }
    }
    String::new()
}

fn error_output(error: Option<&Value>, fallback: String) -> String {
    match error {
        Some(Value::String(text)) if !text.trim().is_empty() => text.clone(),
        Some(Value::Null) | None => fallback,
        Some(other) => other.to_string(),
    }
}

fn append_parts(
    parts: &[Value],
    at_ms: Option<u64>,
    events: &mut Vec<TimedEvent>,
    usage_tokens: &mut Option<u64>,
    call_counter: &mut usize,
) {
    for part in parts {
        let Some(kind) = part.get("type").and_then(Value::as_str) else {
            continue;
        };
        match kind {
            "text" => {
                if is_synthetic(part) {
                    continue;
                }
                let text = part.get("text").and_then(Value::as_str).unwrap_or("");
                if !text.trim().is_empty() {
                    events.push((
                        AgentEvent::TextComplete {
                            key: None,
                            text: text.to_owned(),
                        },
                        at_ms,
                    ));
                }
            }
            "reasoning" => {
                let text = part.get("text").and_then(Value::as_str).unwrap_or("");
                if !text.trim().is_empty() {
                    events.push((
                        AgentEvent::ThinkingComplete {
                            key: None,
                            text: text.to_owned(),
                        },
                        at_ms,
                    ));
                }
            }
            "tool" => {
                let raw_name = part
                    .get("tool")
                    .or_else(|| part.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("tool");
                let name = tools::canonical_tool_name(raw_name)
                    .unwrap_or(raw_name)
                    .to_owned();
                let call_id = part
                    .get("callID")
                    .or_else(|| part.get("call_id"))
                    .or_else(|| part.get("id"))
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        *call_counter += 1;
                        format!("opencode-call-{}", *call_counter)
                    });
                let state = part.get("state").filter(|state| state.is_object());
                let input = state
                    .and_then(|state| state.get("input"))
                    .cloned()
                    .filter(|input| !input.is_null())
                    .unwrap_or_else(|| json!({}));
                let input = tools::normalize_tool_input(&name, input);
                events.push((
                    AgentEvent::ToolCall {
                        tool_use_id: call_id.clone(),
                        name,
                        input,
                    },
                    at_ms,
                ));
                let status = state
                    .and_then(|state| state.get("status"))
                    .and_then(Value::as_str);
                if let Some(state) = state {
                    match status {
                        Some("completed") => {
                            events.push((
                                AgentEvent::ToolResult {
                                    tool_use_id: call_id,
                                    content: state_output_text(state),
                                    images: Vec::new(),
                                    is_error: false,
                                },
                                at_ms,
                            ));
                        }
                        Some("error" | "failed") => {
                            let output = state_output_text(state);
                            events.push((
                                AgentEvent::ToolResult {
                                    tool_use_id: call_id,
                                    content: error_output(state.get("error"), output),
                                    images: Vec::new(),
                                    is_error: true,
                                },
                                at_ms,
                            ));
                        }
                        _ => {}
                    }
                } else if let Some(error) = part.get("error").filter(|value| !value.is_null()) {
                    events.push((
                        AgentEvent::ToolResult {
                            tool_use_id: call_id,
                            content: error_output(Some(error), String::new()),
                            images: Vec::new(),
                            is_error: true,
                        },
                        at_ms,
                    ));
                } else if let Some(output) = part
                    .get("output")
                    .filter(|value| !value.is_null() && value.as_str() != Some(""))
                {
                    events.push((
                        AgentEvent::ToolResult {
                            tool_use_id: call_id,
                            content: state_output_text(&json!({ "output": output })),
                            images: Vec::new(),
                            is_error: false,
                        },
                        at_ms,
                    ));
                }
            }
            "step-finish" | "step_finish" => {
                if let Some(tokens) = part
                    .get("tokens")
                    .or_else(|| part.get("usage"))
                    .and_then(tokens_total)
                {
                    *usage_tokens = Some(tokens);
                }
            }
            _ => {}
        }
    }
}

fn session_table_tokens(conn: &Connection, table: &str, session_id: &str) -> Option<u64> {
    let columns = table_columns(conn, table)?;
    let token_columns = [
        "tokens_input",
        "tokens_output",
        "tokens_reasoning",
        "tokens_cache_read",
        "tokens_cache_write",
    ];
    if !columns.contains("id") || !token_columns.iter().any(|column| columns.contains(*column)) {
        return None;
    }
    let select = token_columns
        .iter()
        .map(|column| {
            if columns.contains(*column) {
                (*column).to_owned()
            } else {
                "0".to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("SELECT {select} FROM {table} WHERE id = ?1 LIMIT 1");
    let sum = conn
        .query_row(&sql, params![session_id], |row| {
            let mut total = 0u64;
            for index in 0..token_columns.len() {
                total = total.saturating_add(row.get::<_, i64>(index).unwrap_or(0).max(0) as u64);
            }
            Ok(total)
        })
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0);
    (sum > 0).then_some(sum)
}

fn session_parts_for(conn: &Connection, session_id: &str, message_id: &str) -> Vec<Value> {
    if !table_exists(conn, "session_part") {
        return Vec::new();
    }
    let Some(columns) = table_columns(conn, "session_part") else {
        return Vec::new();
    };
    if !["message_id", "session_id", "data"]
        .iter()
        .all(|column| columns.contains(*column))
    {
        return Vec::new();
    }
    let order = if columns.contains("ordinal") {
        "ordinal ASC"
    } else {
        "rowid ASC"
    };
    let sql = format!(
        "SELECT data FROM session_part WHERE session_id = ?1 AND message_id = ?2 ORDER BY {order}"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map(params![session_id, message_id], |row| {
        row.get::<_, String>(0)
    }) else {
        return Vec::new();
    };
    rows.flatten()
        .filter_map(|data| serde_json::from_str::<Value>(&data).ok())
        .collect()
}

fn load_v2(conn: &Connection, session_id: &str) -> Option<SessionData> {
    if !table_exists(conn, "session_message") {
        return None;
    }
    let columns = table_columns(conn, "session_message")?;
    if !["id", "session_id", "type", "data", "time_created"]
        .iter()
        .all(|column| columns.contains(*column))
    {
        return None;
    }
    let order = if columns.contains("seq") {
        "time_created ASC, seq ASC"
    } else {
        "time_created ASC, rowid ASC"
    };
    let sql = format!(
        "SELECT id, type, time_created, data FROM session_message \
         WHERE session_id = ?1 AND type IN ('user', 'assistant') ORDER BY {order}"
    );
    let mut stmt = conn.prepare(&sql).ok()?;
    let rows = stmt
        .query_map(params![session_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2).unwrap_or(0),
                row.get::<_, String>(3)?,
            ))
        })
        .ok()?;
    let mut events = Vec::new();
    let mut usage_tokens = None;
    let mut call_counter = 0usize;
    for (message_id, kind, created, data_text) in rows.flatten() {
        let Ok(data) = serde_json::from_str::<Value>(&data_text) else {
            continue;
        };
        let at_ms = ms(created);
        if kind == "user" {
            let text = data
                .get("text")
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    let inline = data
                        .get("content")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    user_text_from_parts(inline)
                });
            if !text.trim().is_empty() {
                events.push((
                    AgentEvent::UserMessage {
                        text,
                        attachments: Vec::new(),
                    },
                    at_ms,
                ));
            }
            continue;
        }
        if let Some(tokens) = data
            .get("tokens")
            .or_else(|| data.get("usage"))
            .and_then(tokens_total)
        {
            usage_tokens = Some(tokens);
        }
        let mut parts = data
            .get("content")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if parts.is_empty() {
            parts = session_parts_for(conn, session_id, &message_id);
        }
        append_parts(
            &parts,
            at_ms,
            &mut events,
            &mut usage_tokens,
            &mut call_counter,
        );
    }
    let usage = HistoryUsage {
        context_tokens: usage_tokens
            .or_else(|| session_table_tokens(conn, "session_v2", session_id)),
        ..HistoryUsage::default()
    };
    Some(SessionData { events, usage })
}

fn message_part_rows(conn: &Connection, message_id: &str) -> Vec<Value> {
    if !table_exists(conn, "part") {
        return Vec::new();
    }
    let Some(columns) = table_columns(conn, "part") else {
        return Vec::new();
    };
    if !["message_id", "data"]
        .iter()
        .all(|column| columns.contains(*column))
    {
        return Vec::new();
    }
    let mut order = Vec::new();
    if columns.contains("time_created") {
        order.push("time_created ASC");
    }
    if columns.contains("id") {
        order.push("id ASC");
    }
    let order = if order.is_empty() {
        "rowid ASC".to_owned()
    } else {
        order.join(", ")
    };
    let sql = format!("SELECT data FROM part WHERE message_id = ?1 ORDER BY {order}");
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map(params![message_id], |row| row.get::<_, String>(0)) else {
        return Vec::new();
    };
    rows.flatten()
        .filter_map(|data| serde_json::from_str::<Value>(&data).ok())
        .collect()
}

fn load_v1(conn: &Connection, session_id: &str) -> Option<SessionData> {
    if !table_exists(conn, "message") {
        return None;
    }
    let columns = table_columns(conn, "message")?;
    if !["id", "session_id", "data"]
        .iter()
        .all(|column| columns.contains(*column))
    {
        return None;
    }
    let time_column = if columns.contains("time_created") {
        "time_created"
    } else {
        "0"
    };
    let sql = format!(
        "SELECT id, {time_column}, data FROM message WHERE session_id = ?1 \
         ORDER BY {time_column} ASC, id ASC"
    );
    let mut stmt = conn.prepare(&sql).ok()?;
    let rows = stmt
        .query_map(params![session_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1).unwrap_or(0),
                row.get::<_, String>(2)?,
            ))
        })
        .ok()?;
    let mut events = Vec::new();
    let mut usage_tokens = None;
    let mut call_counter = 0usize;
    for (message_id, created, data_text) in rows.flatten() {
        let Ok(data) = serde_json::from_str::<Value>(&data_text) else {
            continue;
        };
        let role = data.get("role").and_then(Value::as_str).unwrap_or("");
        let at_ms = time_value_ms(data.pointer("/time/created")).or_else(|| ms(created));
        let parts = message_part_rows(conn, &message_id);
        match role {
            "user" => {
                let text = user_text_from_parts(&parts);
                if !text.trim().is_empty() {
                    events.push((
                        AgentEvent::UserMessage {
                            text,
                            attachments: Vec::new(),
                        },
                        at_ms,
                    ));
                }
            }
            "assistant" => {
                if let Some(tokens) = data
                    .get("tokens")
                    .or_else(|| data.get("usage"))
                    .and_then(tokens_total)
                {
                    usage_tokens = Some(tokens);
                }
                append_parts(
                    &parts,
                    at_ms,
                    &mut events,
                    &mut usage_tokens,
                    &mut call_counter,
                );
            }
            _ => {}
        }
    }
    let usage = HistoryUsage {
        context_tokens: usage_tokens.or_else(|| session_table_tokens(conn, "session", session_id)),
        ..HistoryUsage::default()
    };
    Some(SessionData { events, usage })
}

fn legacy_session_file(storage: &Path, session_id: &str) -> Option<PathBuf> {
    let projects = std::fs::read_dir(storage.join("session")).ok()?;
    for project in projects.flatten() {
        let candidate = project.path().join(format!("{session_id}.json"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn legacy_parts(storage: &Path, message_stem: &str) -> Vec<Value> {
    let dir = storage.join("part").join(message_stem);
    json_files(&dir)
        .into_iter()
        .filter_map(|(_, path)| read_json(&path))
        .collect()
}

fn load_legacy(storage: &Path, session_id: &str) -> Option<SessionData> {
    legacy_session_file(storage, session_id)?;
    let message_dir = storage.join("message").join(session_id);
    let mut messages: Vec<(i64, String, Value)> = json_files(&message_dir)
        .into_iter()
        .filter_map(|(name, path)| {
            let record = read_json(&path)?;
            let created = record
                .pointer("/time/created")
                .and_then(Value::as_i64)
                .unwrap_or(i64::MAX);
            Some((created, name, record))
        })
        .collect();
    messages.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut events = Vec::new();
    let mut usage_tokens = None;
    let mut call_counter = 0usize;
    for (_, name, record) in messages {
        let role = record.get("role").and_then(Value::as_str).unwrap_or("");
        let at_ms = time_value_ms(record.pointer("/time/created"));
        let stem = name.trim_end_matches(".json");
        let parts = legacy_parts(storage, stem);
        match role {
            "user" => {
                let text = user_text_from_parts(&parts);
                if !text.trim().is_empty() {
                    events.push((
                        AgentEvent::UserMessage {
                            text,
                            attachments: Vec::new(),
                        },
                        at_ms,
                    ));
                }
            }
            "assistant" => {
                if let Some(tokens) = record
                    .get("tokens")
                    .or_else(|| record.get("usage"))
                    .and_then(tokens_total)
                {
                    usage_tokens = Some(tokens);
                }
                append_parts(
                    &parts,
                    at_ms,
                    &mut events,
                    &mut usage_tokens,
                    &mut call_counter,
                );
            }
            _ => {}
        }
    }
    let usage = HistoryUsage {
        context_tokens: usage_tokens,
        ..HistoryUsage::default()
    };
    Some(SessionData { events, usage })
}

fn load_session_data_from(
    db_path: Option<&Path>,
    storage: Option<&Path>,
    session_id: &str,
) -> Option<SessionData> {
    if let Some(conn) = db_path.and_then(open_db) {
        if session_exists(&conn, "session_v2", session_id)
            && let Some(data) = load_v2(&conn, session_id)
        {
            return Some(data);
        }
        if session_exists(&conn, "session", session_id)
            && let Some(data) = load_v1(&conn, session_id)
        {
            return Some(data);
        }
    }
    storage.and_then(|storage| load_legacy(storage, session_id))
}

fn load_session_data(cwd: &Path, session_id: &str) -> Option<SessionData> {
    let _ = cwd;
    let db = database_path();
    let storage = storage_dir();
    load_session_data_from(db.as_deref(), storage.as_deref(), session_id)
}

fn replay_from(data: SessionData) -> LoadedHistory {
    let (reducer, items) = reducer::replay_timed(data.events);
    LoadedHistory {
        reducer,
        items,
        usage: data.usage,
    }
}

pub fn load_session_history(cwd: &Path, session_id: &str) -> Option<LoadedHistory> {
    Some(replay_from(load_session_data(cwd, session_id)?))
}

pub fn load_session_usage(cwd: &Path, session_id: &str) -> Option<HistoryUsage> {
    Some(load_session_data(cwd, session_id)?.usage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::reducer::{Item, ToolStatus};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nsh-opencode-history-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn create_v1_db(path: &Path, cwd: &Path) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE session (
                id TEXT PRIMARY KEY, parent_id TEXT, directory TEXT NOT NULL,
                title TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL,
                time_archived INTEGER, tokens_input INTEGER DEFAULT 0 NOT NULL,
                tokens_output INTEGER DEFAULT 0 NOT NULL, tokens_reasoning INTEGER DEFAULT 0 NOT NULL,
                tokens_cache_read INTEGER DEFAULT 0 NOT NULL, tokens_cache_write INTEGER DEFAULT 0 NOT NULL
            );
            CREATE TABLE message (
                id TEXT PRIMARY KEY, session_id TEXT NOT NULL, time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL, data TEXT NOT NULL
            );
            CREATE TABLE part (
                id TEXT PRIMARY KEY, message_id TEXT NOT NULL, session_id TEXT NOT NULL,
                time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL
            );",
        )
        .unwrap();
        let cwd_text = cwd.to_string_lossy().into_owned();
        conn.execute(
            "INSERT INTO session (id, parent_id, directory, title, time_created, time_updated, time_archived)
             VALUES ('ses_main', NULL, ?1, 'Main', 100, 500, NULL)",
            params![cwd_text],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session (id, parent_id, directory, title, time_created, time_updated, time_archived)
             VALUES ('ses_archived', NULL, ?1, 'Archived', 200, 600, 700)",
            params![cwd_text],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session (id, parent_id, directory, title, time_created, time_updated, time_archived)
             VALUES ('ses_child', 'ses_main', ?1, 'Child', 300, 700, NULL)",
            params![cwd_text],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session (id, parent_id, directory, title, time_created, time_updated, time_archived)
             VALUES ('ses_other', NULL, '/elsewhere', 'Other', 400, 800, NULL)",
            params![],
        )
        .unwrap();
        let messages = [
            ("m1", 1000, r#"{"role":"user","time":{"created":1000}}"#),
            (
                "m2",
                2000,
                r#"{"role":"assistant","time":{"created":2000},"tokens":{"input":100,"output":20,"reasoning":5,"cache":{"read":50,"write":10}}}"#,
            ),
            ("m3", 3000, r#"{"role":"user","time":{"created":3000}}"#),
            (
                "m4",
                4000,
                r#"{"role":"assistant","time":{"created":4000},"tokens":{"input":120,"output":30,"cache":{"read":40,"write":0}}}"#,
            ),
        ];
        for (id, at, data) in messages {
            conn.execute(
                "INSERT INTO message (id, session_id, time_created, time_updated, data) VALUES (?1, 'ses_main', ?2, ?2, ?3)",
                params![id, at, data],
            )
            .unwrap();
        }
        let parts: [(&str, &str, u64, &str); 5] = [
            (
                "m1",
                "p1",
                1001,
                r#"{"type":"text","text":"Create note.txt"}"#,
            ),
            ("m2", "p2", 2001, r#"{"type":"reasoning","text":"let me"}"#),
            (
                "m2",
                "p3",
                2002,
                r#"{"type":"tool","tool":"write","callID":"call_1","state":{"status":"completed","input":{"filePath":"/x/note.txt","content":"x"},"output":"ok"}}"#,
            ),
            ("m2", "p4", 2003, r#"{"type":"text","text":"Done."}"#),
            ("m4", "p5", 4001, r#"{"type":"text","text":"Later."}"#),
        ];
        for (message_id, id, at, data) in parts {
            conn.execute(
                "INSERT INTO part (id, message_id, session_id, time_created, time_updated, data) VALUES (?1, ?2, 'ses_main', ?3, ?3, ?4)",
                params![id, message_id, at, data],
            )
            .unwrap();
        }
    }

    #[test]
    fn lists_v1_sessions_filtering_parent_archived_and_directory() {
        let dir = temp_dir("v1-list");
        let cwd = dir.join("project");
        std::fs::create_dir_all(&cwd).unwrap();
        let db = dir.join("opencode.db");
        create_v1_db(&db, &cwd);
        let sessions = list_sessions_from(Some(&db), None, &cwd);
        assert_eq!(sessions, vec!["ses_main".to_owned()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loads_v1_history_usage_and_tools() {
        let dir = temp_dir("v1-load");
        let cwd = dir.join("project");
        std::fs::create_dir_all(&cwd).unwrap();
        let db = dir.join("opencode.db");
        create_v1_db(&db, &cwd);
        let loaded = replay_from(load_session_data_from(Some(&db), None, "ses_main").unwrap());
        let items = loaded.items;
        assert_eq!(items.len(), 5, "{items:#?}");
        assert!(matches!(&items[0], Item::User { text, .. } if text == "Create note.txt"));
        assert!(matches!(&items[1], Item::Thinking { text, .. } if text == "let me"));
        assert!(matches!(
            &items[2],
            Item::Tool { tool, .. }
                if tool.name == "Write"
                    && tool.status == ToolStatus::Done
                    && tool.result.as_deref() == Some("ok")
                    && tool.input.get("file_path").and_then(Value::as_str) == Some("/x/note.txt")
        ));
        assert!(matches!(&items[3], Item::Assistant { text, .. } if text == "Done."));
        assert!(matches!(&items[4], Item::Assistant { text, .. } if text == "Later."));
        assert_eq!(loaded.usage.context_tokens, Some(190));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loads_v2_inline_and_session_part_history() {
        let dir = temp_dir("v2-load");
        let cwd = dir.join("project");
        std::fs::create_dir_all(&cwd).unwrap();
        let db = dir.join("opencode.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE session (id TEXT PRIMARY KEY, parent_id TEXT, directory TEXT,
                title TEXT, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL,
                time_archived INTEGER);
             CREATE TABLE session_v2 (id TEXT PRIMARY KEY, parent_id TEXT, directory TEXT,
                title TEXT, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL,
                time_archived INTEGER);
             CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL,
                type TEXT NOT NULL, seq INTEGER NOT NULL, time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL, data TEXT NOT NULL);
             CREATE TABLE session_part (message_id TEXT NOT NULL, session_id TEXT NOT NULL,
                ordinal INTEGER NOT NULL, data TEXT NOT NULL);",
        )
        .unwrap();
        let cwd_text = cwd.to_string_lossy().into_owned();
        conn.execute(
            "INSERT INTO session_v2 (id, directory, title, time_created, time_updated) VALUES ('ses_v2', ?1, 'V2', 10, 40)",
            params![cwd_text],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session (id, directory, title, time_created, time_updated) VALUES ('ses_v2', ?1, 'V1 copy', 10, 40)",
            params![cwd_text],
        )
        .unwrap();
        let messages = [
            (
                "u1",
                "user",
                1,
                10,
                r#"{"text":"What is in note.txt?"}"#.to_owned(),
            ),
            (
                "a1",
                "assistant",
                2,
                20,
                r#"{"content":[{"type":"reasoning","text":"Looking."},{"type":"text","text":"It says hi."}]}"#.to_owned(),
            ),
            (
                "a2",
                "assistant",
                3,
                30,
                r#"{"content":[]}"#.to_owned(),
            ),
        ];
        for (id, kind, seq, at, data) in messages {
            conn.execute(
                "INSERT INTO session_message VALUES (?1, 'ses_v2', ?2, ?3, ?4, ?4, ?5)",
                params![id, kind, seq, at, data],
            )
            .unwrap();
        }
        let parts = [
            (2, r#"{"type":"text","text":"Done in parts."}"#),
            (
                0,
                r#"{"type":"tool","id":"call_9","name":"read","state":{"status":"completed","input":{"filePath":"note.txt"},"content":[{"type":"text","text":"hello world"}]}}"#,
            ),
            (
                1,
                r#"{"type":"step-finish","tokens":{"input":70,"output":12,"cache":{"read":8,"write":0}}}"#,
            ),
        ];
        for (ordinal, data) in parts {
            conn.execute(
                "INSERT INTO session_part (message_id, session_id, ordinal, data) VALUES ('a2', 'ses_v2', ?1, ?2)",
                params![ordinal, data],
            )
            .unwrap();
        }
        drop(conn);
        let sessions = list_sessions_from(Some(&db), None, &cwd);
        assert_eq!(sessions, vec!["ses_v2".to_owned()], "v1 copy is deduped");
        let loaded = replay_from(load_session_data_from(Some(&db), None, "ses_v2").unwrap());
        let items = loaded.items;
        assert!(
            matches!(&items[0], Item::User { text, .. } if text == "What is in note.txt?"),
            "{items:#?}"
        );
        assert!(
            matches!(&items[1], Item::Thinking { text, .. } if text == "Looking."),
            "{items:#?}"
        );
        assert!(
            matches!(&items[2], Item::Assistant { text, .. } if text == "It says hi."),
            "{items:#?}"
        );
        assert!(
            matches!(
                &items[3],
                Item::Tool { tool, .. }
                    if tool.name == "Read"
                        && tool.status == ToolStatus::Done
                        && tool.result.as_deref() == Some("hello world")
            ),
            "{items:#?}"
        );
        assert!(
            matches!(&items[4], Item::Assistant { text, .. } if text == "Done in parts."),
            "{items:#?}"
        );
        assert_eq!(loaded.usage.context_tokens, Some(90));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loads_legacy_json_storage() {
        let dir = temp_dir("legacy");
        let cwd = dir.join("project");
        std::fs::create_dir_all(&cwd).unwrap();
        let storage = dir.join("storage");
        let project_dir = storage.join("session/proj");
        std::fs::create_dir_all(&project_dir).unwrap();
        let cwd_text = cwd.to_string_lossy();
        std::fs::write(
            project_dir.join("ses_legacy.json"),
            json!({
                "id": "ses_legacy",
                "directory": cwd_text,
                "title": "Legacy",
                "time": { "created": 1000, "updated": 5000 }
            })
            .to_string(),
        )
        .unwrap();
        let messages = storage.join("message/ses_legacy");
        std::fs::create_dir_all(&messages).unwrap();
        std::fs::write(
            messages.join("msg_1.json"),
            r#"{"role":"user","time":{"created":1000}}"#,
        )
        .unwrap();
        std::fs::write(
            messages.join("msg_2.json"),
            r#"{"role":"assistant","time":{"created":2000},"tokens":{"input":30,"output":5,"cache":{"read":5,"write":0}}}"#,
        )
        .unwrap();
        let parts = storage.join("part/msg_1");
        std::fs::create_dir_all(&parts).unwrap();
        std::fs::write(
            parts.join("prt_1.json"),
            r#"{"type":"text","text":"Hello legacy"}"#,
        )
        .unwrap();
        let parts = storage.join("part/msg_2");
        std::fs::create_dir_all(&parts).unwrap();
        std::fs::write(
            parts.join("prt_2.json"),
            r#"{"type":"tool","tool":"bash","callID":"call_legacy","state":{"status":"error","input":{"command":"ls"},"error":"boom"}}"#,
        )
        .unwrap();
        std::fs::write(
            parts.join("prt_3.json"),
            r#"{"type":"text","text":"Legacy done."}"#,
        )
        .unwrap();

        assert_eq!(
            list_sessions_from(None, Some(&storage), &cwd),
            vec!["ses_legacy".to_owned()]
        );
        let loaded =
            replay_from(load_session_data_from(None, Some(&storage), "ses_legacy").unwrap());
        let items = loaded.items;
        assert!(
            matches!(&items[0], Item::User { text, .. } if text == "Hello legacy"),
            "{items:#?}"
        );
        assert!(
            matches!(
                &items[1],
                Item::Tool { tool, .. }
                    if tool.name == "Bash" && tool.status == ToolStatus::Failed && tool.result.as_deref() == Some("boom")
            ),
            "{items:#?}"
        );
        assert!(
            matches!(&items[2], Item::Assistant { text, .. } if text == "Legacy done."),
            "{items:#?}"
        );
        assert_eq!(loaded.usage.context_tokens, Some(40));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
