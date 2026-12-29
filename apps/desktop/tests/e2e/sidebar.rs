//! Sidebar workspace/session rows, menus and search end-to-end tests.

use super::support::*;
use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::DragOptions;

#[test]
fn sidebar_width_can_be_dragged_clamped_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-sidebar-width-{}", std::process::id()));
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
    let width = |app: &Headless| {
        app.screen()
            .layout("id:sidebar")
            .unwrap()
            .expect("sidebar is laid out")
            .bounds
            .size
            .width
            .0
    };

    {
        let mut app = start();
        app.wait_for("id:sidebar-resize-handle").unwrap();
        assert!(
            (width(&app) - 244.0).abs() < 1.0,
            "initial width {}",
            width(&app)
        );

        app.drag(
            "id:sidebar-resize-handle",
            point(px(132.0), px(0.0)),
            DragOptions::default(),
        )
        .unwrap();
        assert!(
            (width(&app) - 376.0).abs() < 2.0,
            "widened width {}",
            width(&app)
        );

        app.drag(
            "id:sidebar-resize-handle",
            point(px(-500.0), px(0.0)),
            DragOptions::default(),
        )
        .unwrap();
        assert!(
            (width(&app) - 220.0).abs() < 1.0,
            "min width {}",
            width(&app)
        );

        app.drag(
            "id:sidebar-resize-handle",
            point(px(800.0), px(0.0)),
            DragOptions::default(),
        )
        .unwrap();
        assert!(
            (width(&app) - 520.0).abs() < 1.0,
            "max width {}",
            width(&app)
        );

        app.drag(
            "id:sidebar-resize-handle",
            point(px(-144.0), px(0.0)),
            DragOptions::default(),
        )
        .unwrap();
        assert!(
            (width(&app) - 376.0).abs() < 2.0,
            "final width {}",
            width(&app)
        );
    }
    let state = wait_for_state_where(&data_dir, "saved sidebar width", |state| {
        serde_json::from_str::<serde_json::Value>(state)
            .ok()
            .and_then(|value| value["sidebar_width"].as_f64())
            .is_some_and(|saved| (saved - 376.0).abs() < 2.0)
    });
    let parsed: serde_json::Value = serde_json::from_str(&state).expect("valid state json");
    let saved = parsed["sidebar_width"]
        .as_f64()
        .expect("sidebar_width saved");
    assert!((saved - 376.0).abs() < 2.0, "saved width {saved}: {state}");

    {
        let mut app = start();
        app.wait_for("id:sidebar-resize-handle").unwrap();
        assert!(
            (width(&app) - 376.0).abs() < 2.0,
            "restored width {}",
            width(&app)
        );
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn workspace_more_menu_renames_and_collapses() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-workspace-menu-{}", std::process::id()));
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

    // More opens the workspace dropdown with rename and settings actions.
    app.press("id:workspace-more-0").unwrap();
    app.wait_for("Rename").unwrap();
    app.wait_for("Workspace settings").unwrap();
    app.wait_for("Reveal in Finder").unwrap();
    app.press("Rename").unwrap();
    app.wait_for("Save").unwrap();
    app.clear("id:workspace-rename-input").unwrap();
    app.type_text("id:workspace-rename-input", "Demo Project")
        .unwrap();
    app.press("Save").unwrap();
    app.wait_for("Demo Project").unwrap();
    let state = wait_for_state_text(&data_dir, "\"name\": \"Demo Project\"");
    assert!(
        state.contains("\"name\": \"Demo Project\""),
        "name saved: {state}"
    );

    // The workspace row toggles its session list inline.
    app.press("id:workspace-toggle-0").unwrap();
    app.wait_for("Expand Demo Project").unwrap();
    app.press("id:workspace-toggle-0").unwrap();
    app.wait_for("Collapse Demo Project").unwrap();

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn sidebar_search_collapse_all_and_session_menu() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-sidebar-search-{}", std::process::id()));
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

    // Header collapse-all button folds every workspace and flips to expand-all.
    app.wait_for("Collapse all").unwrap();
    app.press("id:collapse-all-workspaces").unwrap();
    app.wait_for("Expand all").unwrap();
    app.wait_for("Expand project").unwrap();
    app.press("id:collapse-all-workspaces").unwrap();
    app.wait_for("Collapse all").unwrap();
    app.wait_for("Collapse project").unwrap();

    // Sidebar search filters workspaces/sessions and can be cleared.
    app.type_text("id:sidebar-search", "zzz-no-match").unwrap();
    app.wait_for("No matches").unwrap();
    app.press("id:sidebar-search-clear").unwrap();
    app.wait_for("Collapse project").unwrap();

    // The whole search card is a focus target, not just the native input.
    app.type_text(input_selector(), "draft").unwrap();
    app.press_at("id:sidebar-search-card", point(px(3.0), px(14.0)))
        .unwrap();
    app.press_key("z").unwrap();
    app.wait_for("No matches").unwrap();
    app.press("id:sidebar-search-clear").unwrap();
    app.wait_for("Collapse project").unwrap();

    // Session row More menu offers copy-ID (when saved) and delete.
    // Typing in the draft composer previews the seed title in the sidebar.
    app.answer_dialogs_myself();
    for decision in ["Cancel", "Delete"] {
        app.press("Session actions for Draft").unwrap();
        app.wait_for("Delete session").unwrap();
        app.press("Delete session").unwrap();
        let dialog = app
            .pending_dialog()
            .expect("confirm deleting the selected session");
        assert_eq!(dialog.title.as_deref(), Some("Delete session?"));
        assert!(
            dialog
                .message
                .as_deref()
                .unwrap_or_default()
                .contains("Draft")
        );
        app.answer_dialog(nsh_testing::DialogAnswer::Press(decision.into()))
            .unwrap();
    }
    app.wait_for("New Session").unwrap();
    app.wait_for_gone(
        "Session actions for Draft",
        std::time::Duration::from_secs(2),
    )
    .unwrap();

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn sidebar_right_click_opens_workspace_and_session_menus() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("sidebar-context-menu", Some(nsh_core::platform::Os::MacOs));

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    // An empty draft row stays out of the sidebar until something is typed.
    app.type_text(input_selector(), "draft").unwrap();
    app.wait_for("Session actions for Draft").unwrap();

    // Secondary click on the workspace row opens the workspace context menu.
    app.right_click("id:workspace-toggle-0").unwrap();
    app.wait_for("Workspace settings").unwrap();
    app.wait_for("Reveal in Finder").unwrap();
    app.press("Rename").unwrap();
    app.wait_for("id:workspace-rename-input").unwrap();
    app.clear("id:workspace-rename-input").unwrap();
    app.type_text("id:workspace-rename-input", "Context Project")
        .unwrap();
    app.press("Save").unwrap();
    app.wait_for("Context Project").unwrap();

    // Secondary click on the session row opens the session context menu.
    app.right_click("Session actions for Draft").unwrap();
    app.wait_for("Rename session").unwrap();
    app.wait_for("Delete session").unwrap();
    app.press("Rename session").unwrap();
    app.wait_for("id:session-rename-input-1").unwrap();
    app.clear("id:session-rename-input-1").unwrap();
    app.type_text("id:session-rename-input-1", "Context Chat")
        .unwrap();
    app.press("id:session-rename-save-1").unwrap();
    app.wait_for("Context Chat").unwrap();

    // The workspace context menu can start a new session directly; its draft
    // appears once typed into.
    app.right_click("id:workspace-toggle-0").unwrap();
    app.wait_for("New session").unwrap();
    app.press("id:workspace-menu-new-session-0").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "next").unwrap();
    app.wait_for("id:session-more-2").unwrap();
}

