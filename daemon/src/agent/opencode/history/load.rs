use super::*;

pub(super) fn session_table_tokens(
    conn: &Connection,
    table: &str,
    session_id: &str,
) -> Option<u64> {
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

pub(super) fn session_parts_for(
    conn: &Connection,
    session_id: &str,
    message_id: &str,
) -> Vec<Value> {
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

pub(super) fn load_v2(conn: &Connection, session_id: &str) -> Option<SessionData> {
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

pub(super) fn message_part_rows(conn: &Connection, message_id: &str) -> Vec<Value> {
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

pub(super) fn load_v1(conn: &Connection, session_id: &str) -> Option<SessionData> {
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

pub(super) fn legacy_session_file(storage: &Path, session_id: &str) -> Option<PathBuf> {
    let projects = std::fs::read_dir(storage.join("session")).ok()?;
    for project in projects.flatten() {
        let candidate = project.path().join(format!("{session_id}.json"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub(super) fn legacy_parts(storage: &Path, message_stem: &str) -> Vec<Value> {
    let dir = storage.join("part").join(message_stem);
    json_files(&dir)
        .into_iter()
        .filter_map(|(_, path)| read_json(&path))
        .collect()
}

pub(super) fn load_legacy(storage: &Path, session_id: &str) -> Option<SessionData> {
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

pub(super) fn load_session_data_from(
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

pub(super) fn load_session_data(cwd: &Path, session_id: &str) -> Option<SessionData> {
    let _ = cwd;
    let db = database_path();
    let storage = storage_dir();
    load_session_data_from(db.as_deref(), storage.as_deref(), session_id)
}

pub(super) fn replay_from(data: SessionData) -> LoadedHistory {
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
