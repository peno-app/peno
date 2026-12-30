//! CodeBuddy provider (ACP) end-to-end tests.

use super::super::support::*;
use super::acp_log;
use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::DialogAnswer;

const CODEBUDDY_SESSION_ID: &str = "77777777-1111-4222-8333-444444444444";

#[test]
fn codebuddy_model_effort_options_follow_model_metadata() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app_with_os(
        "codebuddy-effort-metadata",
        Some(nsh_core::platform::Os::MacOs),
    );

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "codebuddy");
    wait_for_picker(&mut app, "Agent: CodeBuddy");

    open_session_picker(&mut app);
    app.wait_for("Fake CB Two").unwrap();
    // The non-active model's menu is populated from its metadata before the
    // model is selected, instead of reusing the active model's live options.
    open_model_effort_menu(&mut app, "fake-cb-two");
    app.wait_for("id:effort-option-low").unwrap();
    app.wait_for("id:effort-option-medium").unwrap();
    app.wait_for("id:effort-option-high").unwrap();
    app.wait_for("id:effort-option-enabled").unwrap();
    app.hover("id:model-option-fake-cb-model").unwrap();
    app.wait_for_gone("id:effort-option-low", std::time::Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:effort-option-medium").unwrap();
    app.wait_for("id:effort-option-high").unwrap();
    app.wait_for("id:effort-option-enabled").unwrap();
    assert!(!app.shows("id:effort-option-low"));
}

#[test]
fn codebuddy_provider_chats_switches_models_approves_legacy_tools_and_stops() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("codebuddy");
    let log = acp_log("codebuddy-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    open_session_picker(&mut app);
    choose_agent_default(&mut app, "codebuddy");
    wait_for_picker(&mut app, "Agent: CodeBuddy");
    app.wait_for("Permissions: Auto-review").unwrap();
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();

    // Model catalog from ACP session/new (and out-of-order config_option_update).
    open_session_picker(&mut app);
    app.wait_for("Fake CB Two").unwrap();
    app.wait_for("id:model-multiplier-fake-cb-two").unwrap();
    app.wait_for("1.20x").unwrap();
    app.press("model-option-fake-cb-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake CB Two · 1.20x");

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake codebuddy.").unwrap();
    app.wait_for("Idle").unwrap();
    assert_agent_locked(&mut app);

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
    assert!(
        first.contains("\"--acp\"")
            && first.contains("\"--permission-mode\"")
            && first.contains("\"default\""),
        "codebuddy argv: {first}"
    );
    assert!(
        logged.contains("\"session/set_model\"") && logged.contains("fake-cb-two"),
        "codebuddy set_model log: {logged}"
    );
    assert!(
        !logged.contains("replayed old reply"),
        "history replay must not reach the timeline"
    );

    // Allow once with legacy CodeBuddy option kinds selects allow_once.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.wait_for("Write").unwrap();
    app.press("Allow Once").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"allow_once\""),
        "legacy allow log: {after}"
    );

    // Always-allow uses allow_session when offered.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt again")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Always Allow for Session").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"allow_session\""),
        "legacy always log: {after}"
    );

    // Deny selects the reject option.
    app.press("id:workspace-new-session-0").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "codebuddy");
    app.wait_for("Permissions: Auto-review").unwrap();
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Okay, cancelled the write.").unwrap();
    let denied_texts = app.screen().texts();
    assert!(
        denied_texts.contains(&"Processed 2 steps"),
        "denied turn settles as one process group: {denied_texts:?}"
    );
    assert!(
        denied_texts
            .iter()
            .any(|t| t.contains("1 failed") && t.contains("Failed to write")),
        "collapsed group header surfaces the failed tool: {denied_texts:?}"
    );
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"permission_option\": \"deny\""),
        "legacy deny log: {logged}"
    );

    // Cancellation through ACP session/cancel.
    app.type_text(input_selector(), "slow hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Stop").unwrap();
    app.press("Stop").unwrap();
    app.wait_for("Stopped").unwrap();
    app.wait_for("Send").unwrap();
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"method\": \"session/cancel\""),
        "cancel log: {logged}"
    );
}

#[test]
fn codebuddy_questions_use_question_channel_and_multi_select() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("codebuddy-questions");
    let log = acp_log("codebuddy-questions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "codebuddy");
    wait_for_picker(&mut app, "Agent: CodeBuddy");

    app.type_text(input_selector(), "ask multiple questions")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.wait_for("Which framework?").unwrap();
    app.wait_for("Framework").unwrap();
    app.wait_for("1 / 2").unwrap();
    app.wait_for("UI library").unwrap();
    let bounds = |app: &Headless, selector: &str| {
        app.screen()
            .layout(selector)
            .unwrap_or_else(|error| panic!("layout {selector}: {error}"))
            .unwrap_or_else(|| panic!("{selector} is laid out"))
            .bounds
    };
    let react = bounds(&app, "id:permission-choice-0");
    let vue = bounds(&app, "id:permission-choice-1");
    assert!(
        react.origin.y.0 + react.size.height.0 <= vue.origin.y.0 + 1.0
            && (react.origin.x.0 - vue.origin.x.0).abs() <= 1.0
            && (react.size.width.0 - vue.size.width.0).abs() <= 1.0
            && react.size.width.0 > 400.0,
        "question options render as full-width vertical rows: {react:?} {vue:?}"
    );
    app.press("React").unwrap();
    app.wait_for("Which languages?").unwrap();
    app.wait_for("Languages").unwrap();
    app.wait_for("2 / 2").unwrap();
    app.wait_for("Typed JavaScript").unwrap();
    app.wait_for("Systems language").unwrap();
    app.press("TypeScript").unwrap();
    app.press("Rust").unwrap();
    app.wait_for("id:permission-choice-submit").unwrap();
    app.press("id:permission-choice-submit").unwrap();
    app.wait_for("Question answered: React, TypeScript, Rust")
        .unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"codebuddy.ai\": {\"question\": true}"),
        "codebuddy advertises question capability: {logged}"
    );
    assert!(
        logged.contains("\"permission_option\": \"allow\"")
            && logged.contains("\"resolve_interruption\"")
            && logged.contains("\"decision\": \"allow\"")
            && logged.contains("\"toolCallId\": \"call_fake_question_1\"")
            && logged.contains("\"q_0\": \"React\"")
            && logged.contains("\"q_1\": [\"TypeScript\", \"Rust\"]"),
        "codebuddy question answer log: {logged}"
    );

    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Question declined.").unwrap();
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged[before..].contains("\"permission_option\": \"reject\""),
        "codebuddy cancelled question log: {logged}"
    );
}

