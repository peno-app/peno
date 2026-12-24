//! DeepSeek Harness (dsh) provider (ACP) end-to-end tests.

use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::{DialogAnswer, Headless};

use super::super::support::*;
use super::acp_log;

const DSH_SESSION_ID: &str = "77777777-1111-4222-8333-444444444444";
const DSH_MODEL_TWO: &str = "[\"deepseek-official\",\"deepseek-flash\"]";

#[test]
fn dsh_provider_chats_switches_models_effort_and_probes_isolated() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("dsh");
    let log = acp_log("dsh-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    unsafe {
        std::env::set_var("DSH_PERMISSION_MODE", "danger-full-access");
    }
    open_session_picker(&mut app);
    app.press("id:agent-option-dsh").unwrap();
    wait_for_picker(&mut app, "Agent: DeepSeek Harness");
    app.wait_for("Permissions: Default permissions").unwrap();
    app.wait_until(
        "dsh catalog probe and agent launch",
        std::time::Duration::from_secs(5),
        |_| {
            let logged = std::fs::read_to_string(&log).unwrap_or_default();
            logged.contains("\"--patch\"") && logged.contains("\"--profile\", \"acp\"")
        },
    )
    .unwrap();
    unsafe {
        std::env::remove_var("DSH_PERMISSION_MODE");
    }

    // Models and effort are grouped config options; model ids are JSON tuples.
    open_session_picker(&mut app);
    app.wait_for("DeepSeek-V4.1-Flash").unwrap();
    app.press("DeepSeek-V4.1-Flash").unwrap();
    wait_for_picker(&mut app, "Model: DeepSeek-V4.1-Flash");
    app.wait_until(
        "dsh model config write",
        std::time::Duration::from_secs(5),
        |_| {
            let logged = std::fs::read_to_string(&log).unwrap_or_default();
            logged.contains("\"configId\": \"model\"")
                && logged.contains(DSH_MODEL_TWO.replace('\"', "\\\"").as_str())
        },
    )
    .unwrap();

    open_session_picker(&mut app);
    app.wait_for("Off").unwrap();
    app.press("id:effort-option-max").unwrap();
    wait_for_picker(&mut app, "Thinking: Max");
    app.wait_until(
        "dsh effort config write",
        std::time::Duration::from_secs(5),
        |_| {
            std::fs::read_to_string(&log)
                .unwrap_or_default()
                .contains("\"configId\": \"reasoning_effort\"")
        },
    )
    .unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake dsh.").unwrap();
    app.wait_for("Idle").unwrap();
    assert_agent_locked(&mut app);

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"--profile\", \"acp\""),
        "dsh launch argv: {logged}"
    );
    assert!(
        logged.contains("\"dsh_permission_mode\": null"),
        "DSH_PERMISSION_MODE must be scrubbed from the child environment: {logged}"
    );
    assert!(
        logged.contains("\"configId\": \"model\"") && logged.contains("\"configId\": \"reasoning_effort\""),
        "dsh config writes: {logged}"
    );
    assert!(
        !logged.contains("\"session/set_model\""),
        "dsh switches models through config options: {logged}"
    );
    assert!(
        !logged.contains("\"session/load\"") && !logged.contains("\"session/delete\""),
        "dsh never calls session/load or session/delete: {logged}"
    );
}

#[test]
fn dsh_permissions_are_ask_and_host_enforced_full_access() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("dsh-permissions");
    let log = acp_log("dsh-permissions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-dsh").unwrap();
    wait_for_picker(&mut app, "Agent: DeepSeek Harness");
    app.wait_for("Permissions: Default permissions").unwrap();

    // DSH advertises no native permission modes: only Ask and Full access show.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.wait_for_gone(
        "id:permission-option-accept-edits",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.wait_for_gone("id:permission-option-auto", std::time::Duration::from_secs(2))
        .unwrap();
    app.press_key("escape").unwrap();

    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Allow Once").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Idle").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"allow_once\""),
        "allow once log: {after}"
    );

    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt again").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Okay, cancelled the write.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"reject_once\""),
        "deny log: {after}"
    );

    // Full access is host-enforced by auto-answering permission requests.
    app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.press("id:permission-option-full-access").unwrap();
    app.wait_for("Permissions: Full access").unwrap();
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "please write note.txt").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"permission_option\": \"allow_always\""),
        "full access auto approval log: {after}"
    );
    assert!(
        !after.contains("\"configId\": \"mode\"") && !after.contains("\"session/set_mode\""),
        "full access must not switch any DSH mode: {after}"
    );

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
fn dsh_auth_required_shows_login_hint() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("dsh-auth");
    unsafe {
        std::env::set_var("NSH_FAKE_ACP_AUTH_REQUIRED", "1");
    }

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-dsh").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for(
        "DeepSeek Harness: no api key for provider route: deepseek-official（Run `dsh web` or set DEEPSEEK_API_KEY first）",
    )
    .unwrap();
    unsafe {
        std::env::remove_var("NSH_FAKE_ACP_AUTH_REQUIRED");
    }
}

#[test]
fn dsh_restored_session_resumes_with_acp_session_resume() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-peno-dsh-data-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = std::env::temp_dir().join(format!(
        "nsh-peno-dsh-r1-{}.log",
        std::process::id()
    ));
    let log2 = std::env::temp_dir().join(format!(
        "nsh-peno-dsh-r2-{}.log",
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
    let start = |log: &std::path::PathBuf| {
        unsafe {
            std::env::set_var("NSH_FAKE_ACP_LOG", log);
        }
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.clone());
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start(&log1);
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        open_session_picker(&mut app);
        app.press("id:agent-option-dsh").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake dsh.").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains(DSH_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"dsh\""), "{state}");

    {
        peno_daemon::local::shutdown_blocking(&data_dir);
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        app.wait_for("Hello, I'm fake dsh.").unwrap();
        app.type_text(input_selector(), "hello again").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_until(
            "restored dsh history and new reply",
            std::time::Duration::from_secs(5),
            |screen| {
                screen
                    .texts()
                    .iter()
                    .filter(|text| text.contains("Hello, I'm fake dsh."))
                    .count()
                    >= 1
            },
        )
        .unwrap();
    }
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    assert!(
        logged.contains("\"method\": \"session/resume\"") && logged.contains(DSH_SESSION_ID),
        "dsh resume log: {logged}"
    );
    assert!(
        !logged.contains("\"method\": \"session/load\""),
        "dsh resume must not call session/load: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}