fn new_session_text_count(app: &Headless) -> usize {
    app.screen()
        .texts()
        .iter()
        .filter(|text| **text == "New Session")
        .count()
}

#[test]
fn new_session_reuses_one_draft_and_discards_empty_drafts() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("new-session-draft");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // Repeated new-session requests keep one hidden draft (header only).
    app.press("id:workspace-new-session-0").unwrap();
    app.press("id:workspace-new-session-0").unwrap();
    assert_eq!(
        new_session_text_count(&app),
        1,
        "repeated new session stacked draft rows: {:?}",
        app.screen().texts()
    );

    // Typing previews the seed title in the sidebar; clearing restores it.
    app.type_text(input_selector(), "fix login timeout")
        .unwrap();
    app.wait_for("Fix login timeout").unwrap();
    app.clear(input_selector()).unwrap();
    app.wait_for("New Session").unwrap();

    // Sending commits the draft into a regular session.
    app.type_text(input_selector(), "fix login timeout")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: fix login timeout").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    assert_eq!(
        new_session_text_count(&app),
        0,
        "draft title should be replaced after commit: {:?}",
        app.screen().texts()
    );

    // A fresh draft still replaces itself on repeated clicks.
    app.press("id:workspace-new-session-0").unwrap();
    app.wait_for("New Session").unwrap();
    app.press("id:workspace-new-session-0").unwrap();
    assert_eq!(
        new_session_text_count(&app),
        1,
        "repeated new session stacked after a commit: {:?}",
        app.screen().texts()
    );

    // A draft with unsent text survives switching away and is reused on return.
    app.type_text(input_selector(), "second draft notes")
        .unwrap();
    app.wait_for("Second draft notes").unwrap();
    app.press("Fix login timeout").unwrap();
    app.wait_for("Received: fix login timeout").unwrap();
    assert!(
        app.screen().texts().contains(&"Second draft notes"),
        "unsent draft should stay in the sidebar: {:?}",
        app.screen().texts()
    );
    app.press("id:workspace-new-session-0").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: second draft notes").unwrap();
    app.wait_for("Idle · $0.001").unwrap();

    // Leaving an empty draft discards it instead of keeping an empty row.
    app.press("id:workspace-new-session-0").unwrap();
    app.wait_for("New Session").unwrap();
    assert_eq!(new_session_text_count(&app), 1);
    app.press("Fix login timeout").unwrap();
    app.wait_for("Received: fix login timeout").unwrap();
    assert_eq!(
        new_session_text_count(&app),
        0,
        "empty draft should be discarded after leaving: {:?}",
        app.screen().texts()
    );
}

