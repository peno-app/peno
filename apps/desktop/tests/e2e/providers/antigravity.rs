//! Antigravity provider (ACP) end-to-end tests.

use super::super::support::*;
use super::acp_log;
use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::DialogAnswer;

const ANTIGRAVITY_SESSION_ID: &str = "77777777-1111-4222-8333-444444444444";

#[test]
fn antigravity_permission_modes_switch_natively() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("antigravity-permissions");
    let log = acp_log("antigravity-permissions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "antigravity");
    wait_for_picker(&mut app, "Agent: Antigravity");
    app.wait_for("Permissions: Auto-review").unwrap();

    // All four modes come from the agent's ACP mode catalog.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-accept-edits").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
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
            .all(|text| *text != "Approval required"),
        "accept edits should not show the approval bar"
    );
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"configId\": \"mode\"") && logged.contains("\"value\": \"acceptEdits\""),
        "accept edits mode log: {logged}"
    );

    // Auto-review switches in place and skips prompts.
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
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"configId\": \"mode\"") && logged.contains("\"value\": \"auto\""),
        "auto mode log: {logged}"
    );

    // Full access maps to Antigravity's native yolo mode.
    app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.press("id:permission-option-full-access").unwrap();
    app.wait_for("Permissions: Full access").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"configId\": \"mode\"") && logged.contains("\"value\": \"yolo\""),
        "full access mode log: {logged}"
    );
    assert!(
        !logged.contains("\"value\": \"bypassPermissions\""),
        "antigravity full access must use yolo: {logged}"
    );
}

#[test]
fn antigravity_provider_chats_switches_models_approves_tools_and_stops() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("antigravity");
    let log = acp_log("antigravity-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    open_session_picker(&mut app);
    choose_agent_default(&mut app, "antigravity");
    wait_for_picker(&mut app, "Agent: Antigravity");
    app.wait_for("Permissions: Auto-review").unwrap();
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();

    // Models and reasoning effort come from ACP config options.
    open_session_picker(&mut app);
    app.wait_for("Fake Agy Two").unwrap();
    app.press("model-option-fake-agy-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake Agy Two");
    wait_for_picker(&mut app, "Thinking: Medium");
    open_session_picker(&mut app);
    choose_model_effort_by_click(&mut app, "fake-agy-two", "high");
    wait_for_picker(&mut app, "Thinking: High");

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake antigravity.").unwrap();
    app.wait_for("Idle").unwrap();
    assert_agent_locked(&mut app);

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
    assert!(
        first.contains("\"acp\"") && !first.contains("\"--acp\""),
        "antigravity argv: {first}"
    );
    assert!(
        logged.contains("\"session/set_model\"") && logged.contains("fake-agy-two"),
        "antigravity set_model log: {logged}"
    );
    assert!(
        logged.contains("\"session/set_config_option\"")
            && logged.contains("\"thinking_level\"")
            && logged.contains("\"high\""),
        "antigravity effort log: {logged}"
    );
    assert!(
        !logged.contains("replayed old reply"),
        "history replay must not reach the timeline"
    );

    // Allow once.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Allow Once").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"allow_once\""),
        "allow once log: {after}"
    );

    // Always allow uses allow_always when offered.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt again")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Always Allow for Session").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"allow_always\""),
        "always allow log: {after}"
    );

    // Deny selects the reject option.
    app.press("id:workspace-new-session-0").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "antigravity");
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
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"permission_option\": \"reject_once\""),
        "deny log: {logged}"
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
fn antigravity_session_resumes_with_acp_session_load() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("antigravity-data");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = temp_log("antigravity-r1");
    let log2 = temp_log("antigravity-r2");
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
        choose_agent_default(&mut app, "antigravity");
        open_session_picker(&mut app);
        app.wait_for("Fake Agy Two").unwrap();
        app.press("model-option-fake-agy-two").unwrap();
        wait_for_picker(&mut app, "Model: Fake Agy Two");
        wait_for_picker(&mut app, "Thinking: Medium");
        open_session_picker(&mut app);
        choose_model_effort_by_click(&mut app, "fake-agy-two", "high");
        wait_for_picker(&mut app, "Thinking: High");
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake antigravity.").unwrap();
        app.wait_for("Idle").unwrap();
    }
    let state = wait_for_state_text(&data_dir, ANTIGRAVITY_SESSION_ID);
    assert!(state.contains(ANTIGRAVITY_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"antigravity\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");
    assert!(state.contains("\"title_source\": \"auto\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    assert!(state.contains("\"name\": \"Fake Agy Two\""), "{state}");

    {
        peno_daemon::local::shutdown_blocking(&data_dir);
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        wait_for_picker(&mut app, "Model: Fake Agy Two");
        wait_for_picker(&mut app, "Thinking: High");
        app.type_text(input_selector(), "hello again").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake antigravity.").unwrap();
    }
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    assert!(
        logged.contains("\"method\": \"session/load\"") && logged.contains(ANTIGRAVITY_SESSION_ID),
        "antigravity resume log: {logged}"
    );
    assert!(
        logged.contains("\"method\": \"session/set_model\"") && logged.contains("fake-agy-two"),
        "antigravity resume set_model: {logged}"
    );
    assert!(
        logged.contains("\"method\": \"session/set_config_option\"")
            && logged.contains("\"thinking_level\"")
            && logged.contains("\"high\""),
        "antigravity resume effort: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn antigravity_questions_use_elicitation_form_const_values() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("antigravity-questions");
    let log = acp_log("antigravity-questions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "antigravity");
    wait_for_picker(&mut app, "Agent: Antigravity");

    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.wait_for("Which framework?").unwrap();
    app.wait_for("(Recommended) React").unwrap();
    app.press("(Recommended) React").unwrap();
    app.wait_for("Question answered: 1").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"elicitation\": {\"form\": {}}"),
        "antigravity advertises form elicitation capability: {logged}"
    );
    let response = logged
        .lines()
        .find(|line| line.contains("\"question_response\""))
        .unwrap_or_else(|| panic!("missing question response: {logged}"));
    assert!(
        response.contains("\"action\": \"accept\"") && response.contains("\"q1\": \"1\""),
        "antigravity answer uses option const: {response}"
    );
    assert!(
        !response.contains("q1_other"),
        "free-text companion must not be answered: {response}"
    );

    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Question declined.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"action\": \"decline\""),
        "antigravity declined question log: {after}"
    );
}
