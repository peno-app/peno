//! Daemon-owned runtime integration tests: a turn keeps running without any
//! desktop client, and phone commands dispatch against the daemon directly.

use std::path::{Path, PathBuf};
use std::time::Duration;

use peno_daemon::api::engine::EngineHandle;
use peno_daemon::local::{DesktopMessage, ServerMessage, read_endpoint, send_line};
use peno_protocol::app::{Command as PhoneCommand, View};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nsh-daemon-engine-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

// The engine and its background history readers share process-wide fixture paths.
async fn configure_fakes(home: &Path, log: &Path) -> tokio::sync::MutexGuard<'static, ()> {
    static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let guard = ENV.lock().await;
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fixture("fake-claude.py"));
        std::env::set_var("NSH_PI_BIN", fixture("fake-pi.py"));
        std::env::set_var("NSH_PENO_HOME", home);
        std::env::set_var("DSH_HOME", home.join(".dsh"));
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", log);
        std::env::remove_var("NSH_FAKE_CLAUDE_FIRST_DELAY");
        std::env::remove_var("NSH_FAKE_CLAUDE_SLOW");
    }
    guard
}

fn draft(text: &str) -> serde_json::Value {
    json!({
        "text": text,
        "caret": text.len(),
        "attachments": [],
        "picked_skill": null
    })
}

