//! End-to-end (headless): open folder -> new session -> streaming reply -> permission
//! approval -> deny -> stop, plus the Pi provider flow. Root `tests/fixtures/fake-claude.py`
//! and `tests/fixtures/fake-pi.py` stand in for the real CLIs.

use nsh_core::prelude::*;
use nsh_testing::DialogAnswer;

mod automations;
mod bots;
mod composer;
mod message_rendering;
mod providers;
mod settings;
mod sidebar;
mod titles;
mod usage;
mod v2_layout;
mod voice;
mod workspace;
mod workspace_drop;

#[path = "../common/mobile_tsx_app.rs"]
mod mobile_tsx_app;
mod support;
#[path = "../common/tsx_app.rs"]
mod tsx_app;

use support::*;

#[test]
fn opens_folder_and_streams_a_reply() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("basic");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();

    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    let texts = app.screen().texts();
    assert!(texts.contains(&"hello"), "user message: {texts:?}");
    assert!(
        texts.iter().any(|t| t.contains("$0.001")),
        "turn footer: {texts:?}"
    );

    // First launch of the session: argv must not contain --resume.
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
    assert!(!first.contains("--resume"), "first launch argv: {first}");
    assert!(first.contains("--permission-prompt-tool"), "argv: {first}");
    assert!(
        first.contains("\"--permission-mode\"") && first.contains("\"auto\""),
        "default auto permission mode: {first}"
    );
}

#[test]
fn message_times_reveal_on_hover() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("message-times", Some(nsh_core::platform::Os::MacOs));

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();

    let texts = app.screen().texts();
    assert!(
        texts.iter().filter(|text| **text == "just now").count() >= 2,
        "user and assistant messages both carry a relative timestamp: {texts:?}"
    );
    app.wait_for("label:Copy message").unwrap();

    let effective_opacity = |app: &nsh_testing::Headless, selector: &str| {
        app.screen()
            .view_style(selector)
            .unwrap()
            .unwrap_or_else(|| panic!("{selector} is laid out"))
            .effective_opacity as f64
    };
    assert!(
        effective_opacity(&app, "id:message-time-1") <= 0.01,
        "user message time stays hidden until hover"
    );
    assert!(
        effective_opacity(&app, "id:message-time-2") <= 0.01,
        "assistant message time stays hidden until hover"
    );

    app.hover("id:message-1").unwrap();
    app.wait_until(
        "user message time revealed on hover",
        std::time::Duration::from_secs(2),
        |screen| {
            screen
                .view_style("id:message-time-1")
                .ok()
                .flatten()
                .is_some_and(|style| style.effective_opacity >= 0.99)
        },
    )
    .unwrap();
    let copy = app
        .screen()
        .layout("label:Copy message")
        .unwrap()
        .expect("user copy action is laid out")
        .bounds;
    let time = app
        .screen()
        .layout("id:message-time-1")
        .unwrap()
        .expect("user time is laid out")
        .bounds;
    assert!(
        time.origin.x.0 < copy.origin.x.0,
        "user footer time should sit left of copy: time={time:?} copy={copy:?}"
    );
    app.press("label:Copy message").unwrap();
    assert_eq!(app.screen().clipboard(), Some("hello"));
    assert!(
        effective_opacity(&app, "id:message-time-2") <= 0.01,
        "only the hovered message reveals its footer"
    );

    app.hover("id:message-time-1").unwrap();
    app.wait(std::time::Duration::from_millis(450)).unwrap();
    app.wait_for("id:message-time-tooltip-1").unwrap();
    let absolute = app
        .screen()
        .accessibility(Some("id:message-time-tooltip-1"))
        .unwrap()
        .expect("absolute time tooltip")
        .name;
    assert!(
        absolute.len() == 19
            && absolute
                .as_bytes()
                .iter()
                .enumerate()
                .all(|(index, byte)| match index {
                    4 | 7 => *byte == b'-',
                    10 => *byte == b' ',
                    13 | 16 => *byte == b':',
                    _ => byte.is_ascii_digit(),
                }),
        "tooltip shows an absolute local timestamp: {absolute:?}"
    );

    app.hover("id:message-2").unwrap();
    app.wait_until(
        "assistant message time revealed on hover",
        std::time::Duration::from_secs(2),
        |screen| {
            screen
                .view_style("id:message-time-2")
                .ok()
                .flatten()
                .is_some_and(|style| style.effective_opacity >= 0.99)
        },
    )
    .unwrap();
    app.wait_until(
        "user message time hidden after pointer leaves",
        std::time::Duration::from_secs(2),
        |screen| {
            screen
                .view_style("id:message-time-1")
                .ok()
                .flatten()
                .is_some_and(|style| style.effective_opacity <= 0.01)
        },
    )
    .unwrap();
}

