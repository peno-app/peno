use super::*;

pub(super) fn data_dir() -> Option<PathBuf> {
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

pub(super) fn storage_dir() -> Option<PathBuf> {
    Some(data_dir()?.join("storage"))
}

pub(super) fn open_db(path: &Path) -> Option<Connection> {
    if !path.is_file() {
        return None;
    }
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()
}

pub(super) fn table_columns(conn: &Connection, table: &str) -> Option<HashSet<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})")).ok()?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1)).ok()?;
    Some(rows.flatten().collect())
}

pub(super) fn table_exists(conn: &Connection, table: &str) -> bool {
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

pub(super) fn session_exists(conn: &Connection, table: &str, session_id: &str) -> bool {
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

pub(super) fn same_directory(stored: &str, cwd: &Path) -> bool {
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

pub(super) fn ms(value: i64) -> Option<u64> {
    (value > 0).then_some(value as u64)
}

pub(super) fn time_value_ms(value: Option<&Value>) -> Option<u64> {
    value
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .map(|value| value as u64)
}

pub(super) fn row_directory_matches(directory: Option<String>, cwd: &Path) -> bool {
    directory
        .as_deref()
        .is_some_and(|dir| same_directory(dir, cwd))
}

/// Session rows from one SQLite session table: `(id, updated_ms)`.
pub(super) fn session_table_rows(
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

pub(super) fn db_session_rows(conn: &Connection, cwd: &Path) -> Vec<(String, i64)> {
    let v2 = session_table_rows(conn, "session_v2", cwd, None);
    let v2_ids: HashSet<String> = v2.iter().map(|(id, _)| id.clone()).collect();
    let v1 = session_table_rows(conn, "session", cwd, Some(&v2_ids));
    let mut rows = v2;
    rows.extend(v1);
    rows
}

pub(super) fn read_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub(super) fn json_files(dir: &Path) -> Vec<(String, PathBuf)> {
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
pub(super) fn legacy_session_rows(storage: &Path, cwd: &Path) -> Vec<(String, i64)> {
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

pub(super) fn describe_directory_candidates(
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

pub(super) fn merged_session_ids(rows: Vec<(String, i64)>) -> Vec<String> {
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

pub fn list_sessions_from(
    db_path: Option<&Path>,
    storage: Option<&Path>,
    cwd: &Path,
) -> Vec<String> {
    merged_session_ids(describe_directory_candidates(db_path, storage, cwd))
}

/// List session ids saved for this workspace, newest first.
pub fn list_sessions(cwd: &Path) -> Vec<String> {
    let db = database_path();
    let storage = storage_dir();
    list_sessions_from(db.as_deref(), storage.as_deref(), cwd)
}
