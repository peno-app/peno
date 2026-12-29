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