#[test]
fn pending_assistant_indicator_shows_before_first_streamed_output() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("pending");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_FIRST_DELAY", "1.2");
    }
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();

    // A left-aligned waiting bubble appears immediately after sending.
    app.wait_for("id:assistant-pending").unwrap();
    app.wait_for("Waiting for Claude Code…").unwrap();

    // Once the first streamed block starts, the bubble gives way to the reply.
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for_gone("id:assistant-pending", std::time::Duration::from_secs(2))
        .unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|text| *text != "Waiting for Claude Code…"),
        "waiting bubble should be gone after the reply: {:?}",
        app.screen().texts()
    );
    unsafe {
        std::env::remove_var("NSH_FAKE_CLAUDE_FIRST_DELAY");
    }
}

#[test]
fn permission_allow_runs_tool_and_deny_cancels() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("permission");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // 1) Allow once. New sessions default to Auto; canceling the Full access
    //    confirmation keeps it, and switching to Ask makes the write prompt.
    app.wait_for("Permissions: Auto-review").unwrap();
    app.press("id:permission-select").unwrap();
    app.wait_for("Full access").unwrap();
    app.press("id:permission-option-full-access").unwrap();
    app.wait_for("Permissions: Auto-review").unwrap();
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.wait_for("Write").unwrap();
    app.press("Allow Once").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|t| *t != "Approval required"),
        "permission bar should be gone"
    );

    // 2) Deny: a new session in the same workspace remembers the Ask mode
    //    chosen above.
    app.press("id:workspace-new-session-0").unwrap();
    app.wait_for("New Session").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Okay, cancelled the write.").unwrap();
}

#[test]
fn stop_button_interrupts_a_running_turn() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("stop");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // While running, the stop button shows up; pressing it sends interrupt and ends the turn.
    app.type_text(input_selector(), "slow hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Stop").unwrap();
    app.press("Stop").unwrap();
    app.wait_for("Stopped").unwrap();
    app.wait_for("Send").unwrap();
}

