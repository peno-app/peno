//! Command Code provider (ACP) end-to-end tests.

use super::super::support::*;
use super::acp_log;
use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::{DialogAnswer, Headless};
use std::path::PathBuf;

const COMMAND_CODE_SESSION_ID: &str = "77777777-1111-4222-8333-444444444444";

#[test]
fn command_code_provider_chats_switches_models_approves_tools_and_stops() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("commandcode");
    let log = acp_log("commandcode-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    open_session_picker(&mut app);
    app.press("id:agent-option-commandcode").unwrap();
    wait_for_picker(&mut app, "Agent: Command Code");
    app.wait_for("Permissions: Default permissions").unwrap();

    // Models and effort come from ACP config options (`effort` id).
    open_session_picker(&mut app);
    app.wait_for("Fake CC Two").unwrap();
    app.press("model-option-fake-cc-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake CC Two");
    wait_for_picker(&mut app, "Thinking: Default");
    open_session_picker(&mut app);
    choose_model_effort_by_click(&mut app, "fake-cc-two", "high");
    wait_for_picker(&mut app, "Thinking: High");

    // A non-reasoning model drops the effort option; switching back restores it.
    open_session_picker(&mut app);
    app.wait_for("Fake CC One").unwrap();
    app.press("model-option-fake-cc-one").unwrap();
    wait_for_picker(&mut app, "Model: Fake CC One");
    open_session_picker(&mut app);
    app.wait_for_gone(
        "id:model-effort-trigger-fake-cc-one",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();
    open_session_picker(&mut app);
    app.wait_for("Fake CC Two").unwrap();
    app.press("model-option-fake-cc-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake CC Two");
    wait_for_picker(&mut app, "Thinking: High");

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake command code.").unwrap();
    app.wait_for("Idle").unwrap();
    assert_agent_locked(&mut app);

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
    assert!(first.contains("\"acp\""), "command code argv: {first}");
    assert!(
        logged.contains("\"session/set_model\"") && logged.contains("fake-cc-two"),
        "command code set_model log: {logged}"
    );
    assert!(
        logged.contains("\"session/set_config_option\"")
            && logged.contains("\"configId\": \"effort\"")
            && logged.contains("\"value\": \"high\""),
        "command code effort log: {logged}"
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

    // Always allow.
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

    // Deny.
    app.press("id:workspace-new-session-0").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-commandcode").unwrap();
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
fn command_code_permission_modes_switch_through_session_set_mode() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("commandcode-permissions");
    let log = acp_log("commandcode-permissions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-commandcode").unwrap();
    wait_for_picker(&mut app, "Agent: Command Code");
    app.wait_for("Permissions: Default permissions").unwrap();

    // Command Code offers Ask / Accept edits / Full access; no Auto mode.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-accept-edits").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.wait_for_gone(
        "id:permission-option-auto",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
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
        logged.contains("\"method\": \"session/set_mode\"")
            && logged.contains("\"modeId\": \"auto-accept\""),
        "accept edits mode log: {logged}"
    );
    assert!(
        !logged.contains("\"configId\": \"mode\""),
        "command code has no mode config option: {logged}"
    );

    // Full access maps to Command Code's native bypass mode.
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
        logged.contains("\"modeId\": \"bypass\""),
        "full access mode log: {logged}"
    );

    // Question prompts are encoded as permission requests with allow_once-only
    // options: Full access must not auto-answer them, and each offered option
    // renders as its own choice button.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.wait_for("Which framework?").unwrap();
    app.press("React").unwrap();
    app.wait_for("Question answered: React").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"option_0\""),
        "question option log: {after}"
    );

    // Selecting another option sends its id; declining cancels the request.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.press("Vue").unwrap();
    app.wait_for("Question answered: Vue").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"option_1\""),
        "second question option log: {after}"
    );

    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Question declined.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"outcome\": {\"outcome\": \"cancelled\"}"),
        "declined question log: {after}"
    );
}

#[test]
fn command_code_auth_required_shows_login_hint() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("commandcode-auth");
    unsafe {
        std::env::set_var("NSH_FAKE_ACP_AUTH_REQUIRED", "1");
    }

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-commandcode").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for(
        "Command Code: Not authenticated. Run `cmd login` in a terminal first.（Run `command-code login` in your terminal first）",
    )
    .unwrap();
    unsafe {
        std::env::remove_var("NSH_FAKE_ACP_AUTH_REQUIRED");
    }
}

#[test]
fn command_code_session_resumes_with_acp_session_load() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-commandcode-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = std::env::temp_dir().join(format!(
        "nsh-peno-commandcode-r1-{}.log",
        std::process::id()
    ));
    let log2 = std::env::temp_dir().join(format!(
        "nsh-peno-commandcode-r2-{}.log",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&log1);
    let _ = std::fs::remove_file(&log2);
    let home = data_dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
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
        std::env::set_var("NSH_PENO_HOME", &home);
    }
    let start = |log: &PathBuf| {
        unsafe {
            std::env::set_var("NSH_FAKE_ACP_LOG", log);
        }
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
        let mut app = start(&log1);
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        open_session_picker(&mut app);
        app.press("id:agent-option-commandcode").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake command code.").unwrap();
        app.wait_for("Idle").unwrap();
    }
    let state = read_state_pretty(&data_dir);
    assert!(state.contains(COMMAND_CODE_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"commandcode\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");

    {
        peno_daemon::local::shutdown_blocking(&data_dir);
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        app.type_text(input_selector(), "hello again").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake command code.").unwrap();
    }
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    assert!(
        logged.contains("\"method\": \"session/load\"") && logged.contains(COMMAND_CODE_SESSION_ID),
        "command code resume log: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}
