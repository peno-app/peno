//! fx provider (ACP) end-to-end tests.

use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::DialogAnswer;

use super::super::support::*;
use super::acp_log;

const FX_SESSION_ID: &str = "77777777-1111-4222-8333-444444444444";
const FX_MODEL_ONE: &str = "fake/fx-one";
const FX_MODEL_TWO: &str = "fake/fx-two";

#[test]
fn fx_provider_chats_switches_models_effort_and_probes_cleanly() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("fx");
    let log = acp_log("fx-log");
    let home = last_app_home();

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    unsafe {
        std::env::set_var("FX_PERMISSION_MODE", "danger-full-access");
        std::env::set_var("FX_MODEL", "env/model");
        std::env::set_var("FX_EFFORT", "high");
    }
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "fx");
    wait_for_picker(&mut app, "Agent: fx");
    app.wait_for("Permissions: Auto-review").unwrap();
    app.wait_until(
        "fx catalog probe and configure opt-in",
        std::time::Duration::from_secs(5),
        |_| {
            let logged = std::fs::read_to_string(&log).unwrap_or_default();
            logged.contains("\"configOptionUpdates\": true")
                && logged.contains("\"--permission-mode\", \"auto\"")
        },
    )
    .unwrap();
    unsafe {
        std::env::remove_var("FX_PERMISSION_MODE");
        std::env::remove_var("FX_MODEL");
        std::env::remove_var("FX_EFFORT");
    }

    // session/new stays in memory until the first prompt; nothing is saved yet.
    assert!(
        !home.join(".fx/fake-sessions").exists(),
        "fx catalog probe must not persist a session"
    );

    // Models and effort arrive as grouped config options; switching to a model
    // without reasoning drops the effort section.
    open_session_picker(&mut app);
    app.wait_for("Fake fx Two").unwrap();
    app.press(&format!("model-option-{FX_MODEL_ONE}")).unwrap();
    wait_for_picker(&mut app, "Model: Fake fx One");
    app.wait_until(
        "fx model-one config write",
        std::time::Duration::from_secs(5),
        |_| {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .contains(&format!("\"value\": \"{FX_MODEL_ONE}\""))
        },
    )
    .unwrap();
    open_session_picker(&mut app);
    app.wait_for_gone(
        &format!("id:model-effort-trigger-{FX_MODEL_ONE}"),
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();

    open_session_picker(&mut app);
    app.wait_for("Fake fx Two").unwrap();
    app.press(&format!("model-option-{FX_MODEL_TWO}")).unwrap();
    wait_for_picker(&mut app, "Model: Fake fx Two");
    wait_for_picker(&mut app, "Thinking: Medium");
    app.wait_until(
        "fx model-two config write",
        std::time::Duration::from_secs(5),
        |_| {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .contains(&format!("\"value\": \"{FX_MODEL_TWO}\""))
        },
    )
    .unwrap();
    open_session_picker(&mut app);
    choose_model_effort_by_click(&mut app, FX_MODEL_TWO, "high");
    wait_for_picker(&mut app, "Thinking: High");
    app.wait_until(
        "fx effort config write",
        std::time::Duration::from_secs(5),
        |_| {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .contains("\"configId\": \"effort\"")
                && std::fs::read_to_string(&log)
                    .unwrap_or_default()
                    .contains("\"value\": \"high\"")
        },
    )
    .unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake fx.").unwrap();
    app.wait_for("Idle · $0.020").unwrap();
    assert_agent_locked(&mut app);

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"argv\": [\"acp\", \"--permission-mode\", \"auto\"]"),
        "fx launch argv: {logged}"
    );
    assert!(
        logged.contains("\"fx_permission_mode\": \"auto\"")
            && logged.contains("\"fx_env_permission_mode\": null")
            && logged.contains("\"fx_env_model\": null")
            && logged.contains("\"fx_env_effort\": null"),
        "fx launch env must be scrubbed and mode aligned via argv: {logged}"
    );
    assert!(
        logged.contains("\"configId\": \"model\"")
            && logged.contains("\"configId\": \"effort\"")
            && logged.contains("\"value\": \"high\""),
        "fx config writes: {logged}"
    );
    assert!(
        !logged.contains("\"method\": \"session/set_model\""),
        "fx switches models through config options: {logged}"
    );
    assert!(
        !logged.contains("\"method\": \"session/delete\""),
        "fx probes must not delete sessions: {logged}"
    );
    assert!(
        !logged.contains("\"method\": \"session/load\""),
        "fresh fx session must not load history: {logged}"
    );
}