#[test]
fn persists_workspace_and_resumes_with_resume_flag() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("data");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let log1 = temp_log("resume1");
    let log2 = temp_log("resume2");
    let _ = std::fs::remove_file(&log1);
    let _ = std::fs::remove_file(&log2);
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log1);
    }
    let start = |log: &std::path::Path| {
        unsafe {
            std::env::set_var("NSH_FAKE_CLAUDE_LOG", log);
        }
        let mut config = app_config();
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.to_path_buf());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };

    // First run: open the folder, send a message, wait for the turn to end.
    {
        let mut app = start(&log1);
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        open_session_picker(&mut app);
        app.wait_for("id:model-option-sonnet").unwrap();
        app.press("id:model-option-sonnet").unwrap();
        wait_for_picker(&mut app, "Model: Sonnet");
        open_session_picker(&mut app);
        choose_model_effort_by_click(&mut app, "sonnet", "high");
        wait_for_picker(&mut app, "Thinking: High");
        app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
        app.press("id:permission-select").unwrap();
        app.wait_for("Full access").unwrap();
        app.press("id:permission-option-full-access").unwrap();
        app.wait_for("Permissions: Full access").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();
    }
    let state = wait_for_state_text(&data_dir, "11111111-2222-4333-8444-555555555555");
    assert!(
        state.contains("11111111-2222-4333-8444-555555555555"),
        "{state}"
    );
    assert!(
        state.contains(project.to_string_lossy().as_ref()),
        "{state}"
    );
    assert!(state.contains("\"title\": \"Hello\""), "{state}");
    assert!(state.contains("\"title_source\": \"auto\""), "{state}");
    assert!(state.contains("\"title_stage\": \"seed\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    assert!(
        state.contains("\"permission_mode\": \"full-access\""),
        "{state}"
    );
    assert!(state.contains("\"name\": \"Sonnet\""), "{state}");

    // Second run: same data directory, workspace and session still there; next send uses --resume.
    {
        stop_daemon(&data_dir);
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        wait_for_picker(&mut app, "Model: Sonnet");
        wait_for_picker(&mut app, "Thinking: High");
        app.wait_for("Permissions: Full access").unwrap();
        assert!(
            !app.screen().texts().contains(&"Session 11111111"),
            "restored title should be the seeded one: {:?}",
            app.screen().texts()
        );
        app.type_text(input_selector(), "hello again").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();
    }
    // Background model probes share the log; they run outside the project.
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    let cwd = project.to_string_lossy();
    let first = logged
        .lines()
        .find(|line| line.contains(cwd.as_ref()))
        .unwrap_or("");
    assert!(
        first.contains("--resume") && first.contains("11111111-2222-4333-8444-555555555555"),
        "resume argv: {first}"
    );
    assert!(
        first.contains("--effort") && first.contains("high"),
        "resume effort argv: {first}"
    );
    assert!(
        first.contains("\"--permission-mode\"") && first.contains("\"bypassPermissions\""),
        "resume full-access argv: {first}"
    );
    assert!(
        first.contains("\"--model\"") && first.contains("\"sonnet\""),
        "resume model argv: {first}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}

// --- Pi provider -----------------------------------------------------------

// --- Desktop windows -------------------------------------------------------

#[test]
fn windows_keeps_native_frames_and_a_single_settings_close_button() -> Result<(), String> {
    use nsh_core::desktop::{
        DesktopCommand, TitleBarControls, TitleBarStyle, WindowFrameStyle, WindowKind,
    };

    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _) =
        start_app_with_os("windows-frames", Some(nsh_core::platform::Os::Windows));
    app.wait_for("id:settings-open")?;
    app.press("id:settings-open")?;
    app.wait_for("id:settings-header")?;

    // Headless doesn't draw Win32 frames. Check the resolved options sent to the backend.
    let opened = |id: &str| {
        app.screen()
            .commands()
            .iter()
            .find_map(|(root, command)| {
                let nsh_core::Command::Desktop(command) = command else {
                    return None;
                };
                let DesktopCommand::OpenWindow(open) = command.as_ref() else {
                    return None;
                };
                (open.options.id == id).then_some((*root, &open.options))
            })
            .unwrap_or_else(|| panic!("missing window: {id}"))
    };
    let (main_root, main) = opened("main");
    let (_, settings) = opened("settings");
    for (options, kind) in [(main, WindowKind::Normal), (settings, WindowKind::Dialog)] {
        assert_eq!(options.kind, kind);
        let attrs = &options.attributes;
        assert_eq!(attrs.transparent, Some(false), "{}", options.id);
        assert_eq!(attrs.frame, Some(WindowFrameStyle::Default));
        assert_eq!(attrs.shadow, Some(true));
        assert_eq!(attrs.minimizable, Some(kind == WindowKind::Normal));
        assert_eq!(attrs.maximizable, Some(kind == WindowKind::Normal));
        let bar = attrs.title_bar.unwrap();
        assert_eq!(bar.style, TitleBarStyle::Hidden);
        assert_eq!(bar.controls, TitleBarControls::System);
        assert_eq!(bar.controls_offset, None);
    }
    assert!(!app.screen().matches("id:settings-close")?);
    app.press_window_close("settings")?;
    assert_eq!(app.window_ids()?, ["main"]);
    app.press("id:settings-open")?;
    app.wait_for("id:settings-header")?;
    app.press_key("escape")?;
    assert_eq!(app.window_ids()?, ["main"]);

    // Simulate the three 46 pt caption buttons reported by the Windows backend.
    let size = Size::new(px(880.0), px(560.0));
    app.set_viewport(size)?;
    let area = Edges {
        top: px(48.0),
        right: px(138.0),
        ..Default::default()
    };
    app.engine().control().dispatch_event(
        main_root,
        nsh_core::EventKind::Window,
        nsh_core::EventPayload::Window(Box::new(nsh_core::desktop::WindowEvent::TitleBar(area))),
    );
    for (trigger, action) in [
        ("id:welcome-open-folder", "id:header-session-more"),
        ("id:automations-open", "id:automation-new"),
        ("id:usage-open", "id:usage-refresh"),
    ] {
        app.press(trigger)?;
        app.wait_for(action)?;
        let bounds = app.screen().layout(action)?.unwrap().bounds;
        assert!(
            bounds.right() <= size.width - area.right,
            "{action}: {bounds:?}"
        );
    }
    Ok(())
}

#[test]
fn dock_reopen_restores_the_main_window_after_close() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("window-reopen", Some(nsh_core::platform::Os::MacOs));

    app.wait_for("Open Folder").unwrap();
    assert_eq!(app.window_ids().unwrap(), ["main"], "the main window opens");

    app.press_window_close("main").unwrap();
    app.wait_for_gone("Open Folder", std::time::Duration::from_secs(2))
        .unwrap();
    assert!(
        app.window_ids().unwrap().is_empty(),
        "the main window closed"
    );
    assert!(!app.quit(), "macOS keeps the app running in the Dock");

    app.reopen().unwrap();
    app.wait_for("Open Folder").unwrap();
    assert_eq!(
        app.window_ids().unwrap(),
        ["main"],
        "the Dock reopen opens the main window again"
    );
}