#[test]
fn codebuddy_permission_modes_switch_natively() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("codebuddy-permissions");
    let log = acp_log("codebuddy-permissions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "codebuddy");
    wait_for_picker(&mut app, "Agent: CodeBuddy");
    app.wait_for("Permissions: Auto-review").unwrap();

    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-accept-edits").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|t| { *t != "Don't Ask" && *t != "Plan" && *t != "Bypass Permissions" }),
        "provider-native extra modes should stay hidden: {:?}",
        app.screen().texts()
    );
    app.press("id:permission-option-accept-edits").unwrap();
    app.wait_for("Permissions: Auto accept edits").unwrap();

    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|t| *t != "Approval required"),
        "accept-edits should let the agent approve edits: {:?}",
        app.screen().texts()
    );

    app.press("id:permission-select").unwrap();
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
            .all(|t| *t != "Approval required"),
        "auto should let the agent approve edits: {:?}",
        app.screen().texts()
    );

    app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    app.press("id:permission-select").unwrap();
    app.press("id:permission-option-full-access").unwrap();
    app.wait_for("Permissions: Full access").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|t| *t != "Approval required"),
        "full access should not show the approval bar: {:?}",
        app.screen().texts()
    );

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"configId\": \"mode\"") && logged.contains("\"value\": \"acceptEdits\""),
        "codebuddy accept-edits mode log: {logged}"
    );
    assert!(
        logged.contains("\"configId\": \"mode\"") && logged.contains("\"value\": \"auto\""),
        "codebuddy auto mode log: {logged}"
    );
    assert!(
        logged.contains("\"configId\": \"mode\"") && logged.contains("\"value\": \"fullAccess\""),
        "codebuddy full-access mode log: {logged}"
    );
    assert!(
        !logged.contains("\"value\": \"bypassPermissions\""),
        "codebuddy full access must use fullAccess, not bypassPermissions: {logged}"
    );
}

#[test]
fn codebuddy_session_resumes_with_acp_session_load() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("codebuddy-data");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = temp_log("codebuddy-r1");
    let log2 = temp_log("codebuddy-r2");
    let _ = std::fs::remove_file(&log1);
    let _ = std::fs::remove_file(&log2);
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
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let start = |log: &std::path::Path| {
        unsafe {
            std::env::set_var("NSH_FAKE_ACP_LOG", log);
        }
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.to_path_buf());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start(&log1);
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        open_session_picker(&mut app);
        choose_agent_default(&mut app, "codebuddy");
        open_session_picker(&mut app);
        app.wait_for("Fake CB Two").unwrap();
        app.press("model-option-fake-cb-two").unwrap();
        wait_for_picker(&mut app, "Model: Fake CB Two · 1.20x");
        wait_for_picker(&mut app, "Thinking: Medium");
        open_session_picker(&mut app);
        choose_model_effort_by_click(&mut app, "fake-cb-two", "high");
        wait_for_picker(&mut app, "Thinking: High");
        app.press("id:permission-select").unwrap();
        app.wait_for("id:permission-option-auto").unwrap();
        app.press("id:permission-option-auto").unwrap();
        app.wait_for("Permissions: Auto-review").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake codebuddy.").unwrap();
        app.wait_for("Idle").unwrap();
    }
    let state = wait_for_state_text(&data_dir, CODEBUDDY_SESSION_ID);
    assert!(state.contains(CODEBUDDY_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"codebuddy\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");
    assert!(state.contains("\"title_source\": \"auto\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    assert!(state.contains("\"name\": \"Fake CB Two\""), "{state}");
    assert!(state.contains("\"permission_mode\": \"auto\""), "{state}");

    {
        peno_daemon::local::shutdown_blocking(&data_dir);
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        wait_for_picker(&mut app, "Model: Fake CB Two · 1.20x");
        wait_for_picker(&mut app, "Thinking: High");
        app.wait_for("Permissions: Auto-review").unwrap();
        app.type_text(input_selector(), "hello again").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake codebuddy.").unwrap();
    }
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    assert!(
        logged.contains("\"method\": \"session/load\"") && logged.contains(CODEBUDDY_SESSION_ID),
        "codebuddy resume log: {logged}"
    );
    assert!(
        logged.contains("\"method\": \"session/set_model\"") && logged.contains("fake-cb-two"),
        "codebuddy resume set_model: {logged}"
    );
    assert!(
        logged.contains("\"method\": \"session/set_config_option\"")
            && logged.contains("\"thought_level\"")
            && logged.contains("\"high\""),
        "codebuddy resume effort: {logged}"
    );
    assert!(
        logged.contains("\"configId\": \"mode\"") && logged.contains("\"value\": \"auto\""),
        "codebuddy resume permission mode: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}
