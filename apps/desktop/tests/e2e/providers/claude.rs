//! Claude provider end-to-end tests.

use super::super::support::*;

#[test]
fn claude_permission_modes_launch_with_selected_mode() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("claude-permissions");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.wait_for("Permissions: Auto-review").unwrap();

    // All four modes are offered.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-accept-edits").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.press("id:permission-option-accept-edits").unwrap();
    app.wait_for("Permissions: Auto accept edits").unwrap();

    // Accept edits launches with acceptEdits and the fixture allows the write.
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|text| *text != "Approval required"),
        "accept edits should not show the approval bar"
    );
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged
            .lines()
            .any(|line| { line.contains("\"--permission-mode\", \"acceptEdits\"") }),
        "accept edits argv: {logged}"
    );

    // Auto-review switches the live process in place without respawning it.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.press("id:permission-option-auto").unwrap();
    app.wait_for("Permissions: Auto-review").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|text| *text != "Approval required"),
        "auto-review should not show the approval bar"
    );
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    let launched = &after[before..];
    assert!(
        launched.lines().any(|line| {
            line.contains("\"control\": \"set_permission_mode\"")
                && line.contains("\"mode\": \"auto\"")
        }),
        "auto-review live switch: {launched}"
    );
    assert!(
        !launched.contains("\"--resume\""),
        "live permission switch must not respawn Claude: {launched}"
    );
}

#[test]
fn claude_permission_mode_switch_after_sending_takes_effect() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("claude-permission-live");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // Start in Ask and send a message so the session has a live process.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Send").unwrap();

    // Switching to Auto must apply to the running process without a restart.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.press("id:permission-option-auto").unwrap();
    app.wait_for("Permissions: Auto-review").unwrap();

    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|text| *text != "Approval required"),
        "auto-review must approve the write after the live switch: {:?}",
        app.screen().texts()
    );
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    let launched = &after[before..];
    assert!(
        !launched.contains("\"--resume\""),
        "live switch must reuse the process: {launched}"
    );
    assert!(
        launched.lines().any(|line| {
            line.contains("\"control\": \"set_permission_mode\"")
                && line.contains("\"mode\": \"auto\"")
        }),
        "live switch request: {launched}"
    );
}

#[test]
fn claude_process_group_bridges_step_gaps_without_folding() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("claude-thinking-gaps");
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_STEP_GAP", "1.5");
    }

    let wait_phase = |phase: &str| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if std::fs::read_to_string(&log)
                .unwrap_or_default()
                .contains(phase)
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("fixture phase {phase} not reached");
    };

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "thinking gap").unwrap();
    app.submit(input_selector()).unwrap();

    // A lone thinking step already sits in the unified process shell and its
    // header opens the detail directly in one click.
    wait_phase("single_think");
    std::thread::sleep(std::time::Duration::from_millis(200));
    app.settle();
    assert!(
        app.shows("Thought for <1s") && !app.shows("Working · 2 steps"),
        "lone step uses the single-step header: {:?}",
        app.screen().texts()
    );
    app.press("Thought for <1s").unwrap();
    app.wait_for("id:thinking-detail").unwrap();
    app.press("Thought for <1s").unwrap();
    app.wait_for_gone("id:thinking-detail", std::time::Duration::from_secs(2))
        .unwrap();

    // Mid-gap between tool 1 completion and thinking 2: group stays live with
    // its preview, while the group body stays collapsed unless opened by hand.
    wait_phase("gap_after_tool1");
    std::thread::sleep(std::time::Duration::from_millis(300));
    app.settle();
    let texts = app.screen().texts();
    assert!(
        app.shows("Working · 2 steps") && !app.shows("Processed 2 steps"),
        "group must stay live across tool-done to thinking-start gap: {texts:?}"
    );
    assert!(
        app.shows("Read first.txt"),
        "live preview must not blink out during a step gap: {texts:?}"
    );
    assert!(
        app.shows("Inspecting the first file"),
        "thinking preview summarizes thought text: {texts:?}"
    );
    assert_eq!(
        app.screen().count("id:thinking-detail").unwrap(),
        0,
        "preview summary must not open thinking detail bodies"
    );
    assert_eq!(
        app.screen().count("id:tool-detail").unwrap(),
        0,
        "preview rows must not be expandable member cards"
    );

    // Thinking 2 finishes before tool 2 exists (tool JSON generation gap).
    wait_phase("gap_after_think2");
    std::thread::sleep(std::time::Duration::from_millis(300));
    app.settle();
    assert!(
        app.shows("Working · 3 steps") && !app.shows("Processed 3 steps"),
        "group must stay live after thinking completes before tool call: {:?}",
        app.screen().texts()
    );
    assert_eq!(
        app.screen().count("id:thinking-detail").unwrap(),
        0,
        "thinking detail stays closed while preview summarizes it"
    );

    // Final reply starts after the last gap: group settles once to its summary.
    app.wait_for("Finished gap check.").unwrap();
    app.wait_for("Processed 4 steps").unwrap();
    app.wait_for_gone("Working · 4 steps", std::time::Duration::from_secs(2))
        .unwrap();
    app.settle();
    assert!(
        !app.shows("Read first.txt")
            && !app.shows("Read second.txt")
            && !app.shows("Inspecting the first file"),
        "settled group is collapsed with no live preview: {:?}",
        app.screen().texts()
    );

    // Manual disclosure still works and remembers the reader's choice; member
    // details inside the body expand on click while preview rows never did.
    app.press("Processed 4 steps").unwrap();
    app.wait_for("Read first.txt").unwrap();
    assert_eq!(app.screen().count("id:tool-detail").unwrap(), 0);
    app.press("Read first.txt").unwrap();
    assert_eq!(app.screen().count("id:tool-detail").unwrap(), 1);
    app.press("Processed 4 steps").unwrap();
    app.wait_for_gone("Read first.txt", std::time::Duration::from_secs(2))
        .unwrap();

    unsafe {
        std::env::remove_var("NSH_FAKE_CLAUDE_STEP_GAP");
    }
}