#[test]
fn fx_permissions_use_native_modes_and_approval_options() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("fx-permissions");
    let log = acp_log("fx-permissions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "fx");
    wait_for_picker(&mut app, "Agent: fx");
    app.wait_for("Permissions: Auto-review").unwrap();

    // fx advertises ask, auto and full-access natively; no accept-edits mode.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.wait_for_gone(
        "id:permission-option-accept-edits",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();

    // Ask mode prompts; Allow once chooses fx's allow_once option.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Allow Once").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Idle · $0.020").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"allow_once\""),
        "allow once log: {after}"
    );

    // Deny chooses fx's reject_once option.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt again")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Okay, cancelled the write.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"reject_once\""),
        "deny log: {after}"
    );

    // Auto is written through the native mode config option and auto-approves edits.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.press("id:permission-option-auto").unwrap();
    app.wait_for("Permissions: Auto-review").unwrap();
    app.wait_until(
        "fx auto mode config write",
        std::time::Duration::from_secs(5),
        |_| {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .contains("\"configId\": \"mode\"")
                && std::fs::read_to_string(&log)
                    .unwrap_or_default()
                    .contains("\"value\": \"auto\"")
        },
    )
    .unwrap();
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        !after[before..].contains("\"method\": \"session/request_permission\""),
        "auto mode must not ask again: {after}"
    );
    assert!(
        !after[before..].contains("\"permission_option\""),
        "auto mode must not answer a permission request: {after}"
    );

    // Full access persists as a native fx mode without host auto-answering.
    app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.press("id:permission-option-full-access").unwrap();
    app.wait_for("Permissions: Full access").unwrap();
    app.wait_until(
        "fx full-access mode config write",
        std::time::Duration::from_secs(5),
        |_| {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .contains("\"configId\": \"mode\"")
                && std::fs::read_to_string(&log)
                    .unwrap_or_default()
                    .contains("\"value\": \"full-access\"")
        },
    )
    .unwrap();
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        !after[before..].contains("\"permission_option\""),
        "native full-access must not use host auto-approval: {after}"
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
    assert!(
        logged.contains("\"method\": \"session/set_config_option\"")
            && logged.contains("\"configId\": \"mode\""),
        "fx mode changes must use config options: {logged}"
    );
    assert!(
        !logged.contains("\"method\": \"session/set_mode\""),
        "fx must prefer the mode config option: {logged}"
    );
}

#[test]
fn fx_auth_required_shows_login_hint() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("fx-auth");
    unsafe {
        std::env::set_var("NSH_FAKE_ACP_AUTH_REQUIRED", "1");
    }

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "fx");
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for(
        "text:fx: Authentication required. Run fx login to sign in.（Run `fx login` in your terminal first）",
    )
    .unwrap();
    unsafe {
        std::env::remove_var("NSH_FAKE_ACP_AUTH_REQUIRED");
    }
}

#[test]
fn fx_restores_history_through_session_load_and_cli_json() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("fx-data");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = temp_log("fx-r1");
    let log2 = temp_log("fx-r2");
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
        std::env::set_var("NSH_FX_BIN", fake_fx());
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("FX_HOME");
        std::env::remove_var("FX_PERMISSION_MODE");
        std::env::remove_var("FX_MODEL");
        std::env::remove_var("FX_EFFORT");
        std::env::set_var("NSH_PENO_HOME", &home);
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
        choose_agent_default(&mut app, "fx");
        wait_for_picker(&mut app, "Agent: fx");
        assert!(
            !home.join(".fx/fake-sessions").exists(),
            "selecting fx must not persist a session before the first prompt"
        );
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake fx.").unwrap();
        app.wait_for("Idle · $0.020").unwrap();
        app.press("id:permission-select").unwrap();
        app.wait_for("id:permission-option-ask").unwrap();
        app.press("id:permission-option-ask").unwrap();
        app.wait_for("Permissions: Default permissions").unwrap();
        app.type_text(input_selector(), "please write note.txt")
            .unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Approval required").unwrap();
        app.press("Allow Once").unwrap();
        app.wait_for("Created note.txt.").unwrap();
    }
    let state = wait_for_state_text(&data_dir, FX_SESSION_ID);
    assert!(state.contains(FX_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"fx\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");

    {
        peno_daemon::local::shutdown_blocking(&data_dir);
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        app.wait_for("Hello, I'm fake fx.").unwrap();
        app.wait_for("Created note.txt.").unwrap();
        assert!(
            app.screen()
                .texts()
                .iter()
                .all(|text| !text.contains("replayed old reply")),
            "session/load replay must stay out of the timeline: {:?}",
            app.screen().texts()
        );
        app.type_text(input_selector(), "ping").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Received: ping").unwrap();
    }
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    assert!(
        logged.contains("\"method\": \"session/load\"") && logged.contains(FX_SESSION_ID),
        "fx resume log: {logged}"
    );
    assert!(
        logged.contains("\"fx_cli\": \"session\"") && logged.contains(FX_SESSION_ID),
        "fx history must load through `fx session <id> --json`: {logged}"
    );
    assert!(
        !logged.contains("\"method\": \"session/resume\""),
        "fx resumes with session/load: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}
