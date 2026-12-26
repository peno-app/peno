//! OpenCode provider (ACP) end-to-end tests.

use std::path::PathBuf;

use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::{DialogAnswer, Headless};

use super::super::support::*;
use super::acp_log;

const OPENCODE_SESSION_ID: &str = "77777777-1111-4222-8333-444444444444";

#[test]
fn opencode_provider_chats_switches_models_effort_and_stops() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("opencode");
    let log = acp_log("opencode-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    open_session_picker(&mut app);
    app.press("id:agent-option-opencode").unwrap();
    wait_for_picker(&mut app, "Agent: OpenCode");
    app.wait_for("Permissions: Default permissions").unwrap();

    // Models and effort come from OpenCode's ACP config options; switching to
    // a model without variants drops the effort option.
    open_session_picker(&mut app);
    app.wait_for("Fake Model Two").unwrap();
    app.press("model-option-fake/model-one").unwrap();
    wait_for_picker(&mut app, "Model: Fake Model One");
    app.wait_until(
        "opencode model-one config write",
        std::time::Duration::from_secs(5),
        |_| {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .contains("\"value\": \"fake/model-one\"")
        },
    )
    .unwrap();
    open_session_picker(&mut app);
    app.wait_for_gone(
        "id:model-effort-trigger-fake/model-one",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();

    open_session_picker(&mut app);
    app.wait_for("Fake Model Two").unwrap();
    app.press("model-option-fake/model-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake Model Two");
    wait_for_picker(&mut app, "Thinking: Default");
    app.wait_until(
        "opencode model-two config write",
        std::time::Duration::from_secs(5),
        |_| {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .contains("\"value\": \"fake/model-two\"")
        },
    )
    .unwrap();
    open_session_picker(&mut app);
    choose_model_effort_by_click(&mut app, "fake/model-two", "high");
    wait_for_picker(&mut app, "Thinking: High");
    app.wait_until(
        "opencode effort config write",
        std::time::Duration::from_secs(5),
        |_| {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .contains("\"configId\": \"effort\"")
        },
    )
    .unwrap();

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake opencode.").unwrap();
    app.wait_for("Idle · $0.012").unwrap();
    assert_agent_locked(&mut app);
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|text| !text.contains("child session noise")),
        "child-session text must stay out of the timeline: {:?}",
        app.screen().texts()
    );

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
    assert!(first.contains("\"acp\""), "opencode argv: {first}");
    assert!(
        logged.contains("\"configId\": \"model\"")
            && logged.contains("\"value\": \"fake/model-one\"")
            && logged.contains("\"value\": \"fake/model-two\""),
        "opencode model config log: {logged}"
    );
    assert!(
        !logged.contains("\"session/set_model\""),
        "opencode switches models through config options: {logged}"
    );
    assert!(
        logged.contains("\"configId\": \"effort\"") && logged.contains("\"value\": \"high\""),
        "opencode effort config log: {logged}"
    );
    assert!(
        !logged.contains("replayed old reply"),
        "history replay must not reach the timeline"
    );
    assert!(
        !logged.contains("\"configId\": \"mode\""),
        "build/plan agent mode must not be written as a permission mode: {logged}"
    );
    assert!(
        logged.contains("\"method\": \"session/delete\""),
        "catalog probes must delete their disposable session: {logged}"
    );
}

#[test]
fn opencode_permissions_are_ask_and_host_enforced_full_access() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("opencode-permissions");
    let log = acp_log("opencode-permissions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-opencode").unwrap();
    wait_for_picker(&mut app, "Agent: OpenCode");
    app.wait_for("Permissions: Default permissions").unwrap();

    // OpenCode offers Ask and Full access only; its build/plan agent modes
    // are not permission modes.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.wait_for_gone(
        "id:permission-option-accept-edits",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.wait_for_gone(
        "id:permission-option-auto",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.press_key("escape").unwrap();

    // Allow once chooses OpenCode's `once` option.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Allow Once").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Idle · $0.012").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"once\""),
        "allow once log: {after}"
    );

    // Deny chooses OpenCode's `reject` option.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt again")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Okay, cancelled the write.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"reject\""),
        "deny log: {after}"
    );

    // Full access is host-enforced by auto-answering permission requests
    // (`always`), without writing OpenCode's agent mode.
    app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.press("id:permission-option-full-access").unwrap();
    app.wait_for("Permissions: Full access").unwrap();
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"always\""),
        "full access auto approval log: {after}"
    );
    assert!(
        !after.contains("\"configId\": \"mode\"") && !after.contains("\"session/set_mode\""),
        "full access must not switch OpenCode's agent mode: {after}"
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
fn opencode_auth_required_shows_login_hint() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("opencode-auth");
    unsafe {
        std::env::set_var("NSH_FAKE_ACP_AUTH_REQUIRED", "1");
    }

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-opencode").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for(
        "OpenCode: Authentication required（Run `opencode auth login` in your terminal first）",
    )
    .unwrap();
    unsafe {
        std::env::remove_var("NSH_FAKE_ACP_AUTH_REQUIRED");
    }
}

#[test]
fn opencode_session_resumes_with_acp_session_load() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-opencode-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 =
        std::env::temp_dir().join(format!("nsh-peno-opencode-r1-{}.log", std::process::id()));
    let log2 =
        std::env::temp_dir().join(format!("nsh-peno-opencode-r2-{}.log", std::process::id()));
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
        app.press("id:agent-option-opencode").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake opencode.").unwrap();
        app.wait_for("Idle · $0.012").unwrap();
    }
    let state = read_state_pretty(&data_dir);
    assert!(state.contains(OPENCODE_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"opencode\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");

    {
        peno_daemon::local::shutdown_blocking(&data_dir);
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        app.type_text(input_selector(), "hello again").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake opencode.").unwrap();
    }
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    assert!(
        logged.contains("\"method\": \"session/load\"") && logged.contains(OPENCODE_SESSION_ID),
        "opencode resume log: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn opencode_questions_use_elicitation_form_values() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("opencode-questions");
    let log = acp_log("opencode-questions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-opencode").unwrap();
    wait_for_picker(&mut app, "Agent: OpenCode");

    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.wait_for("Which framework?").unwrap();
    app.wait_for("UI library").unwrap();
    app.press("Vue").unwrap();
    app.wait_for("Question answered: vue").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"elicitation\": {\"form\": {}}"),
        "opencode advertises form elicitation capability: {logged}"
    );
    let response = logged
        .lines()
        .find(|line| line.contains("\"question_response\""))
        .unwrap_or_else(|| panic!("missing question response: {logged}"));
    assert!(
        response.contains("\"action\": \"accept\"") && response.contains("\"q0\": \"vue\""),
        "opencode answer uses option const: {response}"
    );
    assert!(
        !response.contains("q0_custom"),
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
        "opencode declined question log: {after}"
    );
}