async fn connect(
    endpoint: &peno_daemon::local::Endpoint,
) -> (
    tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>,
    tokio::net::tcp::OwnedWriteHalf,
) {
    let stream = TcpStream::connect(("127.0.0.1", endpoint.port))
        .await
        .unwrap();
    let (reader, mut writer) = stream.into_split();
    send_line(
        &mut writer,
        &DesktopMessage::Hello {
            token: endpoint.token.clone(),
        },
    )
    .await
    .unwrap();
    let mut lines = BufReader::new(reader).lines();
    let line = tokio::time::timeout(Duration::from_secs(3), lines.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let welcome: ServerMessage = serde_json::from_str(&line).unwrap();
    assert!(matches!(welcome, ServerMessage::Welcome { .. }));
    (lines, writer)
}

async fn wait_endpoint(dir: &Path) -> peno_daemon::local::Endpoint {
    for _ in 0..100 {
        if let Some(endpoint) = read_endpoint(dir) {
            return endpoint;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("daemon endpoint not written");
}

#[tokio::test]
async fn daemon_keeps_working_after_local_clients_disconnect() {
    let dir = temp_dir("survive");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    let daemon = peno_daemon::local::spawn_background(dir.clone()).unwrap();
    let endpoint = wait_endpoint(&dir).await;

    let (mut lines, mut writer) = connect(&endpoint).await;
    send_line(&mut writer, &DesktopMessage::Subscribe)
        .await
        .unwrap();
    let mut initial = None;
    while initial.is_none() {
        let line = tokio::time::timeout(Duration::from_secs(3), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let ServerMessage::State { snapshot } = serde_json::from_str(&line).unwrap() {
            initial = Some(snapshot);
        }
    }

    send_line(
        &mut writer,
        &DesktopMessage::Call {
            id: 1,
            method: "add_workspace".into(),
            args: json!({ "path": project.to_string_lossy() }),
        },
    )
    .await
    .unwrap();
    let (workspace_id, session_id) = loop {
        let line = tokio::time::timeout(Duration::from_secs(3), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let message: ServerMessage = serde_json::from_str(&line).unwrap();
        if let ServerMessage::CallResult {
            id: 1, snapshot, ..
        } = message
        {
            break (
                snapshot.workspaces[0].id,
                snapshot.workspaces[0]
                    .sessions
                    .first()
                    .copied()
                    .unwrap_or_else(|| snapshot.sessions[0].id),
            );
        }
    };
    send_line(
        &mut writer,
        &DesktopMessage::Call {
            id: 2,
            method: "select_in_workspace".into(),
            args: json!({ "workspace": workspace_id, "session": session_id }),
        },
    )
    .await
    .unwrap();
    loop {
        let line = tokio::time::timeout(Duration::from_secs(3), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let ServerMessage::CallResult { id: 2, .. } =
            serde_json::from_str::<ServerMessage>(&line).unwrap()
        {
            break;
        }
    }
    send_line(
        &mut writer,
        &DesktopMessage::Call {
            id: 3,
            method: "send_composer".into(),
            args: json!({ "draft": draft("hello") }),
        },
    )
    .await
    .unwrap();
    loop {
        let line = tokio::time::timeout(Duration::from_secs(3), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let ServerMessage::CallResult { id: 3, .. } =
            serde_json::from_str::<ServerMessage>(&line).unwrap()
        {
            break;
        }
    }
    // Simulate the desktop UI quitting before the agent finishes.
    drop(lines);
    drop(writer);
    tokio::time::sleep(Duration::from_millis(1200)).await;

    let (mut lines, mut _writer) = connect(&endpoint).await;
    send_line(&mut _writer, &DesktopMessage::Subscribe)
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    let mut saw_reply = false;
    while tokio::time::Instant::now() < deadline {
        let Ok(Ok(Some(line))) =
            tokio::time::timeout(Duration::from_secs(2), lines.next_line()).await
        else {
            continue;
        };
        let Ok(ServerMessage::State { snapshot }) = serde_json::from_str::<ServerMessage>(&line)
        else {
            continue;
        };
        saw_reply = snapshot.sessions.iter().any(|session| {
            session.items.iter().any(|item| {
                matches!(
                    &item.data,
                    peno_daemon::state::snapshot::TimelineItemData::Assistant { text, .. }
                        if text.contains("Hello, I'm fake claude.")
                )
            })
        });
        if saw_reply {
            break;
        }
    }
    assert!(
        saw_reply,
        "the turn completed with no desktop client attached"
    );
    drop(daemon);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn workspace_directory_contains_all_session_pages_across_reconnects() {
    let dir = temp_dir("workspace-index");
    let _env = configure_fakes(&dir, &dir.join("fake.log")).await;
    let engine = EngineHandle::spawn(dir.clone()).unwrap();
    for name in ["first", "second"] {
        let path = dir.join(name);
        std::fs::create_dir_all(&path).unwrap();
        engine
            .call("add_workspace".into(), json!({ "path": path }))
            .await
            .unwrap()
            .result
            .unwrap();
    }
    let desktop = engine.latest().await.unwrap();
    let first = &desktop.workspaces[0];
    let second = &desktop.workspaces[1];
    let resumed_directory = engine.mobile_subscribe(1).await.unwrap().unwrap();
    assert!(matches!(resumed_directory, View::Workspaces { active, .. } if active == first.id));
    let available = engine
        .mobile_command(
            1,
            PhoneCommand::SelectWorkspace {
                workspace: second.id,
            },
        )
        .await
        .unwrap();
    assert!(matches!(available.view, View::Sessions { .. }));
    engine
        .call(
            "set_workspace_collapsed".into(),
            json!({"workspace": second.id, "collapsed": true}),
        )
        .await
        .unwrap()
        .result
        .unwrap();

    let subscription = engine.mobile_subscribe(1).await.unwrap().unwrap();
    let View::Workspaces {
        active, workspaces, ..
    } = subscription
    else {
        panic!("expected workspace directory");
    };
    assert_eq!(active, second.id);
    assert_eq!(workspaces.len(), 2);
    // Leaving the first workspace discards its empty draft; retain the empty group.
    assert_eq!(workspaces[0].id, first.id);
    assert_eq!(workspaces[0].sessions.len(), first.sessions.len());
    assert!(workspaces[1].collapsed);
    let session = workspaces[1].sessions[0].id;
    assert_eq!(session, second.sessions[0]);
    let empty = engine
        .mobile_command(
            1,
            PhoneCommand::SelectWorkspace {
                workspace: first.id,
            },
        )
        .await
        .unwrap();
    assert!(matches!(empty.view, View::Sessions { sessions, .. } if sessions.is_empty()));
    assert!(matches!(
        engine
            .mobile_command(1, PhoneCommand::Open { session })
            .await
            .unwrap()
            .view,
        View::Error {
            reason: peno_protocol::app::Problem::Missing
        }
    ));
    engine
        .call(
            "rename_session".into(),
            json!({
                "workspace": second.id, "session": session, "title": "Updated while folded"
            }),
        )
        .await
        .unwrap()
        .result
        .unwrap();
    let Some(View::Workspaces {
        workspaces, active, ..
    }) = engine.mobile_snapshot(1).await.unwrap()
    else {
        panic!("expected a live directory");
    };
    assert_eq!(active, first.id);
    assert_eq!(workspaces[1].sessions[0].title, "Updated while folded");
    assert!(engine.latest().await.unwrap().workspaces[1].collapsed);

    let selected = engine
        .mobile_command(
            1,
            PhoneCommand::SelectWorkspace {
                workspace: second.id,
            },
        )
        .await
        .unwrap();
    assert!(matches!(selected.view, View::Sessions { workspace, .. } if workspace == "second"));
    let opened = engine
        .mobile_command(1, PhoneCommand::Open { session })
        .await
        .unwrap();
    assert!(matches!(opened.view, View::Conversation { session: row, .. } if row.id == session));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn mobile_commands_dispatch_against_daemon_without_desktop() {
    let dir = temp_dir("mobile");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    let engine = EngineHandle::spawn(dir.clone()).unwrap();

    let reply = engine
        .call(
            "add_workspace".into(),
            json!({ "path": project.to_string_lossy() }),
        )
        .await
        .expect("engine reply");
    let workspace_id = reply.snapshot.workspaces[0].id;
    tokio::time::sleep(Duration::from_millis(50)).await;

    let workspaces = engine
        .mobile_command(1, PhoneCommand::Workspaces {})
        .await
        .unwrap()
        .view;
    let View::Workspaces {
        workspaces, active, ..
    } = workspaces
    else {
        panic!("expected workspaces view");
    };
    assert_eq!(active, workspace_id);
    assert_eq!(workspaces.len(), 1);

    let list = engine
        .mobile_command(
            1,
            PhoneCommand::SelectWorkspace {
                workspace: workspace_id,
            },
        )
        .await
        .unwrap()
        .view;
    let View::Sessions { sessions, .. } = list else {
        panic!("expected sessions view");
    };
    assert!(sessions.iter().any(|session| session.writable));

    let created = engine
        .mobile_command(1, PhoneCommand::New { agent: None })
        .await
        .unwrap()
        .view;
    let View::Conversation {
        session,
        capabilities,
        ..
    } = created
    else {
        panic!("expected conversation view");
    };
    assert!(capabilities.queue);
    // A desktop mode change must not revoke the phone's access or be reset on send.
    for mode in ["ask", "accept-edits", "auto", "full-access"] {
        engine
            .call(
                "set_session_permission_mode".into(),
                json!({ "session": session.id, "mode": mode }),
            )
            .await
            .unwrap()
            .result
            .unwrap();
        let Some(View::Conversation {
            session: row,
            controls,
            ..
        }) = engine.mobile_snapshot(1).await.unwrap()
        else {
            panic!("expected a conversation in {mode}");
        };
        assert_eq!(controls.permission_mode, mode);
        assert!(row.writable, "{mode}");
    }
    engine
        .mobile_command(
            1,
            PhoneCommand::Send {
                session: session.id,
                text: "hello from phone".into(),
                picked_skill: None,
            },
        )
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    let mut replies = String::new();
    while tokio::time::Instant::now() < deadline {
        let view = engine.mobile_snapshot(1).await.ok().flatten();
        if let Some(View::Conversation { messages, .. }) = view {
            replies = messages
                .iter()
                .filter_map(|message| match message {
                    peno_protocol::app::Message::Assistant { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("");
            if replies.contains("Hello, I'm fake claude.") {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        replies.contains("Hello, I'm fake claude."),
        "phone prompt streamed a reply: {replies}"
    );
    assert!(
        std::fs::read_to_string(&log)
            .unwrap()
            .contains("bypassPermissions")
    );
    let list = engine
        .mobile_command(1, PhoneCommand::List {})
        .await
        .unwrap();
    let View::Sessions {
        sessions,
        truncated,
        agents,
        ..
    } = list.view
    else {
        panic!("expected sessions view");
    };
    let row = sessions.iter().find(|row| row.id == session.id).unwrap();
    assert_eq!(row.last_message.as_deref(), Some("Hello, I'm fake claude."));
    assert!(row.writable);
    assert!(!truncated);

    // An unavailable agent still exposes history, but rejects stale phone sends.
    engine
        .call(
            "set_agent_enabled".into(),
            json!({ "provider": "claude", "enabled": false }),
        )
        .await
        .unwrap()
        .result
        .unwrap();
    let opened = engine
        .mobile_command(
            1,
            PhoneCommand::Open {
                session: session.id,
            },
        )
        .await
        .unwrap();
    assert!(
        matches!(opened.view, View::Conversation { session, messages, .. }
        if !session.writable && !messages.is_empty())
    );
    let rejected = engine
        .mobile_command(
            1,
            PhoneCommand::Send {
                session: session.id,
                text: "blocked".into(),
                picked_skill: None,
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        rejected.view,
        View::Error {
            reason: peno_protocol::app::Problem::ReadOnly
        }
    ));

    // Providers without an approval selector are also selectable on the phone.
    assert!(agents.iter().any(|a| a.id == "pi"));
    let created = engine
        .mobile_command(
            1,
            PhoneCommand::New {
                agent: Some("pi".into()),
            },
        )
        .await
        .unwrap();
    assert!(
        matches!(created.view, View::Conversation { session, controls, .. }
        if session.agent == "Pi" && session.writable && controls.permission_modes.is_empty())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn mobile_previews_unopened_history_without_populating_the_desktop_timeline() {
    let dir = temp_dir("mobile-preview");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let _env = configure_fakes(&dir, &dir.join("fake.log")).await;
    let bucket = peno_daemon::agent::dsh::history::encode_cwd_bucket(&project);
    let history = dir.join(".dsh/sessions").join(bucket).join("saved");
    std::fs::create_dir_all(&history).unwrap();
    std::fs::write(
        history.join("session.v4.jsonl"),
        [
            r#"{"type":"session","version":4,"id":"saved","delegationDepth":0}"#,
            r#"{"type":"user/message","seq":1,"data":{"content":[{"type":"text","text":"Question"}],"source":{"kind":"user"}}}"#,
            r#"{"type":"assistant/message","seq":2,"data":{"message":{"content":[{"type":"text","text":"Last\n  answer"}]}}}"#,
        ].join("\n"),
    ).unwrap();
    let state = json!({"workspaces": [{"path": project, "sessions": [
        {"id": "saved", "provider": "dsh"}
    ]}]});
    std::fs::write(dir.join("state.json"), state.to_string()).unwrap();
    let engine = EngineHandle::spawn(dir.clone()).unwrap();
    engine.mobile_subscribe(1).await.unwrap().unwrap();
    assert!(matches!(
        engine
            .mobile_command(1, PhoneCommand::List {})
            .await
            .unwrap()
            .view,
        View::Sessions { .. }
    ));
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let Some(View::Sessions { sessions, .. }) = engine.mobile_snapshot(1).await.unwrap()
            else {
                panic!("expected session list");
            };
            if let Some(preview) = &sessions[0].last_message {
                assert_eq!(preview, "Last answer");
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("preview from saved history");
    let snapshot = engine.latest().await.unwrap();
    assert!(snapshot.sessions[0].items.is_empty());
    assert!(!snapshot.sessions[0].history_loading);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn daemon_persists_sessions_and_restores_them_after_restart() {
    let dir = temp_dir("persist");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    {
        let engine = EngineHandle::spawn(dir.clone()).unwrap();
        let reply = engine
            .call(
                "add_workspace".into(),
                json!({ "path": project.to_string_lossy() }),
            )
            .await
            .unwrap();
        let workspace_id = reply.snapshot.workspaces[0].id;
        let session_id = reply.snapshot.workspaces[0]
            .sessions
            .first()
            .copied()
            .unwrap_or_else(|| reply.snapshot.sessions[0].id);
        engine
            .call(
                "select_in_workspace".into(),
                json!({ "workspace": workspace_id, "session": session_id }),
            )
            .await
            .unwrap();
        engine
            .call("send_composer".into(), json!({ "draft": draft("hello") }))
            .await
            .unwrap();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
        let mut done = false;
        while tokio::time::Instant::now() < deadline {
            let snapshot = engine.latest().await;
            if let Some(snapshot) = snapshot
                && snapshot.sessions.iter().any(|session| {
                    session.items.iter().any(|item| {
                        matches!(&item.data, peno_daemon::state::snapshot::TimelineItemData::Assistant { text, .. } if text.contains("Hello, I'm fake claude."))
                    })
                })
            {
                done = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        assert!(done, "first engine completed a turn");
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let state = std::fs::read_to_string(dir.join("state.json")).expect("state.json persisted");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");

    let restarted = EngineHandle::spawn(dir.clone()).unwrap();
    let snapshot = restarted.latest().await.expect("restarted snapshot");
    assert!(
        snapshot.workspaces.iter().any(|workspace| {
            workspace.path.ends_with("project") && !workspace.sessions.is_empty()
        }),
        "workspace and session restored"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn remove_workspace_drops_it_from_state_but_keeps_the_folder() {
    let dir = temp_dir("remove-workspace");
    let alpha = dir.join("alpha");
    let beta = dir.join("beta");
    let gamma = dir.join("gamma");
    for project in [&alpha, &beta, &gamma] {
        std::fs::create_dir_all(project).unwrap();
    }
    let _env = configure_fakes(&dir, &dir.join("fake.log")).await;
    {
        let engine = EngineHandle::spawn(dir.clone()).unwrap();
        for project in [&alpha, &beta, &gamma] {
            engine
                .call(
                    "add_workspace".into(),
                    json!({ "path": project.to_string_lossy() }),
                )
                .await
                .unwrap()
                .result
                .unwrap();
        }
        let snapshot = engine.latest().await.unwrap();
        assert_eq!(snapshot.workspaces.len(), 3);
        assert_eq!(snapshot.active_workspace, Some(2));
        let ids: Vec<u64> = snapshot.workspaces.iter().map(|w| w.id).collect();

        // Removing a workspace before the active one shifts the active index down.
        let reply = engine
            .call("remove_workspace".into(), json!({ "workspace": ids[0] }))
            .await
            .unwrap();
        reply.result.unwrap();
        let snapshot = reply.snapshot;
        assert_eq!(snapshot.workspaces.len(), 2);
        assert_eq!(snapshot.workspaces[0].id, ids[1]);
        assert_eq!(snapshot.workspaces[1].id, ids[2]);
        assert_eq!(snapshot.active_workspace, Some(1));
        assert!(alpha.exists(), "alpha folder stays on disk");

        // Removing the active workspace activates the remaining one, with a session.
        let reply = engine
            .call("remove_workspace".into(), json!({ "workspace": ids[2] }))
            .await
            .unwrap();
        reply.result.unwrap();
        let snapshot = reply.snapshot;
        assert_eq!(snapshot.workspaces.len(), 1);
        assert_eq!(snapshot.workspaces[0].id, ids[1]);
        assert_eq!(snapshot.active_workspace, Some(0));
        assert!(!snapshot.workspaces[0].sessions.is_empty());
        assert!(beta.exists(), "beta folder stays on disk");
        assert!(gamma.exists(), "gamma folder stays on disk");

        // Removing the last workspace leaves no active workspace.
        let reply = engine
            .call("remove_workspace".into(), json!({ "workspace": ids[1] }))
            .await
            .unwrap();
        reply.result.unwrap();
        let snapshot = reply.snapshot;
        assert!(snapshot.workspaces.is_empty());
        assert_eq!(snapshot.active_workspace, None);
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let state = std::fs::read_to_string(dir.join("state.json")).expect("state.json persisted");
    let parsed: serde_json::Value = serde_json::from_str(&state).unwrap();
    assert!(
        parsed["workspaces"].as_array().unwrap().is_empty(),
        "{state}"
    );
    assert!(parsed["active_workspace"].is_null(), "{state}");
    let restarted = EngineHandle::spawn(dir.clone()).unwrap();
    let snapshot = restarted.latest().await.unwrap();
    assert!(
        snapshot.workspaces.is_empty(),
        "removed workspaces stay removed after restart"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
