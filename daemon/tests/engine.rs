//! Daemon-owned runtime integration tests: a turn keeps running without any
//! desktop client, and phone commands dispatch against the daemon directly.

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use peno_daemon::api::engine::EngineHandle;
use peno_daemon::local::{DesktopMessage, ServerMessage, read_endpoint, send_line};
use peno_protocol::app::{
    Command as PhoneCommand, PhoneFrame, View, WorkspaceIcon as WireWorkspaceIcon,
};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;

fn temp_dir(tag: &str) -> common::TestTemp {
    common::temp_dir(&format!("daemon-engine-{tag}"))
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures")
        .join(name)
}

// The engine and its background history readers share process-wide fixture paths.
async fn configure_fakes(home: &Path, log: &Path) -> tokio::sync::MutexGuard<'static, ()> {
    static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let guard = ENV.lock().await;
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fixture("fake-claude.py"));
        std::env::set_var("NSH_PI_BIN", fixture("fake-pi.py"));
        std::env::set_var("NSH_CODEX_BIN", fixture("fake-codex.py"));
        std::env::set_var("NSH_QODER_BIN", fixture("fake-qoder.py"));
        std::env::set_var("NSH_CODEBUDDY_BIN", fixture("fake-codebuddy.py"));
        std::env::set_var("NSH_COMMAND_CODE_BIN", fixture("fake-command-code.py"));
        std::env::set_var("NSH_FAKE_ACP_LOG", log);
        std::env::remove_var("NSH_FAKE_ACP_SET_MODEL_DELAY");
        std::env::set_var("NSH_PENO_HOME", home);
        std::env::set_var("DSH_HOME", home.join(".dsh"));
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", log);
        std::env::set_var("NSH_FAKE_CODEX_LOG", log);
        std::env::set_var("NSH_FAKE_PI_LOG", log);
        std::env::remove_var("NSH_FAKE_CLAUDE_FIRST_DELAY");
        std::env::remove_var("NSH_FAKE_CLAUDE_SLOW");
        std::env::remove_var("NSH_FAKE_CODEX_STEER_UNSUPPORTED");
        std::env::remove_var("NSH_FAKE_PI_STEER_UNSUPPORTED");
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
    let daemon = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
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
            let snapshot = snapshot.expect("first RPC carries snapshot");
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
    let engine = EngineHandle::spawn(dir.to_path_buf()).unwrap();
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
    let resumed_directory = engine.mobile_subscribe(1).await.unwrap();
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

    let subscription = engine.mobile_subscribe(1).await.unwrap();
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
    let desktop = engine.latest().await.unwrap();
    assert!(desktop.workspaces[1].collapsed);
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
    }) = engine.mobile_snapshot(1).await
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
async fn mobile_workspace_settings_update_and_remove() {
    let dir = temp_dir("workspace-settings");
    let _env = configure_fakes(&dir, &dir.join("fake.log")).await;
    let engine = EngineHandle::spawn(dir.to_path_buf()).unwrap();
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
    let first = desktop.workspaces[0].id;
    let second = desktop.workspaces[1].id;

    let renamed = engine
        .mobile_command(
            1,
            PhoneCommand::RenameWorkspace {
                workspace: first,
                name: Some("  Renamed  ".into()),
            },
        )
        .await
        .unwrap();
    let View::Workspaces {
        active, workspaces, ..
    } = renamed.view
    else {
        panic!("expected workspace directory");
    };
    assert_eq!(active, first);
    assert_eq!(workspaces[0].name, "Renamed");
    assert_eq!(workspaces[0].icon, None);

    let icon = engine
        .mobile_command(
            1,
            PhoneCommand::SetWorkspaceIcon {
                workspace: first,
                icon: Some("rocket".into()),
            },
        )
        .await
        .unwrap();
    let View::Workspaces { workspaces, .. } = icon.view else {
        panic!("expected workspace directory");
    };
    assert_eq!(
        workspaces[0].icon,
        Some(WireWorkspaceIcon::Builtin {
            id: "rocket".into()
        })
    );
    let desktop = engine.latest().await.unwrap();
    assert_eq!(desktop.workspaces[0].name.as_deref(), Some("Renamed"));
    assert_eq!(
        desktop.workspaces[0].icon.as_deref(),
        Some("builtin:rocket")
    );

    let invalid = engine
        .mobile_command(
            1,
            PhoneCommand::SetWorkspaceIcon {
                workspace: first,
                icon: Some("unknown".into()),
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        invalid.view,
        View::Error {
            reason: peno_protocol::app::Problem::Unavailable
        }
    ));

    let cleared = engine
        .mobile_command(
            1,
            PhoneCommand::SetWorkspaceIcon {
                workspace: first,
                icon: None,
            },
        )
        .await
        .unwrap();
    let View::Workspaces { workspaces, .. } = cleared.view else {
        panic!("expected workspace directory");
    };
    assert_eq!(workspaces[0].icon, None);

    // Phone image upload becomes a content-addressed 64x64 PNG thumbnail.
    use base64::Engine as _;
    use sha2::Digest as _;
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        4,
        2,
        image::Rgba([255, 0, 0, 255]),
    ))
    .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
    .unwrap();
    let meta = peno_protocol::app::AttachmentMeta {
        id: 77,
        name: "icon.png".into(),
        mime: "image/png".into(),
        size: png.len() as u64,
        sha256: sha2::Sha256::digest(&png)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    };
    engine
        .mobile_frame(
            1,
            PhoneFrame::AttachmentStart {
                meta: meta.clone(),
                total: 1,
            },
        )
        .await
        .unwrap()
        .unwrap();
    engine
        .mobile_frame(
            1,
            PhoneFrame::AttachmentChunk {
                id: meta.id,
                index: 0,
                total: 1,
                data: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&png),
            },
        )
        .await
        .unwrap()
        .unwrap();
    let uploaded = engine
        .mobile_command(
            1,
            PhoneCommand::SetWorkspaceIconImage {
                workspace: first,
                attachment: meta,
            },
        )
        .await
        .unwrap();
    let View::Workspaces { workspaces, .. } = uploaded.view else {
        panic!("expected workspace directory");
    };
    let Some(WireWorkspaceIcon::Image { hash }) = workspaces[0].icon.clone() else {
        panic!("expected image icon, got {:?}", workspaces[0].icon);
    };
    assert_eq!(hash.len(), 64);

    let no_git = engine
        .mobile_command(1, PhoneCommand::RefreshWorkspaceIcon { workspace: first })
        .await
        .unwrap();
    assert!(matches!(
        no_git.view,
        View::Error {
            reason: peno_protocol::app::Problem::Unavailable
        }
    ));

    let loaded = engine
        .mobile_command(
            1,
            PhoneCommand::LoadWorkspaceIcon {
                workspace: first,
                hash: hash.clone(),
            },
        )
        .await
        .unwrap();
    let View::WorkspaceIcon {
        workspace,
        hash: returned_hash,
        mime,
        data,
    } = loaded.view
    else {
        panic!("expected workspace icon data");
    };
    assert_eq!(workspace, first);
    assert_eq!(returned_hash, hash);
    assert_eq!(mime, "image/png");
    let thumb = base64::engine::general_purpose::STANDARD
        .decode(data)
        .unwrap();
    let thumb_hash: String = sha2::Sha256::digest(&thumb)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(thumb_hash, hash);
    let decoded = image::load_from_memory(&thumb).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (64, 64));

    let cleared = engine
        .mobile_command(
            1,
            PhoneCommand::SetWorkspaceIcon {
                workspace: first,
                icon: None,
            },
        )
        .await
        .unwrap();
    let View::Workspaces { workspaces, .. } = cleared.view else {
        panic!("expected workspace directory");
    };
    assert_eq!(workspaces[0].icon, None);

    let reset = engine
        .mobile_command(
            1,
            PhoneCommand::RenameWorkspace {
                workspace: first,
                name: Some("  ".into()),
            },
        )
        .await
        .unwrap();
    let View::Workspaces { workspaces, .. } = reset.view else {
        panic!("expected workspace directory");
    };
    assert_eq!(workspaces[0].name, "first");

    let removed = engine
        .mobile_command(1, PhoneCommand::RemoveWorkspace { workspace: second })
        .await
        .unwrap();
    let View::Workspaces { workspaces, .. } = removed.view else {
        panic!("expected workspace directory");
    };
    assert_eq!(workspaces.len(), 1);
    assert_eq!(workspaces[0].id, first);
    assert!(dir.join("second").is_dir());
    let desktop = engine.latest().await.unwrap();
    assert!(!desktop.workspaces.iter().any(|row| row.id == second));

    let missing = engine
        .mobile_command(1, PhoneCommand::RemoveWorkspace { workspace: 999 })
        .await
        .unwrap();
    assert!(matches!(
        missing.view,
        View::Error {
            reason: peno_protocol::app::Problem::Missing
        }
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn mobile_qoder_model_switch_reports_effort_and_multiplier() {
    let dir = temp_dir("mobile-qoder");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    let engine = EngineHandle::spawn(dir.to_path_buf()).unwrap();
    let reply = engine
        .call(
            "add_workspace".into(),
            json!({ "path": project.to_string_lossy() }),
        )
        .await
        .unwrap();
    let workspace_id = reply.snapshot.workspaces[0].id;
    reply.result.unwrap();

    let created = engine
        .mobile_command(
            1,
            PhoneCommand::New {
                agent: Some("qoder".into()),
                workspace: Some(workspace_id),
            },
        )
        .await
        .unwrap()
        .view;
    let session_id = match created {
        View::Conversation { session, .. } => session.id,
        other => panic!("expected conversation view, got {other:?}"),
    };

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let models = loop {
        if let Some(View::Conversation { controls, .. }) = engine.mobile_snapshot(1).await
            && controls
                .models
                .iter()
                .any(|model| model.id == "fake-qoder-two")
        {
            break controls.models;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "Qoder model catalog did not reach the phone"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let one = models.iter().find(|m| m.id == "fake-qoder-one").unwrap();
    let two = models.iter().find(|m| m.id == "fake-qoder-two").unwrap();
    assert_eq!(one.credit_multiplier.as_deref(), Some("0.30x"));
    assert_eq!(two.credit_multiplier.as_deref(), Some("1.50x"));

    engine
        .mobile_command(
            1,
            PhoneCommand::SetModel {
                session: session_id,
                id: "fake-qoder-two".into(),
                provider: None,
            },
        )
        .await
        .unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(View::Conversation { controls, .. }) = engine.mobile_snapshot(1).await
            && !controls.effort_options.is_empty()
        {
            let ids: Vec<_> = controls
                .effort_options
                .iter()
                .map(|option| option.id.as_str())
                .collect();
            assert_eq!(ids, ["low", "medium", "high"]);
            assert_eq!(
                controls
                    .model
                    .as_ref()
                    .unwrap()
                    .credit_multiplier
                    .as_deref(),
                Some("1.50x")
            );
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "Qoder reasoning effort options did not reach the phone"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn mobile_new_session_can_target_an_existing_workspace() {
    let dir = temp_dir("mobile-new-in-workspace");
    for name in ["first", "second"] {
        std::fs::create_dir_all(dir.join(name)).unwrap();
    }
    let _env = configure_fakes(&dir, &dir.join("fake.log")).await;
    let engine = EngineHandle::spawn(dir.to_path_buf()).unwrap();
    for name in ["first", "second"] {
        engine
            .call(
                "add_workspace".into(),
                json!({ "path": dir.join(name).to_string_lossy() }),
            )
            .await
            .unwrap()
            .result
            .unwrap();
    }
    let initial = engine.latest().await.unwrap();
    let first = initial.workspaces[0].id;
    let second = initial.workspaces[1].id;
    engine
        .call(
            "new_session_in_workspace".into(),
            json!({ "workspace": first }),
        )
        .await
        .unwrap()
        .result
        .unwrap();
    let desktop = engine.latest().await.unwrap();
    assert_eq!(desktop.active_workspace, Some(0));

    let directory = engine
        .mobile_command(1, PhoneCommand::Workspaces {})
        .await
        .unwrap();
    assert!(matches!(
        directory.view,
        View::Workspaces { active, .. } if active == first
    ));

    // Create directly in an empty second workspace without selecting it first.
    let created = engine
        .mobile_command(
            1,
            PhoneCommand::New {
                agent: Some("claude".into()),
                workspace: Some(second),
            },
        )
        .await
        .unwrap();
    let created_session = match created.view {
        View::Conversation { session, .. } => {
            assert_eq!(session.agent_id.as_deref(), Some("claude"));
            assert!(session.draft, "a new untouched session is a draft");
            session.id
        }
        other => panic!("expected conversation view, got {other:?}"),
    };

    // The phone link moved to the target workspace, while the desktop window did not.
    let directory = engine
        .mobile_command(1, PhoneCommand::Workspaces {})
        .await
        .unwrap();
    let View::Workspaces {
        active, workspaces, ..
    } = directory.view
    else {
        panic!("expected workspace directory");
    };
    assert_eq!(active, second);
    let first_group = workspaces.iter().find(|w| w.id == first).unwrap();
    let second_group = workspaces.iter().find(|w| w.id == second).unwrap();
    assert!(!first_group.sessions.iter().any(|s| s.id == created_session));
    assert!(
        second_group
            .sessions
            .iter()
            .any(|s| s.id == created_session)
    );
    assert_eq!(engine.latest().await.unwrap().active_workspace, Some(0));

    // Switching agent on an untouched draft replaces it in place and keeps draft=true.
    let switched = engine
        .mobile_command(
            1,
            PhoneCommand::New {
                agent: Some("pi".into()),
                workspace: Some(second),
            },
        )
        .await
        .unwrap();
    let switched_session = match switched.view {
        View::Conversation { session, .. } => {
            assert_eq!(session.agent_id.as_deref(), Some("pi"));
            assert!(session.draft);
            assert_ne!(session.id, created_session);
            session.id
        }
        other => panic!("expected conversation view, got {other:?}"),
    };
    let directory = engine
        .mobile_command(1, PhoneCommand::Workspaces {})
        .await
        .unwrap();
    let View::Workspaces { workspaces, .. } = directory.view else {
        panic!("expected workspace directory");
    };
    let second_group = workspaces.iter().find(|w| w.id == second).unwrap();
    assert!(
        second_group
            .sessions
            .iter()
            .any(|s| s.id == switched_session && s.draft)
    );
    assert!(
        !second_group
            .sessions
            .iter()
            .any(|s| s.id == created_session),
        "the replaced empty draft must not linger"
    );
    let created_session = switched_session;

    // A missing target returns `missing` and leaves the open session and link selection intact.
    engine
        .mobile_command(
            1,
            PhoneCommand::Open {
                session: created_session,
            },
        )
        .await
        .unwrap();
    let missing = engine
        .mobile_command(
            1,
            PhoneCommand::New {
                agent: Some("claude".into()),
                workspace: Some(999_999),
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        missing.view,
        View::Error {
            reason: peno_protocol::app::Problem::Missing
        }
    ));

    // A failed target leaves the link's currently open session untouched.
    assert!(matches!(
        engine.mobile_snapshot(1).await,
        Some(View::Conversation { session, .. }) if session.id == created_session
    ));

    // Omitted workspace still creates in the link's selected workspace (now `second`).
    let _ = engine
        .mobile_command(1, PhoneCommand::Workspaces {})
        .await
        .unwrap();
    let defaulted = engine
        .mobile_command(
            1,
            PhoneCommand::New {
                agent: Some("claude".into()),
                workspace: None,
            },
        )
        .await
        .unwrap();
    let defaulted_session = match defaulted.view {
        View::Conversation { session, .. } => session.id,
        other => panic!("expected conversation view, got {other:?}"),
    };
    let directory = engine
        .mobile_command(1, PhoneCommand::Workspaces {})
        .await
        .unwrap();
    let View::Workspaces { workspaces, .. } = directory.view else {
        panic!("expected workspace directory");
    };
    let first_group = workspaces.iter().find(|w| w.id == first).unwrap();
    let second_group = workspaces.iter().find(|w| w.id == second).unwrap();
    assert!(
        second_group
            .sessions
            .iter()
            .any(|s| s.id == defaulted_session)
    );
    assert!(
        !first_group
            .sessions
            .iter()
            .any(|s| s.id == defaulted_session)
    );
    assert_eq!(engine.latest().await.unwrap().active_workspace, Some(0));
}

#[tokio::test]
async fn mobile_commands_dispatch_against_daemon_without_desktop() {
    let dir = temp_dir("mobile");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    let engine = EngineHandle::spawn(dir.to_path_buf()).unwrap();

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
        .mobile_command(
            1,
            PhoneCommand::New {
                agent: None,
                workspace: None,
            },
        )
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
    assert!(session.draft, "a new session starts as an untouched draft");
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
        }) = engine.mobile_snapshot(1).await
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
        let view = engine.mobile_snapshot(1).await;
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
    assert!(
        !row.draft,
        "sending the first message clears the draft flag"
    );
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
                workspace: None,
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
async fn mobile_queue_actions_edit_remove_promote_and_resume() {
    let dir = temp_dir("mobile-queue-actions");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_SLOW", "0.03");
    }
    let engine = EngineHandle::spawn(dir.to_path_buf()).unwrap();
    let added = engine
        .call(
            "add_workspace".into(),
            json!({ "path": project.to_string_lossy() }),
        )
        .await
        .unwrap();
    added.result.unwrap();
    let workspace_id = added.snapshot.workspaces[0].id;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let created = engine
        .mobile_command(
            1,
            PhoneCommand::New {
                agent: None,
                workspace: Some(workspace_id),
            },
        )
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
    assert!(capabilities.queue_actions);
    let session_id = session.id;

    let slow = "slow ".to_owned() + &"pad ".repeat(100);
    engine
        .mobile_command(
            1,
            PhoneCommand::Send {
                session: session_id,
                text: slow,
                picked_skill: None,
            },
        )
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(View::Conversation { session, .. }) = engine.mobile_snapshot(1).await
            && session.status == peno_protocol::app::Status::Running
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "slow turn did not enter running state"
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
    }

    let queued = engine
        .mobile_command(
            1,
            PhoneCommand::Send {
                session: session_id,
                text: "queued one".into(),
                picked_skill: None,
            },
        )
        .await
        .unwrap()
        .view;
    let View::Conversation { queued, .. } = queued else {
        panic!("expected conversation view");
    };
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].text, "queued one");
    let first_id = queued[0].id;
    let queued = engine
        .mobile_command(
            1,
            PhoneCommand::Send {
                session: session_id,
                text: "queued two".into(),
                picked_skill: None,
            },
        )
        .await
        .unwrap()
        .view;
    let View::Conversation { queued, .. } = queued else {
        panic!("expected conversation view");
    };
    assert_eq!(queued.len(), 2);
    let second_id = queued[1].id;

    let withdrawn = engine
        .mobile_command(
            1,
            PhoneCommand::WithdrawQueued {
                session: session_id,
                id: first_id,
            },
        )
        .await
        .unwrap()
        .view;
    assert!(matches!(
        withdrawn,
        View::QueuedDraft { session, id, text }
            if session == session_id && id == first_id && text == "queued one"
    ));
    let Some(View::Conversation { queued, .. }) = engine.mobile_snapshot(1).await else {
        panic!("expected conversation view");
    };
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].id, second_id);

    let removed = engine
        .mobile_command(
            1,
            PhoneCommand::RemoveQueued {
                session: session_id,
                id: second_id,
            },
        )
        .await
        .unwrap()
        .view;
    let View::Conversation { queued, .. } = removed else {
        panic!("expected conversation view");
    };
    assert!(queued.is_empty());
    let stale = engine
        .mobile_command(
            1,
            PhoneCommand::RemoveQueued {
                session: session_id,
                id: second_id,
            },
        )
        .await
        .unwrap()
        .view;
    assert!(matches!(
        stale,
        View::Error {
            reason: peno_protocol::app::Problem::Stale
        }
    ));

    let queued = engine
        .mobile_command(
            1,
            PhoneCommand::Send {
                session: session_id,
                text: "queued steer".into(),
                picked_skill: None,
            },
        )
        .await
        .unwrap()
        .view;
    let View::Conversation { queued, .. } = queued else {
        panic!("expected conversation view");
    };
    let steer_id = queued.last().unwrap().id;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(View::Conversation {
            can_steer: true,
            steering_id: None,
            steer_interrupts: true,
            ..
        }) = engine.mobile_snapshot(1).await
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "session did not become steerable"
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let promoted = engine
        .mobile_command(
            1,
            PhoneCommand::PromoteQueued {
                session: session_id,
                id: steer_id,
            },
        )
        .await
        .unwrap()
        .view;
    let View::Conversation { queued, .. } = promoted else {
        panic!("expected conversation view");
    };
    assert!(queued.iter().all(|item| item.id != steer_id));

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(View::Conversation { session, .. }) = engine.mobile_snapshot(1).await
            && session.status == peno_protocol::app::Status::Idle
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "steered turn did not settle"
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }

    let slow = "slow ".to_owned() + &"pad ".repeat(100);
    engine
        .mobile_command(
            1,
            PhoneCommand::Send {
                session: session_id,
                text: slow,
                picked_skill: None,
            },
        )
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(View::Conversation { session, .. }) = engine.mobile_snapshot(1).await
            && session.status == peno_protocol::app::Status::Running
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "second slow turn did not enter running state"
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let queued = engine
        .mobile_command(
            1,
            PhoneCommand::Send {
                session: session_id,
                text: "queued after stop".into(),
                picked_skill: None,
            },
        )
        .await
        .unwrap()
        .view;
    let View::Conversation { queued, .. } = queued else {
        panic!("expected conversation view");
    };
    assert_eq!(queued.len(), 1);
    engine
        .mobile_command(
            1,
            PhoneCommand::Stop {
                session: session_id,
            },
        )
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(View::Conversation {
            queue_paused,
            queued,
            ..
        }) = engine.mobile_snapshot(1).await
            && queue_paused
            && queued.len() == 1
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "stopping did not pause the queued prompt"
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let resumed = engine
        .mobile_command(
            1,
            PhoneCommand::ResumeQueue {
                session: session_id,
            },
        )
        .await
        .unwrap()
        .view;
    let View::Conversation { queue_paused, .. } = resumed else {
        panic!("expected conversation view");
    };
    assert!(!queue_paused);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(View::Conversation {
            messages, queued, ..
        }) = engine.mobile_snapshot(1).await
            && queued.is_empty()
            && messages.iter().any(|message| {
                matches!(
                    message,
                    peno_protocol::app::Message::Assistant { text, .. }
                        if text.contains("Received: queued after stop")
                )
            })
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "resumed queue did not send"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    drop(engine);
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
    let engine = EngineHandle::spawn(dir.to_path_buf()).unwrap();
    engine.mobile_subscribe(1).await.unwrap();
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
            let Some(View::Sessions { sessions, .. }) = engine.mobile_snapshot(1).await else {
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
        let engine = EngineHandle::spawn(dir.to_path_buf()).unwrap();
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
    let parsed: serde_json::Value = serde_json::from_str(&state).expect("state.json is valid JSON");
    assert_eq!(
        parsed["workspaces"][0]["sessions"][0]["title"], "Hello",
        "{state}"
    );
    assert!(
        parsed["workspaces"][0]["sessions"][0]["preview"]
            .as_str()
            .is_some_and(|preview| !preview.is_empty()),
        "finished turns persist a lightweight list preview: {state}"
    );

    let restarted = EngineHandle::spawn(dir.to_path_buf()).unwrap();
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
        let engine = EngineHandle::spawn(dir.to_path_buf()).unwrap();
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
    let restarted = EngineHandle::spawn(dir.to_path_buf()).unwrap();
    let snapshot = restarted.latest().await.unwrap();
    assert!(
        snapshot.workspaces.is_empty(),
        "removed workspaces stay removed after restart"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

async fn call(
    endpoint: &peno_daemon::local::Endpoint,
    method: &str,
    args: serde_json::Value,
) -> (
    serde_json::Value,
    peno_daemon::state::snapshot::StateSnapshot,
) {
    let (mut lines, mut writer) = connect(endpoint).await;
    send_line(
        &mut writer,
        &DesktopMessage::Call {
            id: 1,
            method: method.into(),
            args,
        },
    )
    .await
    .unwrap();
    loop {
        let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let ServerMessage::CallResult {
            id: 1,
            result,
            snapshot,
        } = serde_json::from_str(&line).unwrap()
        {
            return (
                result.unwrap_or(serde_json::Value::Null),
                snapshot.expect("first RPC carries snapshot"),
            );
        }
    }
}

async fn current_snapshot(
    endpoint: &peno_daemon::local::Endpoint,
) -> peno_daemon::state::snapshot::StateSnapshot {
    let (mut lines, mut writer) = connect(endpoint).await;
    send_line(&mut writer, &DesktopMessage::Subscribe)
        .await
        .unwrap();
    loop {
        let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let ServerMessage::State { snapshot } = serde_json::from_str(&line).unwrap() {
            return snapshot;
        }
    }
}

async fn wait_snapshot(
    endpoint: &peno_daemon::local::Endpoint,
    timeout: Duration,
    predicate: impl Fn(&peno_daemon::state::snapshot::StateSnapshot) -> bool,
) -> peno_daemon::state::snapshot::StateSnapshot {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let snapshot = current_snapshot(endpoint).await;
        if predicate(&snapshot) {
            return snapshot;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("snapshot condition not reached in {timeout:?}");
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

async fn open_session(
    endpoint: &peno_daemon::local::Endpoint,
    project: &Path,
    provider: Option<&str>,
) -> (u64, u64) {
    let (_, snapshot) = call(
        endpoint,
        "add_workspace",
        json!({ "path": project.to_string_lossy() }),
    )
    .await;
    let workspace_id = snapshot.workspaces[0].id;
    let session_id = snapshot.workspaces[0]
        .sessions
        .first()
        .copied()
        .unwrap_or_else(|| snapshot.sessions[0].id);
    call(
        endpoint,
        "select_in_workspace",
        json!({ "workspace": workspace_id, "session": session_id }),
    )
    .await;
    if let Some(provider) = provider {
        call(
            endpoint,
            "set_session_provider",
            json!({ "session": session_id, "provider": provider }),
        )
        .await;
    }
    (workspace_id, session_id)
}

#[tokio::test]
async fn queued_follow_ups_withdraw_remove_and_drain() {
    let dir = temp_dir("queue");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let _env = configure_fakes(&dir, &dir.join("fake.log")).await;
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_SLOW", "0.03");
    }
    let engine = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
    let endpoint = wait_endpoint(&dir).await;
    let (_, session_id) = open_session(&endpoint, &project, None).await;

    let slow = "slow ".to_owned() + &"pad ".repeat(30);
    let (result, _) = call(&endpoint, "send_composer", json!({ "draft": draft(&slow) })).await;
    assert_eq!(result["outcome"], "sent");

    let (result, snapshot) = call(
        &endpoint,
        "send_composer",
        json!({ "draft": draft("queued one") }),
    )
    .await;
    assert_eq!(result["outcome"], "queued");
    let first_id = result["id"].as_u64().unwrap();
    let session = snapshot
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .unwrap();
    assert_eq!(session.queue.len(), 1);
    assert_eq!(session.queue[0].text, "queued one");
    assert_eq!(session.queued, vec!["queued one".to_owned()]);

    let (result, snapshot) = call(
        &endpoint,
        "withdraw_queued",
        json!({ "session": session_id, "id": first_id }),
    )
    .await;
    assert_eq!(result["text"], "queued one");
    assert!(
        snapshot
            .sessions
            .iter()
            .find(|session| session.id == session_id)
            .unwrap()
            .queue
            .is_empty()
    );

    let (result, _) = call(
        &endpoint,
        "send_composer",
        json!({ "draft": draft("queued two") }),
    )
    .await;
    let second_id = result["id"].as_u64().unwrap();
    let (removed, _) = call(
        &endpoint,
        "remove_queued",
        json!({ "session": session_id, "id": second_id }),
    )
    .await;
    assert_eq!(removed, true);

    let (result, _) = call(
        &endpoint,
        "send_composer",
        json!({ "draft": draft("queued three") }),
    )
    .await;
    assert_eq!(result["outcome"], "queued");
    let snapshot = wait_snapshot(&endpoint, Duration::from_secs(8), |snapshot| {
        snapshot.sessions.iter().any(|session| {
            session.id == session_id
                && session.items.iter().any(|item| {
                    matches!(
                        &item.data,
                        peno_daemon::state::snapshot::TimelineItemData::Assistant { text, .. }
                            if text.contains("Received: queued three")
                    )
                })
        })
    })
    .await;
    let session = snapshot
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .unwrap();
    assert!(session.queue.is_empty());
    drop(engine);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn stop_pauses_queue_and_resume_sends_it() {
    let dir = temp_dir("queue-stop");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let _env = configure_fakes(&dir, &dir.join("fake.log")).await;
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_SLOW", "0.03");
    }
    let engine = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
    let endpoint = wait_endpoint(&dir).await;
    let (_, session_id) = open_session(&endpoint, &project, None).await;

    let slow = "slow ".to_owned() + &"pad ".repeat(40);
    call(&endpoint, "send_composer", json!({ "draft": draft(&slow) })).await;
    let (result, _) = call(
        &endpoint,
        "send_composer",
        json!({ "draft": draft("after stop") }),
    )
    .await;
    assert_eq!(result["outcome"], "queued");
    call(&endpoint, "stop_session", json!({ "session": session_id })).await;
    let snapshot = wait_snapshot(&endpoint, Duration::from_secs(5), |snapshot| {
        snapshot
            .sessions
            .iter()
            .find(|session| session.id == session_id)
            .is_some_and(|session| session.meta.status == peno_daemon::state::SessionStatus::Idle)
    })
    .await;
    let session = snapshot
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .unwrap();
    assert!(session.queue_paused);
    assert_eq!(session.queue.len(), 1);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let snapshot = current_snapshot(&endpoint).await;
    let session = snapshot
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .unwrap();
    assert!(
        !session.items.iter().any(|item| matches!(
            &item.data,
            peno_daemon::state::snapshot::TimelineItemData::Assistant { text, .. }
                if text.contains("Received: after stop")
        )),
        "paused queue must not auto-send"
    );

    let (resumed, _) = call(&endpoint, "resume_queue", json!({ "session": session_id })).await;
    assert_eq!(resumed, true);
    let snapshot = wait_snapshot(&endpoint, Duration::from_secs(8), |snapshot| {
        snapshot.sessions.iter().any(|session| {
            session.id == session_id
                && session.items.iter().any(|item| {
                    matches!(
                        &item.data,
                        peno_daemon::state::snapshot::TimelineItemData::Assistant { text, .. }
                            if text.contains("Received: after stop")
                    )
                })
        })
    })
    .await;
    let session = snapshot
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .unwrap();
    assert!(session.queue.is_empty());
    assert!(!session.queue_paused);
    drop(engine);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn claude_steer_injects_into_running_turn() {
    let dir = temp_dir("steer-claude");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_SLOW", "0.03");
    }
    let engine = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
    let endpoint = wait_endpoint(&dir).await;
    let (_, session_id) = open_session(&endpoint, &project, None).await;

    let slow = "slow ".to_owned() + &"pad ".repeat(50);
    call(&endpoint, "send_composer", json!({ "draft": draft(&slow) })).await;
    wait_snapshot(&endpoint, Duration::from_secs(3), |snapshot| {
        snapshot.sessions.iter().any(|session| {
            session.id == session_id
                && session.can_steer
                && session.meta.status == peno_daemon::state::SessionStatus::Running
        })
    })
    .await;
    let (result, snapshot) = call(
        &endpoint,
        "send_composer",
        json!({ "draft": draft("steer this"), "mode": "steer" }),
    )
    .await;
    assert_eq!(result["outcome"], "steered");
    let session = snapshot
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .unwrap();
    assert!(session.items.iter().any(|item| matches!(
        &item.data,
        peno_daemon::state::snapshot::TimelineItemData::User { text, .. } if text == "steer this"
    )));
    wait_snapshot(&endpoint, Duration::from_secs(10), |snapshot| {
        snapshot.sessions.iter().any(|session| {
            session.id == session_id
                && session.items.iter().any(|item| {
                    matches!(
                        &item.data,
                        peno_daemon::state::snapshot::TimelineItemData::Assistant { text, .. }
                            if text.contains("slow")
                    )
                })
                && session.meta.status == peno_daemon::state::SessionStatus::Idle
        })
    })
    .await;
    let log_text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        log_text.contains("priority_user") && log_text.contains("steer this"),
        "expected priority frame in log: {log_text}"
    );
    assert!(
        !log_text.contains("Received: steer this"),
        "steered message should not start a second turn"
    );
    drop(engine);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--model` of the process that served each prompt sent to the fake CLI.
/// Catalog probes never receive one, so they are not counted.
fn prompted_models(log: &Path) -> Vec<Option<String>> {
    let mut launched = None;
    let mut prompted = Vec::new();
    for entry in std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
    {
        if let Some(argv) = entry.get("argv").and_then(|argv| argv.as_array()) {
            launched = argv
                .iter()
                .position(|arg| arg == "--model")
                .and_then(|flag| argv.get(flag + 1)?.as_str().map(str::to_owned));
        } else if entry.get("user").is_some() {
            prompted.push(launched.clone());
        }
    }
    prompted
}

#[tokio::test]
async fn claude_keeps_the_session_model_across_restarts_and_rejected_switches() {
    let dir = temp_dir("model-claude");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    let engine = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
    let endpoint = wait_endpoint(&dir).await;
    let (_, session_id) = open_session(&endpoint, &project, None).await;
    let idle_with_replies = |replies: usize| {
        move |snapshot: &peno_daemon::state::snapshot::StateSnapshot| {
            snapshot.sessions.iter().any(|session| {
                session.id == session_id
                    && session.meta.status == peno_daemon::state::SessionStatus::Idle
                    && session
                        .items
                        .iter()
                        .filter(|item| {
                            matches!(
                                item.data,
                                peno_daemon::state::snapshot::TimelineItemData::Assistant { .. }
                            )
                        })
                        .count()
                        >= replies
            })
        }
    };
    let select = |id: &str| json!({ "session": session_id, "model": { "id": id, "name": id } });
    let selected = |snapshot: &peno_daemon::state::snapshot::StateSnapshot| {
        snapshot
            .sessions
            .iter()
            .find(|session| session.id == session_id)
            .and_then(|session| session.meta.model.as_ref().map(|model| model.id.clone()))
    };

    call(&endpoint, "set_session_model", select("sonnet")).await;
    call(&endpoint, "send_composer", json!({ "draft": draft("one") })).await;
    wait_snapshot(&endpoint, Duration::from_secs(10), idle_with_replies(1)).await;

    // A rejected live switch restores the model the process still runs.
    call(&endpoint, "set_session_model", select("rejected-model")).await;
    wait_snapshot(&endpoint, Duration::from_secs(5), |snapshot| {
        selected(snapshot).as_deref() == Some("sonnet")
    })
    .await;

    // Changing the effort replaces the process; it must keep the model.
    call(
        &endpoint,
        "set_session_effort",
        json!({ "session": session_id, "effort": "high" }),
    )
    .await;
    call(&endpoint, "send_composer", json!({ "draft": draft("two") })).await;
    wait_snapshot(&endpoint, Duration::from_secs(10), idle_with_replies(2)).await;

    assert_eq!(
        prompted_models(&log),
        vec![Some("sonnet".to_owned()), Some("sonnet".to_owned())]
    );

    // A restarted daemon resumes the saved session with the saved model.
    drop(engine);
    let _ = std::fs::remove_file(dir.join("endpoint.json"));
    let engine = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
    let endpoint = wait_endpoint(&dir).await;
    let restored = wait_snapshot(&endpoint, Duration::from_secs(5), |snapshot| {
        !snapshot.sessions.is_empty()
    })
    .await;
    let workspace_id = restored.workspaces[0].id;
    let session_id = restored.sessions[0].id;
    call(
        &endpoint,
        "select_in_workspace",
        json!({ "workspace": workspace_id, "session": session_id }),
    )
    .await;
    call(
        &endpoint,
        "send_composer",
        json!({ "draft": draft("three") }),
    )
    .await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while prompted_models(&log).len() < 3 && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    assert_eq!(prompted_models(&log), vec![Some("sonnet".to_owned()); 3]);
    drop(engine);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn command_code_waits_for_model_switch_before_sending_prompt() {
    let dir = temp_dir("command-code-settle");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    unsafe {
        std::env::set_var("NSH_FAKE_ACP_SET_MODEL_DELAY", "0.35");
    }
    let engine = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
    let endpoint = wait_endpoint(&dir).await;
    let (_, session_id) = open_session(&endpoint, &project, Some("commandcode")).await;

    // Queue a model change before the process starts: the handshake sends
    // session/set_model, and the first prompt must wait for its response.
    call(
        &endpoint,
        "set_session_model",
        json!({
            "session": session_id,
            "model": { "id": "fake-cc-one", "name": "fake-cc-one" }
        }),
    )
    .await;
    let (result, _) = call(
        &endpoint,
        "send_composer",
        json!({ "draft": draft("hello") }),
    )
    .await;
    assert_eq!(result["outcome"], "sent");

    wait_snapshot(&endpoint, Duration::from_secs(10), |snapshot| {
        snapshot.sessions.iter().any(|session| {
            session.id == session_id
                && session.meta.status == peno_daemon::state::SessionStatus::Idle
                && session.items.iter().any(|item| {
                    matches!(
                        &item.data,
                        peno_daemon::state::snapshot::TimelineItemData::Assistant { text, .. }
                            if text.contains("fake command code")
                    )
                })
        })
    })
    .await;
    let log_text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        log_text.contains("set_model_switching") && log_text.contains("set_model_settled"),
        "expected a slow model switch in log: {log_text}"
    );
    assert!(
        !log_text.contains("prompt_rejected_settling"),
        "prompt arrived before the model switch settled: {log_text}"
    );
    drop(engine);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn claude_promote_queued_steer_removes_queue_entry() {
    let dir = temp_dir("steer-claude-queued");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_SLOW", "0.03");
    }
    let engine = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
    let endpoint = wait_endpoint(&dir).await;
    let (_, session_id) = open_session(&endpoint, &project, None).await;

    let slow = "slow ".to_owned() + &"pad ".repeat(50);
    call(&endpoint, "send_composer", json!({ "draft": draft(&slow) })).await;
    wait_snapshot(&endpoint, Duration::from_secs(3), |snapshot| {
        snapshot.sessions.iter().any(|session| {
            session.id == session_id
                && session.can_steer
                && session.meta.status == peno_daemon::state::SessionStatus::Running
        })
    })
    .await;
    let (queued, _) = call(
        &endpoint,
        "send_composer",
        json!({ "draft": draft("queued steer"), "mode": "queue" }),
    )
    .await;
    assert_eq!(queued["outcome"], "queued");
    let queued_id = queued["id"].as_u64().unwrap();
    let (result, snapshot) = call(
        &endpoint,
        "promote_queued",
        json!({ "session": session_id, "id": queued_id }),
    )
    .await;
    assert_eq!(result["outcome"], "steered");
    let session = snapshot
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .unwrap();
    assert!(
        session.queue.iter().all(|item| item.id != queued_id),
        "promoted steer should leave the queue: {:?}",
        session.queue
    );
    wait_snapshot(&endpoint, Duration::from_secs(10), |snapshot| {
        snapshot.sessions.iter().any(|session| {
            session.id == session_id
                && session.meta.status == peno_daemon::state::SessionStatus::Idle
        })
    })
    .await;
    let log_text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        log_text.contains("priority_user") && log_text.contains("queued steer"),
        "expected priority frame in log: {log_text}"
    );
    assert!(
        !log_text.contains("Received: queued steer"),
        "promoted steer should not start a second turn: {log_text}"
    );
    drop(engine);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn codex_steer_ack_and_unsupported_fallback() {
    let dir = temp_dir("steer-codex");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    unsafe {
        std::env::set_var("NSH_FAKE_CODEX_STEER_UNSUPPORTED", "1");
    }
    let engine = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
    let endpoint = wait_endpoint(&dir).await;
    let (_, session_id) = open_session(&endpoint, &project, Some("codex")).await;

    let slow = "slow ".to_owned() + &"pad ".repeat(80);
    call(&endpoint, "send_composer", json!({ "draft": draft(&slow) })).await;
    wait_snapshot(&endpoint, Duration::from_secs(3), |snapshot| {
        snapshot.sessions.iter().any(|session| {
            session.id == session_id
                && session.can_steer
                && session.meta.status == peno_daemon::state::SessionStatus::Running
        })
    })
    .await;
    let (result, _) = call(
        &endpoint,
        "send_composer",
        json!({ "draft": draft("steer codex"), "mode": "steer" }),
    )
    .await;
    assert_eq!(result["outcome"], "steered");
    let snapshot = wait_snapshot(&endpoint, Duration::from_secs(5), |snapshot| {
        snapshot
            .sessions
            .iter()
            .find(|session| session.id == session_id)
            .is_some_and(|session| {
                session.queue.iter().any(|item| item.text == "steer codex") && !session.can_steer
            })
    })
    .await;
    let session = snapshot
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .unwrap();
    assert!(
        session.items.iter().any(|item| matches!(
            &item.data,
            peno_daemon::state::snapshot::TimelineItemData::Notice { .. }
        )),
        "fallback should show a notice"
    );
    let log_text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        log_text.contains("turn/steer"),
        "expected turn/steer in log"
    );
    drop(engine);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn codebuddy_steer_ack_and_fallbacks() {
    let dir = temp_dir("steer-codebuddy");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    let engine = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
    let endpoint = wait_endpoint(&dir).await;
    let (_, session_id) = open_session(&endpoint, &project, Some("codebuddy")).await;

    call(
        &endpoint,
        "send_composer",
        json!({ "draft": draft("slow") }),
    )
    .await;
    wait_snapshot(&endpoint, Duration::from_secs(3), |snapshot| {
        snapshot
            .sessions
            .iter()
            .any(|session| session.id == session_id && session.can_steer)
    })
    .await;

    // Accepted, refused (stays steerable), then a CLI without the method.
    for (text, queued, still_steerable) in [
        ("steer codebuddy", false, true),
        ("refuse this", true, true),
        ("unsupported build", true, false),
    ] {
        let (result, _) = call(
            &endpoint,
            "send_composer",
            json!({ "draft": draft(text), "mode": "steer" }),
        )
        .await;
        assert_eq!(result["outcome"], "steered", "{text}");
        wait_snapshot(&endpoint, Duration::from_secs(3), |snapshot| {
            snapshot.sessions.iter().any(|session| {
                let in_queue = session.queue.iter().any(|item| item.text == text);
                let in_timeline = session.items.iter().any(|item| {
                    matches!(
                        &item.data,
                        peno_daemon::state::snapshot::TimelineItemData::User { text: sent, .. }
                            if sent == text
                    )
                });
                session.id == session_id
                    && session.steering_id.is_none()
                    && session.can_steer == still_steerable
                    && in_queue == queued
                    && in_timeline != queued
            })
        })
        .await;
    }
    drop(engine);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn engine_flushes_pending_state_when_handle_drops() {
    let dir = temp_dir("shutdown-flush");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    {
        let engine = EngineHandle::spawn(dir.to_path_buf()).unwrap();
        engine
            .call(
                "add_workspace".into(),
                json!({ "path": project.to_string_lossy() }),
            )
            .await
            .unwrap();
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(text) = std::fs::read_to_string(dir.join("state.json")) {
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert!(
                value["workspaces"][0]["path"]
                    .as_str()
                    .is_some_and(|path| path.ends_with("project"))
            );
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("dropping the engine handle did not flush debounced state");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn engine_change_feed_wakes_remote_subscribers_after_mutations() {
    let dir = temp_dir("change-feed");
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    let engine = EngineHandle::spawn(dir.to_path_buf()).unwrap();
    let mut changes = engine.subscribe_changes();
    engine
        .call("set_sidebar_width".into(), json!({ "width": 333.0 }))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_millis(500), changes.changed())
        .await
        .expect("mutation should notify remote views")
        .unwrap();
    let revision = *changes.borrow_and_update();
    assert!(revision >= 1);
    drop(engine);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn model_switch_divider_shows_once_and_survives_a_restart() {
    use peno_daemon::state::snapshot::{StateSnapshot, TimelineItemData};

    let dir = temp_dir("model-divider");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let project = std::fs::canonicalize(&project).unwrap();
    let log = dir.join("fake.log");
    let _env = configure_fakes(&dir, &log).await;
    let home = std::env::var_os("HOME");
    unsafe { std::env::set_var("HOME", dir.path()) };
    let engine = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
    let endpoint = wait_endpoint(&dir).await;
    let (_, session_id) = open_session(&endpoint, &project, None).await;
    let timeline = |snapshot: &StateSnapshot| -> Vec<String> {
        snapshot
            .sessions
            .iter()
            .flat_map(|session| &session.items)
            .filter_map(|item| match &item.data {
                TimelineItemData::User { text, .. } => Some(text.clone()),
                TimelineItemData::ModelSwitch { from, to } => Some(format!("{from}>{to}")),
                _ => None,
            })
            .collect()
    };
    let idle_with = |expected: usize| {
        move |snapshot: &StateSnapshot| {
            timeline(snapshot).len() == expected
                && snapshot
                    .sessions
                    .iter()
                    .all(|session| session.meta.status == peno_daemon::state::SessionStatus::Idle)
        }
    };
    let select = |id: &str| json!({ "session": session_id, "model": { "id": id, "name": id } });

    // Choosing a model before the first message is not a switch.
    call(&endpoint, "set_session_model", select("sonnet")).await;
    call(&endpoint, "send_composer", json!({ "draft": draft("one") })).await;
    wait_snapshot(&endpoint, Duration::from_secs(10), idle_with(1)).await;

    // Switching away and back leaves no divider; several switches leave one.
    call(&endpoint, "set_session_model", select("opus")).await;
    call(&endpoint, "set_session_model", select("sonnet")).await;
    call(&endpoint, "send_composer", json!({ "draft": draft("two") })).await;
    wait_snapshot(&endpoint, Duration::from_secs(10), idle_with(2)).await;
    call(&endpoint, "set_session_model", select("haiku")).await;
    call(&endpoint, "set_session_model", select("opus")).await;
    call(
        &endpoint,
        "send_composer",
        json!({ "draft": draft("three") }),
    )
    .await;
    let live = wait_snapshot(&endpoint, Duration::from_secs(10), idle_with(4)).await;
    let expected = ["one", "two", "sonnet>opus", "three"];
    assert_eq!(timeline(&live), expected);

    // The transcript records no switches; the daemon puts the divider back.
    let transcript = peno_daemon::agent::claude::history::transcript_path(
        &project,
        "11111111-2222-4333-8444-555555555555",
    )
    .unwrap();
    std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    let lines: String = ["one", "two", "three"]
        .iter()
        .map(|text| {
            format!(
                "{}\n",
                json!({ "type": "user", "message": { "role": "user", "content": text } })
            )
        })
        .collect();
    std::fs::write(&transcript, lines).unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    drop(engine);
    let _ = std::fs::remove_file(dir.join("endpoint.json"));
    let engine = peno_daemon::local::spawn_background(dir.to_path_buf()).unwrap();
    let endpoint = wait_endpoint(&dir).await;
    let restored = wait_snapshot(&endpoint, Duration::from_secs(5), |snapshot| {
        !snapshot.sessions.is_empty()
    })
    .await;
    call(
        &endpoint,
        "select_in_workspace",
        json!({ "workspace": restored.workspaces[0].id, "session": restored.sessions[0].id }),
    )
    .await;
    let replayed = wait_snapshot(&endpoint, Duration::from_secs(10), idle_with(4)).await;
    assert_eq!(timeline(&replayed), expected);
    drop(engine);
    match home {
        Some(home) => unsafe { std::env::set_var("HOME", home) },
        None => unsafe { std::env::remove_var("HOME") },
    }
}