#[test]
fn draft_sessions_are_not_persisted_across_restarts() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-draft-persist-{}", std::process::id()));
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
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.type_text(input_selector(), "unsent draft").unwrap();
        app.wait_for("Unsent draft").unwrap();
        let state = wait_for_state_where(
            &data_dir,
            "workspace saved without draft session",
            |state| {
                serde_json::from_str::<serde_json::Value>(state)
                    .ok()
                    .is_some_and(|value| {
                        value["workspaces"].as_array().is_some_and(|workspaces| {
                            workspaces.len() == 1
                                && workspaces[0]["sessions"]
                                    .as_array()
                                    .is_some_and(Vec::is_empty)
                        })
                    })
            },
        );
        let parsed: serde_json::Value = serde_json::from_str(&state).expect("valid state json");
        assert!(
            parsed["workspaces"][0]["sessions"]
                .as_array()
                .is_some_and(Vec::is_empty),
            "draft session should not be persisted: {state}"
        );
    }
    peno_daemon::local::shutdown_blocking(&data_dir);
    {
        let mut app = start();
        app.wait_for("New Session").unwrap();
        assert!(
            app.screen().texts().iter().all(|t| *t != "Unsent draft"),
            "unsent draft content should not survive a restart: {:?}",
            app.screen().texts()
        );
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}
