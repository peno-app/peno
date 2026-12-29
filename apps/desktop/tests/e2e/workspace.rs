//! Workspace icons, restored history and session switching end-to-end tests.

use super::support::*;
use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::DialogAnswer;

#[test]
fn can_open_another_folder_after_rescanning_agents_with_a_draft() -> Result<(), String> {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _) =
        start_app_direct("rescan-folder", Some(nsh_core::platform::Os::MacOs));
    app.wait_for("id:welcome-open-folder")?;
    app.press("id:welcome-open-folder")?;
    app.wait_for(input_selector())?;
    app.type_text(input_selector(), "keep this draft")?;
    app.press("id:settings-open")?;
    app.press("id:settings-nav-agents")?;
    app.press("id:agents-refresh")?;
    app.press("id:settings-close")?;
    app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))?;

    let second = project.join("second project");
    std::fs::create_dir(&second).unwrap();
    app.on_open_dialog(vec![second])?;
    app.press("id:sidebar-open-folder")?;
    app.wait_for("id:main-pane >> text:second project")?;
    app.wait_for("id:workspace-toggle-1")?;
    app.on_open_dialog(vec![project])?;
    app.press_key("cmd+o")?;
    app.wait_for("Workspace already open. Switched to it.")?;
    assert_eq!(
        app.screen().input_field_text(input_selector())?,
        Some("keep this draft")
    );
    Ok(())
}

#[test]
fn folder_picker_handles_cancel_and_rejected_paths_before_retry() -> Result<(), String> {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _) = start_app("folder-retry");
    app.wait_for("id:welcome-open-folder")?;
    app.on_open_dialog(vec![])?;
    app.press("id:welcome-open-folder")?;
    assert!(app.screen().matches("id:workspace-welcome")?);
    assert!(!app.screen().matches("id:workspace-drop-notice")?);

    app.on_open_dialog(vec![project.join("missing")])?;
    app.press("id:directory-open-folder")?;
    app.wait_for("Could not open folder.")?;
    assert!(app.screen().matches("id:workspace-welcome")?);
    app.on_open_dialog(vec![project])?;
    app.press("id:welcome-open-folder")?;
    app.wait_for(input_selector())?;
    assert!(!app.screen().matches("id:workspace-drop-notice")?);
    Ok(())
}