// --- Codex provider ---------------------------------------------------------

// --- Application menu shortcuts --------------------------------------------

#[test]
fn system_menu_shortcuts_open_settings_and_create_sessions() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("menu-shortcuts", Some(nsh_core::platform::Os::MacOs));

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // Settings… in the application menu (Cmd+, on macOS) opens the standalone
    // Settings window on General.
    app.press_key("cmd+,").unwrap();
    app.wait_for("id:settings-nav-general").unwrap();
    app.wait_for("General").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:settings-nav-general", std::time::Duration::from_secs(2))
        .unwrap();

    // New Session (Cmd+N) reuses the single draft; typing reveals its row.
    app.press_key("cmd+n").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.wait_for("id:session-more-2").unwrap();

    // Workspace > Collapse/Expand All Workspaces (Cmd+Shift+E) toggles every
    // workspace and flips its own label.
    app.press_key("cmd+shift+e").unwrap();
    app.wait_for("Expand all").unwrap();
    app.wait_for_gone("id:session-more-2", std::time::Duration::from_secs(2))
        .unwrap();
    app.press_key("cmd+shift+e").unwrap();
    app.wait_for("Collapse all").unwrap();
    app.wait_for("id:session-more-2").unwrap();

    // View > Search Workspaces & Sessions (Cmd+K) focuses the sidebar search;
    // Escape clears the query only while it has the focus.
    app.type_text("id:sidebar-search", "zzz-no-match").unwrap();
    app.wait_for("No matches").unwrap();
    app.type_text(input_selector(), "draft").unwrap();
    app.press_key("cmd+k").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("No matches", std::time::Duration::from_secs(2))
        .unwrap();
}

// --- Settings: agent detection and enable/disable ---------------------------

// --- Qoder provider (ACP) ---------------------------------------------------

// --- CodeBuddy provider (ACP) ----------------------------------------------