#[test]
fn claude_effort_selection_launches_with_effort() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("effort-claude");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    wait_for_picker(&mut app, "Thinking: Default");
    open_session_picker(&mut app);
    choose_model_effort_by_click(&mut app, "sonnet", "high");
    wait_for_picker(&mut app, "Thinking: High");

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged
            .lines()
            .any(|line| line.contains("\"--effort\"") && line.contains("\"high\"")),
        "claude effort argv: {logged}"
    );
}

#[test]
fn claude_questions_render_options_and_answer_through_updated_input() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("claude-questions");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.wait_for("Which framework?").unwrap();
    app.wait_for("UI library").unwrap();
    app.press("Vue").unwrap();
    app.wait_for("Question answered: Vue").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"control\": \"ask_user_question\""),
        "question response log: {logged}"
    );
    assert!(
        logged.contains("\"answers\": {\"Which framework?\": \"Vue\"}"),
        "answers keyed by question text: {logged}"
    );
    assert!(
        logged.contains("\"updatedInput\": {")
            && logged.contains("\"question\": \"Which framework?\""),
        "original questions echoed in updatedInput: {logged}"
    );

    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Question declined.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"behavior\": \"deny\""),
        "declined question log: {after}"
    );
}

#[test]
fn claude_allow_for_session_applies_suggestion_and_updates_permission_selector() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("claude-allow-session");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // Ask mode shows the approval bar for the Write tool.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Always Allow for Session").unwrap();
    app.wait_for("Created note.txt.").unwrap();

    // The CLI's session-scoped setMode suggestion updates both the live CLI
    // and the composer's permission selector.
    app.wait_for("Permissions: Auto accept edits").unwrap();
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.lines().any(|line| {
            line.contains("\"updatedPermissions\"")
                && line.contains("\"setMode\"")
                && line.contains("\"acceptEdits\"")
                && line.contains("\"destination\": \"session\"")
        }),
        "updatedPermissions log: {logged}"
    );

    // The live CLI process itself switches mode, so the next write needs no approval.
    app.type_text(input_selector(), "please write note.txt again")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_until(
        "second write auto-approved in the live process",
        std::time::Duration::from_secs(15),
        |screen| screen.count("Created note.txt.").unwrap_or(0) >= 2,
    )
    .unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|text| *text != "Approval required"),
        "live CLI mode should skip the second approval: {:?}",
        app.screen().texts()
    );
}

#[test]
fn claude_always_allow_mode_persists_across_restart() {
    use nsh_app_peno::App;
    use nsh_core::prelude::*;
    use nsh_engine::EngineConfig;

    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = temp_dir("claude-allow-persist");
    let state_dir = root.path().join("state");
    let project = root.path().join("project");
    let log1 = root.path().join("one.log");
    let log2 = root.path().join("two.log");
    std::fs::create_dir_all(&state_dir).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    configure_fake_agents();
    unsafe {
        std::env::set_var("NSH_GIT_BIN", fake_git());
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::set_var("NSH_PENO_HOME", &state_dir);
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log1);
    }
    let start = |log: &std::path::Path| {
        unsafe {
            std::env::set_var("NSH_FAKE_CLAUDE_LOG", log);
        }
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(state_dir.clone());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start(&log1);
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.press("id:permission-select").unwrap();
        app.wait_for("id:permission-option-ask").unwrap();
        app.press("id:permission-option-ask").unwrap();
        app.wait_for("Permissions: Default permissions").unwrap();
        app.type_text(input_selector(), "please write note.txt")
            .unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Approval required").unwrap();
        app.press("Always Allow for Session").unwrap();
        app.wait_for("Created note.txt.").unwrap();
        app.wait_for("Permissions: Auto accept edits").unwrap();
    }
    wait_for_state_text(&state_dir, "\"permission_mode\": \"accept-edits\"");

    peno_daemon::local::shutdown_blocking(&state_dir);
    let mut app = start(&log2);
    app.wait_for("Permissions: Auto accept edits").unwrap();
    app.type_text(input_selector(), "please write note.txt again")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|text| *text != "Approval required"),
        "restored accept-edits should skip approval: {:?}",
        app.screen().texts()
    );
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
    assert!(
        first.contains("--resume") && first.contains("--permission-mode"),
        "resume argv: {first}"
    );
    assert!(
        first.contains("acceptEdits"),
        "resumed CLI launches with acceptEdits: {first}"
    );
}