#[test]
fn workspace_builtin_icon_persists_across_restarts() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-workspace-icon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
        std::env::set_var("NSH_COMMAND_CODE_BIN", fake_command_code());
        std::env::set_var("NSH_OPENCODE_BIN", fake_opencode());
        std::env::set_var("NSH_DSH_BIN", fake_dsh());
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let start = || {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.clone());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };
    {
        let mut app = start();
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.press("id:workspace-more-0").unwrap();
        app.wait_for("Workspace settings").unwrap();
        app.press("Workspace settings").unwrap();
        app.wait_for("Workspace icon").unwrap();
        app.press("id:workspace-icon-option-rocket").unwrap();
        app.press("id:workspace-settings-close").unwrap();
        app.wait_for_gone(
            "id:workspace-icon-upload",
            std::time::Duration::from_secs(2),
        )
        .unwrap();
    }
    let state = wait_for_state_text(&data_dir, "\"icon\": \"builtin:rocket\"");
    assert!(state.contains("\"icon\": \"builtin:rocket\""), "{state}");

    {
        let mut app = start();
        app.wait_for("New Session").unwrap();
        app.press("id:workspace-more-0").unwrap();
        app.wait_for("Workspace settings").unwrap();
        app.press("Workspace settings").unwrap();
        app.wait_for("Workspace icon").unwrap();
        // A saved icon makes the picker offer Clear.
        app.wait_for("Clear").unwrap();
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn workspace_icon_uploads_a_local_image() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-peno-workspace-icon-upload-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let image = data_dir.join("icon.png");
    std::fs::write(
        &image,
        [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, b'I', b'D', b'A', b'T', 0x78,
            0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
            0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ],
    )
    .unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
        std::env::set_var("NSH_COMMAND_CODE_BIN", fake_command_code());
        std::env::set_var("NSH_OPENCODE_BIN", fake_opencode());
        std::env::set_var("NSH_DSH_BIN", fake_dsh());
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.clone());
    let mut app = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .expect("start headless app");
    app.on_open_dialog(vec![project]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.press("id:workspace-more-0").unwrap();
    app.wait_for("Workspace settings").unwrap();
    app.press("Workspace settings").unwrap();
    app.wait_for("Workspace icon").unwrap();
    app.on_open_dialog(vec![image]).unwrap();
    app.press("id:workspace-icon-upload").unwrap();
    app.wait_for("Clear").unwrap();
    app.press("id:workspace-settings-close").unwrap();
    app.wait_for_gone(
        "id:workspace-icon-upload",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    let copied = data_dir.join("workspace-icons/workspace-1.png");
    assert!(copied.is_file(), "uploaded icon copied: {copied:?}");
    let state = wait_for_state_text(&data_dir, "workspace-icons/workspace-1.png");
    assert!(
        state.contains("workspace-icons/workspace-1.png"),
        "icon path saved: {state}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn restored_history_loads_in_background() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-history-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let codex_home = data_dir.join("codex-home");
    let rollout_dir = codex_home.join("sessions/2026/01/01");
    std::fs::create_dir_all(&rollout_dir).unwrap();
    let session_id = "33333333-4444-4555-8666-777777777777";
    let cwd = project.to_string_lossy().to_string();
    let rollout = [
        format!(
            r#"{{"type":"session_meta","payload":{{"id":"{session_id}","cwd":{}}}}}"#,
            serde_json::to_string(&cwd).unwrap()
        ),
        r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"old question"}]}}"#.to_owned(),
        r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"old answer"}]}}"#.to_owned(),
        r#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":12000,"cached_input_tokens":4096,"output_tokens":0,"total_tokens":12000},"model_context_window":200000}}}"#.to_owned(),
    ]
    .join("\n");
    std::fs::write(
        rollout_dir.join(format!("rollout-2026-01-01T00-00-00-{session_id}.jsonl")),
        rollout,
    )
    .unwrap();
    let state = serde_json::json!({
        "workspaces": [{
            "path": project.to_string_lossy(),
            "sessions": [{"provider": "codex", "id": session_id}],
        }],
        "active_workspace": 0,
    });
    std::fs::write(
        data_dir.join("state.json"),
        serde_json::to_string_pretty(&state).unwrap(),
    )
    .unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
        std::env::set_var("NSH_COMMAND_CODE_BIN", fake_command_code());
        std::env::set_var("NSH_OPENCODE_BIN", fake_opencode());
        std::env::set_var("NSH_DSH_BIN", fake_dsh());
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::set_var("CODEX_HOME", &codex_home);
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
    }
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.clone());
    let mut app = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .expect("start headless app");
    app.wait_for("Old question").unwrap();
    app.wait_for("old answer").unwrap();
    assert!(!app.shows("id:history-loading"));
    assert!(!app.shows("id:new-session-intro"));
    // 12,000 / 200,000 context window -> 6% in the status strip.
    app.wait_for("6%").unwrap();
    assert!(
        app.screen().texts().contains(&"old question"),
        "restored user message: {:?}",
        app.screen().texts()
    );
    let saved = wait_for_state_text(&data_dir, "\"context_tokens\": 12000");
    assert!(
        saved.contains("\"context_tokens\": 12000") && saved.contains("\"context_window\": 200000"),
        "context usage saved: {saved}"
    );
    drop(app);
    peno_daemon::local::shutdown_blocking(&data_dir);

    // The persisted context usage restores even when the transcript has no
    // token_count event (older rollouts).
    let rollout_path = rollout_dir.join(format!("rollout-2026-01-01T00-00-00-{session_id}.jsonl"));
    let plain = [
        format!(
            r#"{{"type":"session_meta","payload":{{"id":"{session_id}","cwd":{}}}}}"#,
            serde_json::to_string(&cwd).unwrap()
        ),
        r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"old question"}]}}"#.to_owned(),
        r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"old answer"}]}}"#.to_owned(),
    ]
    .join("\n");
    std::fs::write(&rollout_path, plain).unwrap();
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.clone());
    let mut app = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .expect("restart headless app");
    app.wait_for("Old question").unwrap();
    app.wait_for("6%").unwrap();
    unsafe {
        std::env::remove_var("CODEX_HOME");
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn switching_sessions_opens_transcript_at_latest_without_animated_scroll() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-switch-scroll-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let codex_home = data_dir.join("codex-home");
    let rollout_dir = codex_home.join("sessions/2026/01/01");
    std::fs::create_dir_all(&rollout_dir).unwrap();
    let cwd = project.to_string_lossy().to_string();
    let sessions = [
        ("11111111-2222-4333-8444-555555555551", "alpha", "Alpha"),
        ("11111111-2222-4333-8444-555555555552", "beta", "Beta"),
    ];
    for (id, prefix, _title) in sessions {
        let mut lines = vec![format!(
            r#"{{"type":"session_meta","payload":{{"id":"{id}","cwd":{}}}}}"#,
            serde_json::to_string(&cwd).unwrap()
        )];
        for i in 0..40 {
            lines.push(format!(
                r#"{{"type":"response_item","payload":{{"type":"message","role":"user","content":[{{"type":"input_text","text":"{prefix} question {i}"}}]}}}}"#
            ));
            lines.push(format!(
                r#"{{"type":"response_item","payload":{{"type":"message","role":"assistant","content":[{{"type":"output_text","text":"{prefix} answer {i}"}}]}}}}"#
            ));
        }
        std::fs::write(
            rollout_dir.join(format!("rollout-2026-01-01T00-00-00-{id}.jsonl")),
            lines.join("\n"),
        )
        .unwrap();
    }
    let state = serde_json::json!({
        "workspaces": [{
            "path": project.to_string_lossy(),
            "sessions": [
                {"provider": "codex", "id": sessions[0].0, "title": sessions[0].2},
                {"provider": "codex", "id": sessions[1].0, "title": sessions[1].2},
            ],
        }],
        "active_workspace": 0,
    });
    std::fs::write(
        data_dir.join("state.json"),
        serde_json::to_string_pretty(&state).unwrap(),
    )
    .unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
        std::env::set_var("NSH_COMMAND_CODE_BIN", fake_command_code());
        std::env::set_var("NSH_OPENCODE_BIN", fake_opencode());
        std::env::set_var("NSH_DSH_BIN", fake_dsh());
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::set_var("CODEX_HOME", &codex_home);
    }
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.clone());
    let mut app = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .expect("start headless app");
    let animated_scroll = |app: &Headless| {
        app.screen().commands().iter().any(|(_, command)| {
            matches!(command, nsh_core::Command::ScrollTo { animated: true, .. })
        })
    };

    app.wait_for("alpha answer 39").unwrap();
    app.clear_commands();
    app.press("Beta").unwrap();
    app.wait_for("beta answer 39").unwrap();
    app.wait(std::time::Duration::from_millis(100)).unwrap();
    assert!(
        !animated_scroll(&app),
        "switching to another session animated its scroll: {:?}",
        app.screen().commands()
    );

    app.clear_commands();
    app.press("Alpha").unwrap();
    app.wait_for("alpha answer 39").unwrap();
    app.wait(std::time::Duration::from_millis(100)).unwrap();
    assert!(
        !animated_scroll(&app),
        "switching back animated the scroll: {:?}",
        app.screen().commands()
    );

    unsafe {
        std::env::remove_var("CODEX_HOME");
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn workspace_delete_confirms_removes_from_sidebar_and_keeps_folder() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-workspace-delete-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let alpha = data_dir.join("alpha");
    let beta = data_dir.join("beta");
    std::fs::create_dir_all(&alpha).unwrap();
    std::fs::create_dir_all(&beta).unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
        std::env::set_var("NSH_COMMAND_CODE_BIN", fake_command_code());
        std::env::set_var("NSH_OPENCODE_BIN", fake_opencode());
        std::env::set_var("NSH_DSH_BIN", fake_dsh());
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
    }
    let start = || {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.clone());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };
    {
        let mut app = start();
        app.on_open_dialog(vec![alpha.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.on_open_dialog(vec![beta.clone()]).unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("id:workspace-more-1").unwrap();

        // Deleting asks for confirmation first; Cancel keeps the workspace.
        app.answer_dialogs_myself();
        app.press("id:workspace-more-1").unwrap();
        app.wait_for("Delete workspace").unwrap();
        app.press("id:workspace-menu-delete-1").unwrap();
        let dialog = app.pending_dialog().expect("delete confirmation dialog");
        assert_eq!(dialog.title.as_deref(), Some("Delete workspace?"));
        let message = dialog.message.as_deref().unwrap_or_default();
        assert!(
            message.contains("beta"),
            "message names the workspace: {message}"
        );
        assert!(
            message.contains("not deleted"),
            "message explains the folder stays: {message}"
        );
        let buttons: Vec<&str> = dialog.buttons.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(buttons, ["Cancel", "Delete"]);
        app.answer_dialog(DialogAnswer::Press("Cancel".into()))
            .unwrap();
        app.wait_for("id:workspace-more-1").unwrap();
        let state = wait_for_state_text(&data_dir, "beta");
        assert!(
            state.contains("beta"),
            "cancel keeps the workspace: {state}"
        );

        // Confirm removes the workspace from the sidebar and switches to the
        // remaining one without touching the folder on disk.
        app.press("id:workspace-more-1").unwrap();
        app.wait_for("Delete workspace").unwrap();
        app.press("id:workspace-menu-delete-1").unwrap();
        let dialog = app.pending_dialog().expect("delete confirmation dialog");
        assert_eq!(dialog.title.as_deref(), Some("Delete workspace?"));
        app.answer_dialog(DialogAnswer::Press("Delete".into()))
            .unwrap();
        app.wait_for_gone("id:workspace-more-1", std::time::Duration::from_secs(3))
            .unwrap();
        assert!(beta.exists(), "beta folder stays on disk");
        app.wait_for("New Session").unwrap();
        let state = wait_for_state_where(&data_dir, "beta workspace removed", |state| {
            serde_json::from_str::<serde_json::Value>(state)
                .ok()
                .is_some_and(|value| {
                    value["workspaces"].as_array().is_some_and(|workspaces| {
                        workspaces.len() == 1
                            && workspaces[0]["path"]
                                .as_str()
                                .is_some_and(|path| path.contains("alpha"))
                    }) && value["active_workspace"] == 0
                })
        });
        let parsed: serde_json::Value = serde_json::from_str(&state).unwrap();
        let saved = parsed["workspaces"].as_array().unwrap();
        assert_eq!(saved.len(), 1, "{state}");
        assert!(
            state.contains("alpha") && !state.contains("beta"),
            "{state}"
        );
        assert_eq!(parsed["active_workspace"], 0, "{state}");
    }

    // The removed workspace stays gone after a restart.
    {
        let mut app = start();
        app.wait_for("alpha").unwrap();
        assert!(
            !app.screen()
                .texts()
                .iter()
                .any(|text| text.contains("beta")),
            "removed workspace restored: {:?}",
            app.screen().texts()
        );

        // Deleting the last workspace returns to the empty state.
        app.answer_dialogs_myself();
        app.press("id:workspace-more-0").unwrap();
        app.wait_for("Delete workspace").unwrap();
        app.press("id:workspace-menu-delete-0").unwrap();
        let dialog = app.pending_dialog().expect("delete confirmation dialog");
        assert!(
            dialog
                .message
                .as_deref()
                .unwrap_or_default()
                .contains("alpha")
        );
        app.answer_dialog(DialogAnswer::Press("Delete".into()))
            .unwrap();
        app.wait_for("id:workspace-welcome >> text:Open a workspace")
            .unwrap();
        assert!(app.screen().enabled("id:welcome-open-folder").unwrap());
        assert!(alpha.exists(), "alpha folder stays on disk");
        let state = wait_for_state_where(&data_dir, "all workspaces removed", |state| {
            serde_json::from_str::<serde_json::Value>(state)
                .ok()
                .is_some_and(|value| {
                    value["workspaces"].as_array().is_some_and(Vec::is_empty)
                        && value["active_workspace"].is_null()
                })
        });
        let parsed: serde_json::Value = serde_json::from_str(&state).unwrap();
        assert!(
            parsed["workspaces"].as_array().unwrap().is_empty(),
            "{state}"
        );
        assert!(parsed["active_workspace"].is_null(), "{state}");
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn workspace_settings_is_a_modal_dialog_that_closes_on_escape() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("workspace-settings-modal");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.press("id:workspace-more-0").unwrap();
    app.wait_for("Workspace settings").unwrap();
    app.press("Workspace settings").unwrap();
    app.wait_for("id:workspace-settings-dialog").unwrap();
    assert_eq!(
        app.screen().count("role:dialog[Workspace Settings]"),
        Ok(1),
        "workspace settings opens as a named modal dialog"
    );
    let body = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.test_id.as_deref() == Some("workspace-settings-body"))
        .expect("workspace settings body laid out");
    assert!(
        body.bounds.size.height.0 > 0.0,
        "workspace settings body is visible: {:?}",
        body.bounds
    );
    let upload = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.test_id.as_deref() == Some("workspace-icon-upload"))
        .expect("workspace icon upload button laid out");
    assert!(
        upload.bounds.origin.y.0 + upload.bounds.size.height.0
            <= body.bounds.origin.y.0 + body.bounds.size.height.0,
        "workspace settings content fits at the default window size: upload={:?}, body={:?}",
        upload.bounds,
        body.bounds
    );

    app.press_key("escape").unwrap();
    app.wait_for_gone(
        "id:workspace-settings-dialog",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.wait_for_gone(
        "id:workspace-icon-upload",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
}

#[test]
fn workspace_settings_renames_workspace_and_resets_when_empty() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("workspace-settings-rename");
    app.on_open_dialog(vec![project.clone()]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.press("id:workspace-more-0").unwrap();
    app.wait_for("Workspace settings").unwrap();
    app.press("Workspace settings").unwrap();
    app.wait_for("id:workspace-settings-name").unwrap();
    app.clear("id:workspace-settings-name").unwrap();
    app.type_text("id:workspace-settings-name", "Renamed Project")
        .unwrap();
    app.press("id:workspace-settings-close").unwrap();
    app.wait_for_gone(
        "id:workspace-settings-dialog",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.wait_for("Renamed Project").unwrap();

    // Enter inside the name field commits without closing the dialog.
    app.press("id:workspace-more-0").unwrap();
    app.wait_for("Workspace settings").unwrap();
    app.press("Workspace settings").unwrap();
    app.wait_for("id:workspace-settings-name").unwrap();
    app.clear("id:workspace-settings-name").unwrap();
    app.type_text("id:workspace-settings-name", "Enter Project")
        .unwrap();
    app.submit("id:workspace-settings-name").unwrap();
    app.wait_for("Enter Project").unwrap();
    app.wait_for("id:workspace-settings-dialog").unwrap();
    app.press("id:workspace-settings-close").unwrap();
    app.wait_for_gone(
        "id:workspace-settings-dialog",
        std::time::Duration::from_secs(2),
    )
    .unwrap();

    // Clearing the field resets the sidebar label to the folder name.
    app.press("id:workspace-more-0").unwrap();
    app.wait_for("Workspace settings").unwrap();
    app.press("Workspace settings").unwrap();
    app.wait_for("id:workspace-settings-name").unwrap();
    app.clear("id:workspace-settings-name").unwrap();
    app.press("id:workspace-settings-close").unwrap();
    app.wait_for_gone(
        "id:workspace-settings-dialog",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    let folder = project.file_name().unwrap().to_string_lossy().into_owned();
    app.wait_for(&folder).unwrap();
}
