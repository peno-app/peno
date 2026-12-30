//! Qoder provider (ACP) end-to-end tests.

use super::super::support::*;
use super::acp_log;
use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::DialogAnswer;

const QODER_SESSION_ID: &str = "77777777-1111-4222-8333-444444444444";

#[test]
fn qoder_effort_uses_set_config_option() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("effort-qoder");
    let log = acp_log("effort-qoder-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "qoder");
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake qoder.").unwrap();
    wait_for_picker(&mut app, "Thinking: Medium");

    open_session_picker(&mut app);
    choose_model_effort_by_click(&mut app, "fake-qoder-two", "high");
    wait_for_picker(&mut app, "Thinking: High");

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"set_config_option\"")
            && logged.contains("\"reasoning_effort\"")
            && logged.contains("\"high\""),
        "qoder effort config log: {logged}"
    );
}

#[test]
fn qoder_effort_follows_model_capabilities_and_restores_selection() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("effort-qoder-models");
    let log = acp_log("effort-qoder-models-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "qoder");
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake qoder.").unwrap();
    wait_for_picker(&mut app, "Thinking: Medium");
    open_session_picker(&mut app);
    choose_model_effort_by_click(&mut app, "fake-qoder-two", "high");
    wait_for_picker(&mut app, "Thinking: High");

    // Switching to a non-reasoning model removes reasoning_effort from configOptions:
    // Thinking disappears and no invalid config write is sent.
    let before_non_reasoning = std::fs::read_to_string(&log).unwrap_or_default().len();
    open_session_picker(&mut app);
    app.wait_for("Fake Qoder One").unwrap();
    app.press("model-option-fake-qoder-one").unwrap();
    wait_for_picker(&mut app, "Model: Fake Qoder One · 0.30x");
    open_session_picker(&mut app);
    app.wait_for("id:session-config-panel").unwrap();
    app.wait_for("id:model-option-fake-qoder-two").unwrap();
    app.wait_for_gone(
        "id:model-effort-trigger-fake-qoder-one",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|text| !text.contains("Unknown config option")),
        "non-reasoning model showed config error: {:?}",
        app.screen().texts()
    );
    let after_non_reasoning = std::fs::read_to_string(&log).unwrap_or_default();
    let non_reasoning_log = &after_non_reasoning[before_non_reasoning..];
    assert!(
        !non_reasoning_log.contains("set_config_option"),
        "non-reasoning model received effort write: {non_reasoning_log}"
    );

    // Switching back restores the remembered preference on the reasoning model.
    let before_reasoning = after_non_reasoning.len();
    open_session_picker(&mut app);
    app.wait_for("Fake Qoder Two").unwrap();
    app.press("model-option-fake-qoder-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake Qoder Two · 1.50x");
    wait_for_picker(&mut app, "Thinking: High");
    let final_log = std::fs::read_to_string(&log).unwrap_or_default();
    let reasoning_log = &final_log[before_reasoning..];
    assert!(
        reasoning_log.contains("\"control\": \"set_config_option\"")
            && reasoning_log.contains("\"configId\": \"reasoning_effort\"")
            && reasoning_log.contains("\"value\": \"high\""),
        "reasoning model did not reapply effort: {reasoning_log}"
    );
    assert!(
        !final_log.contains("set_config_option_error"),
        "invalid config option write logged: {final_log}"
    );
}

#[test]
fn qoder_provider_chats_switches_models_approves_tools_and_stops() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("qoder");
    let log = acp_log("qoder-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    open_session_picker(&mut app);
    choose_agent_default(&mut app, "qoder");
    wait_for_picker(&mut app, "Agent: Qoder");

    // Models come from ACP session/new; switching before the first message is
    // applied with session/set_model once the session id exists.
    open_session_picker(&mut app);
    app.wait_for("Fake Qoder Two").unwrap();
    app.wait_for("id:model-multiplier-fake-qoder-two").unwrap();
    app.wait_for("1.50x").unwrap();
    app.press("model-option-fake-qoder-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake Qoder Two · 1.50x");

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake qoder.").unwrap();
    app.wait_for("Idle").unwrap();
    assert_agent_locked(&mut app);

    // Switch to Ask so the tool call waits for approval.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
    assert!(
        first.contains("\"--acp\"")
            && first.contains("\"--permission-mode\"")
            && first.contains("\"default\""),
        "qoder argv: {first}"
    );
    assert!(
        logged.contains("\"session/set_model\"") && logged.contains("fake-qoder-two"),
        "qoder set_model log: {logged}"
    );
    assert!(
        !logged.contains("replayed old reply"),
        "history replay must not reach the timeline"
    );

    // Tool approval: allow once selects proceed_once and runs the tool.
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
        after[before..].contains("\"permission_option\": \"proceed_once\""),
        "permission allow log: {after}"
    );

    // Full access switches Qoder to its native yolo mode, which skips prompts.
    app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    app.press("id:permission-select").unwrap();
    app.wait_for("Full access").unwrap();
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
        "full access should not show the approval bar"
    );
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after.contains("\"configId\": \"mode\"") && after.contains("\"value\": \"yolo\""),
        "full access native mode log: {after}"
    );

    // Stop a slow turn: ACP session/cancel ends with a cancelled prompt response.
    app.type_text(input_selector(), "slow hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Stop").unwrap();
    app.press("Stop").unwrap();
    app.wait_for("Stopped").unwrap();
    app.wait_for("Send").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after.contains("\"method\": \"session/cancel\""),
        "cancel log: {after}"
    );
}

#[test]
fn qoder_questions_use_elicitation_form_options() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("qoder-questions");
    let log = acp_log("qoder-questions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "qoder");
    wait_for_picker(&mut app, "Agent: Qoder");

    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.wait_for("Which framework?").unwrap();
    app.wait_for("React").unwrap();
    app.press("Vue").unwrap();
    app.wait_for("Question answered: Vue").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"elicitation\": {\"form\": {}}"),
        "qoder advertises form elicitation capability: {logged}"
    );
    assert!(
        logged.contains("\"question_response\": {\"action\": \"accept\"")
            && logged.contains("\"q0\": \"Vue\""),
        "qoder question answer log: {logged}"
    );

    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Question declined.").unwrap();
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged[before..].contains("\"action\": \"decline\""),
        "qoder declined question log: {logged}"
    );
}

#[test]
fn qoder_permission_modes_switch_natively() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("qoder-permissions");
    let log = acp_log("qoder-permissions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "qoder");
    wait_for_picker(&mut app, "Agent: Qoder");
    app.wait_for("Permissions: Auto-review").unwrap();

    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-accept-edits").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    assert!(
        app.screen().texts().iter().all(|t| *t != "Don't Ask"),
        "unsupported Qoder mode should stay hidden: {:?}",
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
        "qoder accept-edits mode log: {logged}"
    );
    assert!(
        logged.contains("\"configId\": \"mode\"") && logged.contains("\"value\": \"auto\""),
        "qoder auto mode log: {logged}"
    );
    assert!(
        logged.contains("\"configId\": \"mode\"") && logged.contains("\"value\": \"yolo\""),
        "qoder full-access mode log: {logged}"
    );
    assert!(
        !logged.contains("\"value\": \"bypass_permissions\""),
        "qoder should send the ACP mode id, not the CLI alias: {logged}"
    );
}

#[test]
fn qoder_permission_mode_rejection_rolls_back() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("qoder-permission-reject");
    let _log = acp_log("qoder-permission-reject-log");
    unsafe {
        std::env::remove_var("NSH_FAKE_ACP_BUSY_MODE");
        std::env::set_var("NSH_FAKE_ACP_REJECT_MODE", "auto");
    }

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "qoder");
    wait_for_picker(&mut app, "Agent: Qoder");
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake qoder.").unwrap();
    app.wait_for("Idle").unwrap();

    // The agent rejects the mode write: the selector rolls back to the
    // reported mode instead of keeping the optimistic Auto choice.
    app.press("id:permission-select").unwrap();
    app.press("id:permission-option-auto").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();
    app.wait_until(
        "permission mode rejection notice",
        std::time::Duration::from_secs(5),
        |screen| {
            screen
                .texts()
                .iter()
                .any(|text| text.contains("Permission mode cannot be changed"))
        },
    )
    .unwrap();
    unsafe {
        std::env::remove_var("NSH_FAKE_ACP_REJECT_MODE");
    }
}

#[test]
fn qoder_session_resumes_with_acp_session_load() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("qoder-data");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = temp_log("qoder-r1");
    let log2 = temp_log("qoder-r2");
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
        choose_agent_default(&mut app, "qoder");
        open_session_picker(&mut app);
        app.wait_for("Fake Qoder Two").unwrap();
        app.press("model-option-fake-qoder-two").unwrap();
        wait_for_picker(&mut app, "Model: Fake Qoder Two · 1.50x");
        wait_for_picker(&mut app, "Thinking: Medium");
        open_session_picker(&mut app);
        choose_model_effort_by_click(&mut app, "fake-qoder-two", "high");
        wait_for_picker(&mut app, "Thinking: High");
        app.press("id:permission-select").unwrap();
        app.wait_for("id:permission-option-accept-edits").unwrap();
        app.press("id:permission-option-accept-edits").unwrap();
        app.wait_for("Permissions: Auto accept edits").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake qoder.").unwrap();
        app.wait_for("Idle").unwrap();
    }
    let state = wait_for_state_text(&data_dir, QODER_SESSION_ID);
    assert!(state.contains(QODER_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"qoder\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");
    assert!(state.contains("\"title_source\": \"auto\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    assert!(state.contains("\"name\": \"Fake Qoder Two\""), "{state}");
    assert!(
        state.contains("\"permission_mode\": \"accept-edits\""),
        "{state}"
    );

    {
        peno_daemon::local::shutdown_blocking(&data_dir);
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        wait_for_picker(&mut app, "Model: Fake Qoder Two · 1.50x");
        wait_for_picker(&mut app, "Thinking: High");
        app.wait_for("Permissions: Auto accept edits").unwrap();
        app.type_text(input_selector(), "hello again").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake qoder.").unwrap();
    }
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    assert!(
        logged.contains("\"method\": \"session/load\"") && logged.contains(QODER_SESSION_ID),
        "qoder resume log: {logged}"
    );
    assert!(
        logged.contains("\"method\": \"session/set_model\"") && logged.contains("fake-qoder-two"),
        "qoder resume set_model: {logged}"
    );
    assert!(
        logged.contains("\"method\": \"session/set_config_option\"")
            && logged.contains("\"reasoning_effort\"")
            && logged.contains("\"high\""),
        "qoder resume effort: {logged}"
    );
    assert!(
        logged.contains("\"configId\": \"mode\"") && logged.contains("\"value\": \"acceptEdits\""),
        "qoder resume permission mode: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}
